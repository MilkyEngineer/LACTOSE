//! A world shown again after a lost device (`README.md`, "Recovery"): `Shown::stop` takes
//! the world's outputs out and hands back a `Server` that holds nothing of the render side;
//! `show_again` shows it through a new render side, whose first pass is full, with no hashed
//! state touched and, under the streaming driver, every loaded region admitted again with
//! no look at the store; and a world `build_server` built is refused. A moved epoch is
//! `shown`'s `a_scene_follows_the_loaded_regions`.

use std::sync::Arc;

use lactose_app::{
    CookedWorld, FrameCounts, KindCounts, PresentSide, Rendered, ShownStats, Start, Stopped,
    WorldConfig, build_server, show_again,
};
use lactose_core::{Error, ErrorKind};
use lactose_task::{Executor, parking_lane};

use super::states::{calls, shape, step};
use super::support::{E1, GAME, REGION, Rig, Script, ScriptedRender, bounded, drew};
use crate::headless::InMemory;

/// The next step's draw fails with a lost device, which stops the run with the world kept.
fn lose(rig: &mut Rig) {
    rig.script.draw_answers([Err(Error::new(ErrorKind::DeviceLost, "the scripted loss"))]);
    let error = rig.try_step(Some(E1)).expect_err("a lost device stops the run");
    assert_eq!(error.error.kind(), ErrorKind::DeviceLost);
}

/// A world stopped on a lost device: `stop` resolves with the world's one sink dropped and
/// the render side it came from alive, and the `Server` alive at the tick it stood at. Shown
/// again through a new render side, the world asks for its sink, draws, and its first pass
/// that writes the sink is full, the next not; its counters start at zero. That first pass
/// leaves rows out, and owes no second sink: `show_again` takes the new sink's first pass as
/// full, as `build_shown` does ("Counts, torn frames and resets"). On each queue layout.
#[test]
fn a_world_stopped_on_a_lost_device_and_shown_again_draws_with_a_full_pass() {
    for shared in [false, true] {
        let mut rig = Rig::new(2, shared);
        let script = Arc::clone(&rig.script);
        for _ in 0..3 {
            let (rendered, _) = step(&mut rig, Some(E1));
            drew(Some(rendered));
        }
        lose(&mut rig);
        let tick = rig.shown().server().tick();
        let Stopped { server, render } = rig.stop_kept();
        let (sinks, renders) = rig.script.with(|plan| (plan.sinks_dropped, plan.renders_dropped));
        assert_eq!(sinks, 1, "the world's sink was dropped when `stop` resolved");
        assert_eq!(renders, 0, "while the render side it came from lived");
        assert_eq!(server.tick(), tick, "the world is kept");
        drop(render);
        rig.script.take_calls();

        rig.show_again(server).expect("the world is shown again");
        assert_eq!(rig.stats(), ShownStats::default(), "the counters start again");
        assert_eq!(shape(&rig.script.take_calls()), calls(&["sink"]), "a new sink, and no more");
        let dropped = KindCounts { lost: false, dropped: 1, unplaced: 0 };
        rig.script.draw_answers([Ok(FrameCounts { server: dropped, ..FrameCounts::default() })]);
        let (rendered, made) = step(&mut rig, Some(E1));
        drew(Some(rendered));
        assert_eq!(made, calls(&["open", "begin+", "end", "present", "draw0", "submit0"]));
        let (rendered, made) = step(&mut rig, Some(E1));
        drew(Some(rendered));
        assert_eq!(made, calls(&["begin", "end", "present", "draw1", "submit1"]), "no reset");
        assert_eq!(rig.stats().drawn, 2, "two frames drawn since `show_again`");
        assert_eq!(rig.stats().resets, 0, "a full pass that left rows out owes no reset");
        rig.stop();
        assert_eq!(script.with(|plan| plan.sinks_dropped), 2, "both sinks were dropped");
    }
}

/// A recovery touches no hashed state ("Determinism of a shown world"): a world stopped on
/// a lost device and shown again steps to the hashes of a world that lost nothing and took
/// the same steps, at every tick after the loss.
#[test]
fn a_world_shown_again_steps_to_the_hashes_of_one_that_lost_nothing() {
    let mut rig = Rig::new(2, false);
    let cooked = Arc::new(InMemory::new(REGION).expect("the content"));
    let mut frames = super::support::frames(&cooked);
    let mut plain = Some(
        build_server(
            &rig.executor,
            &GAME,
            WorldConfig::shown(),
            Start::Fresh,
            CookedWorld::empty(),
        )
        .expect("the world that loses nothing"),
    );
    let mut compared = 0;
    for step in 0..12_u32 {
        if step == 4 || step == 8 {
            lose(&mut rig);
            let Stopped { server, render } = rig.stop_kept();
            drop(render);
            rig.show_again(server).expect("the world is shown again");
        } else {
            drew(Some(rig.step(Some(E1))));
        }
        rig.settle();
        let tick = rig.shown().server().tick();
        while plain.as_ref().expect("the plain world").tick() < tick {
            let server = plain.take().expect("the plain world");
            let input = frames(server.tick()).expect("a frame");
            let stepped = bounded(&rig.executor, server.step(&rig.executor, input), "the step");
            plain = Some(stepped.expect("the plain step").0);
        }
        let server = plain.as_ref().expect("the plain world");
        let shown = rig.shown().server();
        assert_eq!(server.tick(), shown.tick());
        assert_eq!(server.hash().expect("hash"), shown.hash().expect("hash"), "step {step}");
        compared += 1;
    }
    assert_eq!(compared, 12);
    plain.take().expect("the plain world").shutdown();
    rig.stop();
}

/// `show_again` refuses a world `build_server` built, which keeps no presentation events
/// for a frame, with `InvalidData`, before it asks the render side for anything; the render
/// side is dropped on the calling thread.
#[test]
fn show_again_refuses_a_world_build_server_built() {
    let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
    let server =
        build_server(&executor, &GAME, WorldConfig::shown(), Start::Fresh, CookedWorld::empty())
            .expect("the unshown world");
    let script = Arc::new(Script::default());
    let (lane, pump) = parking_lane::<Box<dyn PresentSide>>("present");
    let render = Box::new(ScriptedRender::new(Arc::clone(&script), false));
    let Err(refused) = show_again(server, render, lane) else {
        panic!("a world `build_server` built is refused");
    };
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");
    assert_eq!(script.with(|plan| plan.renders_dropped), 1, "the render side was dropped");
    assert!(script.calls().is_empty(), "nothing was asked of the render side");
    drop(pump);
    executor.shutdown();
}

/// Under the streaming driver, the first turn of a world shown again admits the loaded
/// region to the new render side, whose `epoch` reads what the stopped one's read, and makes
/// no look at the store: `show_again` cleared the driver's record of the scene's epoch,
/// and the driver admits from the table it kept.
#[test]
fn a_world_shown_again_admits_every_loaded_region_with_no_look_at_the_store() {
    let (mut rig, headless, _stores) = Rig::streamed(2);
    for _ in 0..40 {
        rig.step(Some(E1));
        if rig.shown().server().stream().admitted >= 1 {
            break;
        }
    }
    assert_eq!(rig.shown().server().stream().admitted, 1, "the region is admitted once");
    // A drawn step with the region held: the driver admits nothing again.
    let before = rig.shown().server().stream();
    drew(Some(rig.step(Some(E1))));
    let steady = rig.shown().server().stream();
    assert_eq!(steady.admitted, before.admitted, "a held region is not admitted again");

    lose(&mut rig);
    let Stopped { server, render } = rig.stop_kept();
    drop(render);
    let at = server.stream();
    rig.show_again(server).expect("the world is shown again");
    drew(Some(rig.step(Some(E1))));
    let after = rig.shown().server().stream();
    assert_eq!(after.admitted, at.admitted + 1, "the region is admitted to the new scene");
    assert_eq!(after.looks, at.looks, "no look at the store");
    assert_eq!(after.readmitted, at.readmitted, "a scene made anew is no driver's release");
    let rendered = rig.step(Some(E1));
    assert!(matches!(rendered, Rendered::Drew { .. }), "{rendered:?}");
    assert_eq!(rig.shown().server().stream().admitted, after.admitted, "and once");
    headless.shutdown();
    rig.stop();
}
