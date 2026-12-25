//! What the crate registers and who can reach it: the gather's state is no resource a system
//! can name, and `app` orders another crate's pass system against the gather by the gather's
//! set.

use lactose_core::ErrorKind;
use lactose_ecs::{
    Job, LayoutConfig, Res, ResMut, ScheduleError, SystemSet, World, WorldKind, system,
};
use lactose_net_api::{GatherState, gather_state};
use lactose_sim::{Pass, Registration, SimulationBuilder, Stage, TickInput};

use crate::common::*;

/// A tick system that would read what the gather left in its state.
#[system(name = "test::read_gather_state", worlds = [server, client, prediction])]
fn read_gather_state(state: Res<GatherState>) {
    let _ = state.pending();
}

/// An exclusive tick system that would gather, or take the frame away, inside a tick.
#[system(name = "test::drive_gather_state", worlds = [server, client, prediction], exclusive)]
fn drive_gather_state(world: &mut World, job: Job, state: ResMut<GatherState>) {
    let world: &World = world;
    let _ = state.gather(world, &mut job);
    drop(state.take());
}

/// The state is held under a type private to the crate, so a system that names
/// `GatherState` names a resource no world holds, in every kind and with `setup` run.
#[test]
fn no_system_reaches_the_gathers_state() {
    let systems = [
        (&READ_GATHER_STATE, "test::read_gather_state"),
        (&DRIVE_GATHER_STATE, "test::drive_gather_state"),
    ];
    for kind in [WorldKind::Server, WorldKind::Client, WorldKind::Prediction] {
        for (system, name) in systems {
            let error = SimulationBuilder::new(kind, types())
                .setup(lactose_net_api::setup)
                .systems(lactose_net_api::register_systems)
                .systems(move |registration: &mut Registration| {
                    registration.stage(Stage::Post).add(system);
                })
                .build()
                .err()
                .unwrap_or_else(|| panic!("{kind:?}: `{name}` was admitted"));
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{kind:?} {name}: {error}");
            let source = std::error::Error::source(&error).expect("a schedule error");
            let refused = source.downcast_ref::<ScheduleError>().expect("a schedule error");
            assert!(
                matches!(refused, ScheduleError::MissingResource { system, resource }
                    if *system == name && resource.ends_with("GatherState")),
                "{kind:?}: {refused}"
            );
        }
    }
    let mut bare = SimulationBuilder::new(WorldKind::Server, types()).build().expect("builds");
    assert!(gather_state(&mut bare).is_none());
}

static TRIM_SET: SystemSet = SystemSet::new("test::trim_set");

/// A pass system of another crate that trims the log to its end. Run before the gather it
/// makes the gather's cursor stale and every frame full.
#[system(name = "test::trim", worlds = [server], in_set = TRIM_SET, exclusive)]
fn trim(world: &mut World) {
    let cursor = world.structural_log().cursor();
    world.trim_structural_log(cursor);
}

#[test]
fn another_crates_pass_system_is_ordered_against_the_gather_by_its_set() {
    let executor = executor(2);
    for gather_first in [true, false] {
        let mut simulation = server_builder(LayoutConfig::default())
            .systems(move |registration: &mut Registration| {
                registration.pass(Pass::Gather).sets(&[&TRIM_SET]).add(&TRIM);
                let gather = &lactose_net_api::sets::GATHER;
                let (first, second) =
                    if gather_first { (gather, &TRIM_SET) } else { (&TRIM_SET, gather) };
                registration.order(first, second);
            })
            .build()
            .expect("the server builds");
        create_regions(simulation.world_mut(), &[REGION]);
        for index in 0..3 {
            let row = (Position { x: 0, y: 0 },);
            simulation.world_mut().spawn(key(index + 1), REGION, row).expect("spawn");
            simulation = step(&executor, simulation, TickInput::default());
            simulation = passes(&executor, simulation);
            let full = take(&mut simulation).full;
            assert_eq!(full, index == 0 || !gather_first, "frame {index}");
        }
    }
}
