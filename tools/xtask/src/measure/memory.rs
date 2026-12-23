//! `memory-m3`: the client's memory in milestone 3's three streaming worlds, one test a world,
//! each of which measures a process of its own; one pair of files a backend.

use std::path::{Path, PathBuf};

use super::frame::{Field, on_each};
use super::{
    Backend, Devices, Machine, Measurement, OnDevice, Options, Run, SHADERS_VAR, Sampler,
    Workspace, build, capture, device_rows, figures, header, held, nextest_args, no_run,
    shell_line, short_env, shown_path, write,
};
use crate::condition::Facts;

/// The worlds' test file, a target of its own: its tests read the process's allocator by tag.
const FILE: &str = "crates/app-client/tests/memory.rs";

/// Its target, as `[test_targets]` names it.
const MEMORY_TARGET: &str = "memory";

/// The variable a world's test starts its measured process with. A caller's must not reach the
/// test, which would then be that process.
const PACKS_VAR: &str = "LACTOSE_MEMORY_PACKS";

/// One of the worlds: the section its figures are under, and the test that measures it.
#[derive(Clone, Copy, Debug)]
pub(super) struct World {
    pub(super) section: &'static str,
    pub(super) test: &'static str,
}

impl World {
    pub(super) const fn run(self) -> Run {
        Run::Device { package: "lactose-app-client", file: FILE, test: self.test }
    }
}

/// The worlds in the file's order.
pub(super) const WORLDS: [World; 3] = [
    World { section: "field-500k", test: "field_500k_streams_about_one_player" },
    World { section: "walkers", test: "the_walkers_cross_their_terrain" },
    World { section: "streaming", test: "a_migrant_widens_a_region_of_streaming" },
];

/// What the header says of the figures, each a row: what a reading is, and what it is not.
const NOTES: [(&str, &str); 10] = [
    (
        "Budgets",
        "each world runs under milestone 3's numbers (D194), and nothing was refused in any, \
         which is asserted. `<figure>.budget` is the number a figure is read against and is \
         asserted against none; `regions.entered_a_step.budget` is what the driver holds a step \
         to. The share of a tag is compared where a load starts, so a peak between two readings \
         may pass it",
    ),
    (
        "Worlds",
        "three sections, each of a process that held its world alone. No process held the three \
         together, so a sum of the sections is an accounting and no reading. `field-500k` has no \
         terrain under it",
    ),
    (
        "Readings",
        "an array has one entry a reading, in the order of `<world>.readings`; each reading is \
         taken once the driver is settled, with no load in flight and nothing due. The first is \
         of the driver built, before it holds anything and before a frame, where a figure of the \
         scene's is `null`",
    ),
    (
        "Tags",
        "`tag.*`, the allocator's bytes by `AllocTag`. The engine sets `Task`, `Io` and `Asset` \
         alone (`tags.set_by_nothing` names the rest); whatever else is allocated is `Untagged`, \
         the test's own observers among it. `quotient` is a tag's bytes less those of the first \
         reading, over the regions loaded and one more, rounded up. A `peak_bytes` is the most \
         any sample of one thread saw, `sampler.*` the gaps between two: a peak shorter than a \
         gap can be missed. A peak between two readings has no quotient; `peak_regions` counts \
         the regions the world had loaded then, not those whose assets the store was reading",
    ),
    (
        "Assets",
        "`asset.at_tag_peak.<kind>.*`: the assets the store had published at `Asset`'s peak, by \
         kind, in the cooked world's bytes. `charged_beside_them` is what the store charged at \
         that sample beyond them: in flight, for the most part. At every reading the cooked \
         world's sum over the regions loaded equals the store's own count. `loader.<kind>.*` is each \
         kind's calls in this run, its longest and the cooked bytes that one was given; the \
         baseline's loader is the store's own and is not timed here (`region-cycle` times it)",
    ),
    (
        "Kinds",
        "`kind.<kind>.*`: the heap of the kind's loader on the largest asset of its kind in the \
         world, on one thread with nothing beside it, in the process that started the measured \
         one: the most bytes during the call and those held after it, each beside the cooked \
         bytes it was given, which neither counts",
    ),
    (
        "Device",
        "`device_set.*` is what one device's set takes by its descriptions, whatever is loaded; \
         `graph.memoryless_images` counts the graph's transients that take no memory. \
         A pool's peak is of its use, which for `StaticSlots` is a count and not the highest \
         slot. Nothing of any other pool is given back while a region is held, so its peak is \
         its whole figure. The capacities are the client's ceiling, the budget of them, and \
         the packs' own set of the client is under it",
    ),
    (
        "Highest slot",
        "`static_slots.highest` is the highest static slot a region's run ended at, at each \
         reading, for the one order these regions arrived in. A test of the renderer's walks \
         the same borders in 10,000 orders and reaches 165,909 at most, the most of the orders \
         drawn and no bound: 50,000 reach 169,597",
    ),
    (
        "Footprint",
        "the system tool's two figures of the measured process, on native Metal alone; \
         elsewhere the figure says why it is not read. It counts what the allocator does not \
         see: zstd's windows, the driver's host memory, stacks and the image. It stands beside \
         `tags.sum.*` and `device_set.sum`, and nothing is subtracted",
    ),
    (
        "Not here",
        "a let-go region's kept records, which a session keeps decoded: `region-cycle` reads \
         the bytes of their encoded section, which are fewer (`regions.let_go` counts the \
         regions that keep some); a save's stored sections, since no measurement loads a save; \
         and the sets of lost devices, of which a client can keep up to three more. No budget \
         bounds any of them",
    ),
];

/// `memory-m3`: on each backend, each world's test in turn, and one pair of files.
pub(super) fn run_memory(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let dir = workspace.target_dir.join("measure").join(m.name);
    // Every world is a test of one target.
    build(workspace, &no_run(&nextest_args(WORLDS[0].run(), MEMORY_TARGET)))?;
    let field = Field { workspace, options, machine, m, out, shaders, dir, facts: Facts::read() };
    on_each(options.backends(cfg!(target_os = "macos")), |backend| match backend {
        Backend::Metal => read(&field, backend, None),
        Backend::Vulkan(driver) => {
            let device = devices.get(workspace, options, driver)?;
            held(options.adapter.as_deref(), device.chosen.as_ref())?;
            read(&field, backend, Some(device))
        }
    })
}

fn read(
    field: &Field<'_>,
    backend: Backend,
    device: Option<&OnDevice>,
) -> Result<Vec<PathBuf>, String> {
    let (mut found, mut output) = (Vec::new(), String::new());
    let sampler = Sampler::start();
    for world in WORLDS {
        eprintln!("measure: {}'s {} under {}", field.m.name, world.section, backend.name());
        let mut command = field.command(world.run(), MEMORY_TARGET, device, &[]);
        command.env_remove(PACKS_VAR);
        let of = |e: String| format!("{}: {e}", world.section);
        let text = capture(&mut command, |_, _| {}).map_err(of)?;
        merge(&mut found, figures(&text).map_err(of)?, world.section).map_err(of)?;
        output.push_str(&text);
    }
    let load = sampler.stop();

    let mut notes = match device {
        Some(device) => device_rows(device, &found)?,
        None => field.metal_rows(&found),
    };
    notes.extend(field.facts.rows());
    let tests = WORLDS.map(|world| format!("`{}`", world.test)).join(", ");
    notes.push(("Tests".to_owned(), format!("{tests}, one at a time, in this order")));
    notes.extend(NOTES.map(|(name, text)| (name.to_owned(), text.to_owned())));
    let workers = found.iter().find(|(name, _)| name == "frame_workers");
    let workers = workers.map_or_else(|| "unreported".to_owned(), |(_, n)| n.clone());
    let mut shown = short_env(field.options);
    shown.push((SHADERS_VAR, shown_path(&field.workspace.root, &field.shaders)));
    let any = World { section: "", test: "<test>" };
    let ran = shell_line(&shown, "cargo", &nextest_args(any.run(), MEMORY_TARGET));
    let mut header = header(field.options, field.machine, field.m, "release", workers, ran, load);
    header.variant = Some(backend.name());
    header.notes.extend(notes);
    write(field.out, &header, &found, &output)
}

/// Adds one world's figures to those before it: its own, under its section, and the run's
/// (the device's, the workers'), which each world's process prints alike and are kept once.
///
/// # Errors
///
/// No figure of the section, or a figure an earlier world printed another value of.
fn merge(
    found: &mut Vec<(String, String)>,
    of_world: Vec<(String, String)>,
    section: &str,
) -> Result<(), String> {
    let own = format!("{section}.");
    if !of_world.iter().any(|(name, _)| name.starts_with(&own)) {
        return Err("its test printed no figure of it".to_owned());
    }
    for (name, value) in of_world {
        match found.iter().find(|(earlier, _)| *earlier == name) {
            Some((_, earlier)) if *earlier == value => {}
            Some((_, earlier)) => {
                return Err(format!("`{name}` is `{value}`, and `{earlier}` in a world before"));
            }
            None => found.push((name, value)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(of: &[(&str, &str)]) -> Vec<(String, String)> {
        of.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect()
    }

    #[test]
    fn a_figure_every_world_prints_is_kept_once_and_must_agree() {
        let mut found = Vec::new();
        merge(&mut found, rows(&[("device.adapter", "A"), ("walkers.x", "1")]), "walkers").unwrap();
        let next = rows(&[("device.adapter", "A"), ("streaming.x", "2")]);
        merge(&mut found, next, "streaming").unwrap();
        let kept = rows(&[("device.adapter", "A"), ("walkers.x", "1"), ("streaming.x", "2")]);
        assert_eq!(found, kept);
        let other = rows(&[("device.adapter", "B"), ("field-500k.x", "3")]);
        let error = merge(&mut found, other, "field-500k").unwrap_err();
        assert!(error.contains("`device.adapter` is `B`, and `A`"), "{error}");
        let error = merge(&mut found, rows(&[("walkers.y", "1")]), "field-500k").unwrap_err();
        assert!(error.contains("no figure"), "{error}");
    }

    #[test]
    fn the_worlds_are_every_ignored_test_of_their_target() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = std::fs::read_to_string(root.join(FILE)).unwrap();
        let tests: Vec<&str> = source
            .split("#[ignore = ")
            .skip(1)
            .filter_map(|rest| rest.split_once("fn ")?.1.split_once('('))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(tests, WORLDS.map(|world| world.test));
        let args = nextest_args(WORLDS[0].run(), MEMORY_TARGET);
        assert_eq!(args.last().unwrap(), "test(=field_500k_streams_about_one_player)");
        let parent = root.join("crates/app-client/tests/memory/parent.rs");
        let parent = std::fs::read_to_string(parent).unwrap();
        assert!(parent.contains(&format!("\"{PACKS_VAR}\"")), "the variable the test reads");
    }
}
