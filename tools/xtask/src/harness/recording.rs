//! Which tests nextest must launch for the hashes `[harness]` `tests` lists, for a run of the
//! recording tests alone (`sour run --mode <name> --recording-only`).
//!
//! The list names what a test records under, which is not the test: one test may record
//! several streams (`…::physics`, `…::a_last`), a file named with a codename is declared as a
//! module of another name (`tests/sour.rs` as `recorded`), and a test may record under a name
//! of its own. No second list maps one to the other. [`resolve`] finds the test among the ones
//! nextest lists, and widens where the names do not settle it: a test too many costs its time,
//! and a test too few leaves a listed hash unrecorded, which
//! [`recording_tests`](super::recording_tests) reports.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::Hashes;
use super::protocol::TestId;
use crate::{Finding, POLICY_FILE};

/// What a stream's name says: `<crate>::<module>::<path>`, where the module is the file of
/// `tests/` that records it and the path is the test's inside it, with a suffix or without.
struct Stream<'a> {
    package: String,
    module: &'a str,
    path: Vec<&'a str>,
}

impl<'a> Stream<'a> {
    fn parse(name: &'a str) -> Option<Self> {
        let mut segments = name.split("::");
        let (package, module) = (package(segments.next()?), segments.next()?);
        Some(Self { package, module, path: segments.collect() })
    }

    /// The tests that may record this stream, of `tests` in its package: the one with the
    /// longest name that the stream's begins with; failing that, the same under any other
    /// module; failing that, every test of the stream's module.
    fn tests<'t>(&self, tests: &'t BTreeSet<TestId>) -> Vec<&'t TestId> {
        let own: Vec<(&str, Vec<&str>, &TestId)> = tests
            .iter()
            .filter(|test| test.binary.split("::").next() == Some(&self.package))
            .filter_map(|test| {
                let (module, path) = test.name.split_once("::")?;
                Some((module, path.split("::").collect(), test))
            })
            .collect();
        let longest = |here: bool| {
            let named = |(module, path, _): &&(&str, Vec<&str>, &TestId)| {
                (!here || *module == self.module) && self.path.starts_with(path)
            };
            let length = own.iter().filter(named).map(|(_, path, _)| path.len()).max();
            let tests = own.iter().filter(named).filter(|(_, path, _)| Some(path.len()) == length);
            tests.map(|&(_, _, test)| test).collect::<Vec<_>>()
        };
        let mut found = longest(true);
        if found.is_empty() {
            found = longest(false);
        }
        if found.is_empty() {
            let module = own.iter().filter(|(module, _, _)| *module == self.module);
            found = module.map(|&(_, _, test)| test).collect();
        }
        found
    }
}

/// The package a crate name is of.
fn package(crate_name: &str) -> String {
    crate_name.replace('_', "-")
}

/// The packages of `packages` that a stream of `listed` is recorded in: what a run of the
/// recording tests builds.
#[must_use]
pub fn packages(packages: &[String], listed: &[String]) -> Vec<String> {
    let recording: BTreeSet<String> =
        listed.iter().filter_map(|name| Some(Stream::parse(name)?.package)).collect();
    packages.iter().filter(|package| recording.contains(*package)).cloned().collect()
}

/// The tests of `tests` that record the streams `listed`, and a finding for each stream that
/// no test may record by its name: a run without it would leave the stream out.
#[must_use]
pub fn resolve(listed: &[String], tests: &BTreeSet<TestId>) -> (BTreeSet<TestId>, Vec<Finding>) {
    let mut selected = BTreeSet::new();
    let mut findings = Vec::new();
    for name in listed {
        let found = Stream::parse(name).map(|stream| stream.tests(tests)).unwrap_or_default();
        if found.is_empty() {
            findings.push(Finding::new(
                POLICY_FILE,
                format!(
                    "[harness] `tests` lists `{name}`, and no test that can record it is found \
                     by that name, so a run of the recording tests alone would leave it out. \
                     Record under `<crate>::<file of tests/>::<test>`, or under a name whose \
                     second part is the module the test is in"
                ),
            ));
        }
        selected.extend(found.into_iter().cloned());
    }
    (selected, findings)
}

/// What [`resolve`] would report of the streams `listed` that the run of every test recorded
/// in `baseline`, over the tests that opened a session in it: the streams whose names fit none
/// of those tests, which a run of the recording tests alone cannot use. Nothing if no test
/// opened a session, as after a baseline that failed.
///
/// A name that fits the wrong test is not reported, and the narrower run launches that test and
/// not the one that records. It may be one that opens no session and has the stream's path in
/// another module, which only the narrower run sees, or those of the module the name gives where
/// a test elsewhere records it. The narrower run then fails at the stream it did not record; for
/// a push not to be the first to find it, a merge compares that run's hashes with those of the
/// run of every test (`docs/agents.md`, section 4).
#[must_use]
pub fn unselectable(
    listed: &[String],
    baseline: &Hashes,
    readers: &BTreeSet<TestId>,
) -> Vec<Finding> {
    if readers.is_empty() {
        return Vec::new();
    }
    let recorded: BTreeSet<&str> = baseline.keys().map(|(test, _)| test.as_str()).collect();
    let listed: Vec<String> =
        listed.iter().filter(|name| recorded.contains(name.as_str())).cloned().collect();
    resolve(&listed, readers).1
}

#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "rust-suites")]
    suites: BTreeMap<String, Suite>,
}

#[derive(Deserialize)]
struct Suite {
    testcases: BTreeMap<String, Case>,
}

#[derive(Deserialize)]
struct Case {
    ignored: bool,
}

/// The tests in the output of `cargo nextest list --message-format json`, but for the ignored
/// ones, which no run of the harness launches.
///
/// # Errors
/// If the text is not that output, or names no test that is not ignored.
pub fn parse_listing(json: &str) -> Result<BTreeSet<TestId>, String> {
    let listing: Listing =
        serde_json::from_str(json).map_err(|e| format!("`cargo nextest list` output: {e}"))?;
    let tests: BTreeSet<TestId> = listing
        .suites
        .into_iter()
        .flat_map(|(binary, suite)| {
            let launched = suite.testcases.into_iter().filter(|(_, case)| !case.ignored);
            launched.map(move |(name, _)| TestId { binary: binary.clone(), name })
        })
        .collect();
    if tests.is_empty() {
        return Err("`cargo nextest list` named no test".to_owned());
    }
    Ok(tests)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Each test as `<binary ID> <name>`.
    fn tests(ids: &[&str]) -> BTreeSet<TestId> {
        let id = |id: &&str| {
            let (binary, name) = id.split_once(' ').unwrap();
            TestId { binary: binary.to_owned(), name: name.to_owned() }
        };
        ids.iter().map(id).collect()
    }

    /// What `listed` selects of a workspace that holds every shape a stream's name has today,
    /// beside tests that record nothing.
    fn selected(listed: &[&str]) -> (Vec<String>, Vec<Finding>) {
        let all = tests(&[
            "lactose-app headless::a_unit_test_of_the_library",
            "lactose-app::integration headless::a_run",
            "lactose-app::integration headless::a_run_that_records_nothing",
            "lactose-app::integration stream::recorded::two_sessions",
            "lactose-app::integration stream::recorded::two_sessions_apart",
            "lactose-app-client::integration recorded::a_scene",
            "lactose-persist::integration reload::a_reload_in_place",
            "lactose-persist::integration reload::a_reload_of_a_left_player",
            "lactose-persist::integration format::a_header",
            "lactose-sim::integration recorded::a_world",
            "lactose-sim::integration recorded::the_runner_is_told",
            "lactose-sim::integration regions::a_world_apart",
        ]);
        let (selected, findings) = resolve(&owned(listed), &all);
        let shown = |test: &TestId| format!("{} {}", test.binary, test.name);
        (selected.iter().map(shown).collect(), findings)
    }

    #[test]
    fn a_stream_selects_its_test_with_a_suffix_or_without() {
        let run = ["lactose-app::integration headless::a_run"];
        for listed in [
            &["lactose_app::headless::a_run"][..],
            &["lactose_app::headless::a_run", "lactose_app::headless::a_run::physics"],
            &["lactose_app::headless::a_run::physics"],
        ] {
            assert_eq!(selected(listed), (owned(&run), vec![]), "{listed:?}");
        }
        assert_eq!(
            selected(&[
                "lactose_app::stream::recorded::two_sessions::a_last",
                "lactose_app::stream::recorded::two_sessions::b_last",
            ]),
            (owned(&["lactose-app::integration stream::recorded::two_sessions"]), vec![])
        );
    }

    #[test]
    fn a_file_declared_under_another_module_name_is_found_by_its_test() {
        assert_eq!(
            selected(&["lactose_sim::sour::a_world"]),
            (owned(&["lactose-sim::integration recorded::a_world"]), vec![])
        );
        // The hyphens of a package are underscores in its crate's name.
        assert_eq!(
            selected(&["lactose_app_client::sour::a_scene::physics"]),
            (owned(&["lactose-app-client::integration recorded::a_scene"]), vec![])
        );
    }

    #[test]
    fn a_stream_with_a_name_of_its_own_selects_its_module() {
        assert_eq!(
            selected(&["lactose_persist::reload::in_place_at_60"]),
            (
                owned(&[
                    "lactose-persist::integration reload::a_reload_in_place",
                    "lactose-persist::integration reload::a_reload_of_a_left_player",
                ]),
                vec![]
            )
        );
    }

    #[test]
    fn a_stream_that_matches_no_test_is_a_finding_beside_the_ones_that_do() {
        let (found, findings) = selected(&[
            "lactose_sim::sour::a_world",
            "lactose_sim::sour::renamed",
            "lactose_gone::sour::a_world",
            "lactose_sim",
            "lactose_sim::sour",
        ]);
        assert_eq!(found, ["lactose-sim::integration recorded::a_world"]);
        let named: Vec<&str> =
            findings.iter().filter_map(|finding| finding.message.split('`').nth(3)).collect();
        assert_eq!(
            named,
            [
                "lactose_sim::sour::renamed",
                "lactose_gone::sour::a_world",
                "lactose_sim",
                "lactose_sim::sour"
            ]
        );
    }

    #[test]
    fn a_run_of_every_test_names_a_stream_the_narrow_run_could_not_find() {
        let baseline: Hashes = ["lactose_sim::sour::a_world", "lactose_sim::sour::its_own"]
            .map(|name| ((name.to_owned(), 1), 7))
            .into();
        // `gone` recorded nothing, which `recording_tests` reports.
        let listed = owned(&[
            "lactose_sim::sour::a_world",
            "lactose_sim::sour::its_own",
            "lactose_sim::sour::gone",
        ]);
        let readers = tests(&["lactose-sim::integration recorded::a_world"]);
        let found = unselectable(&listed, &baseline, &readers);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("lists `lactose_sim::sour::its_own`"), "{found:?}");
        assert_eq!(unselectable(&listed, &baseline, &BTreeSet::new()), []);
    }

    #[test]
    fn only_the_packages_of_listed_streams_are_built() {
        let harness = owned(&["lactose-sim", "lactose-ecs", "lactose-app", "lactose-app-client"]);
        let listed = owned(&["lactose_app_client::recorded::a_scene", "lactose_sim::sour::a"]);
        assert_eq!(packages(&harness, &listed), ["lactose-sim", "lactose-app-client"]);
    }

    #[test]
    fn a_listing_is_read_without_its_ignored_tests_and_an_empty_one_refused() {
        // Cut from the output of the pinned nextest.
        let json = r#"{"rust-build-meta":{"target-directory":"target"},"test-count":2,
            "rust-suites":{"lactose-sim::integration":{"package-name":"lactose-sim",
            "binary-id":"lactose-sim::integration","status":"listed","testcases":{
            "recorded::a_world":{"kind":"test","ignored":false,
            "filter-match":{"status":"matches"}},
            "runs::long":{"kind":"test","ignored":true,
            "filter-match":{"status":"mismatch","reason":"ignored"}}}}}}"#;
        assert_eq!(
            parse_listing(json).unwrap(),
            tests(&["lactose-sim::integration recorded::a_world"])
        );
        assert!(parse_listing(r#"{"rust-suites":{}}"#).unwrap_err().contains("no test"));
        assert!(parse_listing("Compiling").unwrap_err().contains("nextest list"));
    }
}
