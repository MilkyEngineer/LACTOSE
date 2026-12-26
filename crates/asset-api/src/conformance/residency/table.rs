//! The residency checks of a hold on a table (D201): one for each bullet of `README.md`,
//! "Residency", *A hold on a table*. Each case has assets of its own.
//!
//! No check renews a load: the harness gives a version one source, so the sentence of *Its
//! own loads* on a renewal is held by `lactose-asset`'s own tests of its mounts.

use super::*;
use crate::handle::PinnedTable;

type Entry = (AssetId, AssetVersion);

fn hold_table<H: ResidencyHarness>(
    harness: &H,
    entries: impl IntoIterator<Item = Entry>,
    priority: u8,
) -> HoldId {
    harness.residency().hold_table(&table_of(entries), LoadPriority(priority))
}

/// Records a refusal for the version `entry` names, which declares nothing, is not resident
/// and has no load in flight, and lifts the budget again. No claim is left: a hold on its
/// table asked.
fn refuse_entry<H: ResidencyHarness>(harness: &H, entry: Entry) {
    room(harness, 0);
    let held = hold_table(harness, [entry], 0);
    settle_whole(harness);
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    assert_eq!(failure_of(harness.catalog().get(entry.0, entry.1)), exhausted(entry.0, entry.1));
}

/// The table `held` answers with, which must be `Ready` for `message`.
fn answered<H: ResidencyHarness>(harness: &H, held: HoldId, message: &str) -> VersionTable {
    pinned(harness, held).ready().expect(message).table().clone()
}

/// The texts whose loader's call began after the first `before` did.
fn entered_since(gate: &Gate, before: usize) -> Vec<String> {
    gate.entered().split_off(before)
}

/// *Its step.* For every entry in ascending order, what `request` of the entry does, and
/// no claim.
pub(super) fn a_hold_on_a_table_requests_each_entry_and_claims_none<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    // The version the table names, whatever the index names.
    let [a] = assets("table/step/exact");
    let one = offer(harness, a, text("exact one"));
    offer(harness, a, text("exact two"));
    let held = hold_table(harness, [(a, one)], 0);
    settle_whole(harness);
    let loaded = gate.entered();
    assert_eq!(loaded, ["exact one"], "a hold on a table asks for the version its table names");
    release(harness, held);

    // What the version declares.
    let [a, d] = assets("table/step/declared");
    let one = offer(harness, a, text_with("alpha", [d]));
    offer(harness, d, text("delta"));
    let held = hold_table(harness, [(a, one)], 0);
    settle_whole(harness);
    let asked = gate.entered().iter().any(|text| text == "delta");
    assert!(asked, "an entry's load asks for what its version declares");
    release(harness, held);

    // Room for one of two entries of one size, and the lower is asked for first.
    let [a, b] = assets("table/step/order");
    let (one, two) = (offer(harness, a, text("aa")), offer(harness, b, text("bb")));
    room(harness, 2);
    let held = hold_table(harness, [(b, two), (a, one)], 0);
    let message = "a hold on a table asks for its entries lowest first";
    assert_eq!(failure_of(harness.catalog().get(b, two)), exhausted(b, two), "{message}");
    settle_whole(harness);
    assert_eq!(text_at(harness, a, one), Readiness::Ready("aa".into()));
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);

    // An entry's dependencies are asked for before the next entry: room for two of three.
    let [a, b, d] = assets("table/step/whole");
    let delta = offer(harness, d, text("dd"));
    let (one, two) = (offer(harness, a, text_with("aa", [d])), offer(harness, b, text("bb")));
    room(harness, 4);
    let held = hold_table(harness, [(a, one), (b, two)], 0);
    settle_whole(harness);
    let message = "an entry is asked for whole before the next";
    assert_eq!(failure_of(harness.catalog().get(b, two)), exhausted(b, two), "{message}");
    assert_eq!(newest_text(harness, d), ready_text(delta, "dd"), "{message}");
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);

    // A recorded failure is retried, and a version no source holds fails in the step: taking
    // a hold never does.
    let [a, b] = assets("table/step/retry");
    let one = offer(harness, a, text("retried"));
    refuse_entry(harness, (a, one));
    let nowhere = text("held by no source").version();
    let before = (gate.entered().len(), generation(harness));
    let held = hold_table(harness, [(a, one), (b, nowhere)], 0);
    let missing = Some(failed(b, Some(nowhere), ErrorKind::NotFound));
    assert_eq!(failure_of(harness.catalog().get(b, nowhere)), missing);
    assert!(generation(harness) > before.1, "a failure of the hold's step moves the generation");
    settle_whole(harness);
    let loaded = entered_since(gate, before.0);
    assert_eq!(loaded, ["retried"], "a hold on a table retries a version that failed");
    release(harness, held);

    // Nothing is claimed: every version above went with its hold.
    let now = stats(harness);
    let left = (now.holds, now.resident_bytes, now.charged_bytes);
    assert_eq!(left, (0, 0, 0), "a hold on a table places no claim");

    let before = generation(harness);
    let empty = harness.residency().hold_table(&VersionTable::new(), PRIORITY);
    let answer = harness.residency().pinned(empty).expect("an empty table is still a hold");
    let nothing = answer.ready().expect("an empty table is ready");
    assert!(nothing.table().is_empty() && nothing.handles().is_empty());
    assert_eq!(stats(harness).holds, 1, "a hold on a table is counted");
    release(harness, empty);
    assert_eq!(generation(harness), before, "it kept nothing");
}

/// *Its answer.* The pinning of the table, `Pending` where that fails and a load of the
/// hold's own is in flight.
pub(super) fn a_hold_on_a_table_answers_as_its_tables_pin<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    // The table is the one the hold was given: not the current versions, and nothing its
    // entries declare.
    let [a, d] = assets("table/answer/table");
    offer(harness, d, text("delta"));
    let one = offer(harness, a, text_with("one", [d]));
    harness.catalog().request_newest(a, PRIORITY);
    settle_whole(harness);
    let two = offer(harness, a, text("two"));
    harness.catalog().request_newest(a, PRIORITY);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(two, "two"));
    let held = hold_table(harness, [(a, one)], 0);
    let message = "the answer is the table the hold was given";
    assert_eq!(answered(harness, held, message), table_of([(a, one)]), "{message}");
    release(harness, held);
    let nowhere = text("held by no source").version();
    let held = hold_table(harness, [(a, one), (d, nowhere)], 0);
    let missing = Some(failed(d, Some(nowhere), ErrorKind::NotFound));
    assert_eq!(failure_of(pinned(harness, held)), missing, "a version no source holds");
    release(harness, held);

    // A failure recorded before the hold's step is never its answer, and stays that of
    // `get` and of the pinning.
    let [a] = assets("table/answer/before");
    let one = offer(harness, a, text("retried"));
    refuse_entry(harness, (a, one));
    let held;
    {
        let _closed = gate.close();
        held = hold_table(harness, [(a, one)], 0);
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "a hold on a table is pending while its retry loads");
        let kept = failure_of(harness.catalog().get(a, one));
        assert_eq!(kept, exhausted(a, one), "`get` keeps the failure recorded before");
        let kept = failure_of(PinnedTable::pin(harness.catalog(), &table_of([(a, one)])));
        assert_eq!(kept, exhausted(a, one), "and so does the pinning of the table");
    }
    settle_whole(harness);
    assert_eq!(answered(harness, held, "the retry is published"), table_of([(a, one)]));
    release(harness, held);

    // One entry refused in the hold's step and the other's load in flight: the failure is
    // the answer once every own load has ended. The refused load charges nothing.
    let [a, b] = assets("table/answer/first");
    let one = offer(harness, a, text("larger than the room"));
    let two = offer(harness, b, text("fits"));
    let charged = stats(harness).charged_bytes;
    room(harness, 4);
    let held;
    {
        let _closed = gate.close();
        held = hold_table(harness, [(a, one), (b, two)], 0);
        assert_eq!(failure_of(harness.catalog().get(a, one)), exhausted(a, one));
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "no entry's failure answers while another entry's own load is in flight");
    }
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, held)), exhausted(a, one), "then the failure does");
    assert_eq!(stats(harness).charged_bytes, charged + 4);
    release(harness, held);
    assert_eq!(stats(harness).charged_bytes, charged, "a release gives back what its hold charged");
    harness.residency().set_budgets(Budgets::UNBOUNDED);
}

/// *What it keeps and wants.*
pub(super) fn a_hold_on_a_table_keeps_the_versions_it_names<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let [a, d] = assets("table/keeps/current");
    let delta = offer(harness, d, text("delta"));
    let one = offer(harness, a, text_with("one", [d]));
    let held = hold_table(harness, [(a, one)], 0);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(one, "one"));
    // Another hold comes and goes.
    let again = hold_table(harness, [], 0);
    release(harness, again);
    let message = "a version a table hold keeps keeps what it declares while it is current";
    assert_eq!(text_at(harness, d, delta), Readiness::Ready("delta".into()), "{message}");

    // Another hold makes a newer version current; then the source drops the older one, and
    // then every version.
    let two = offer(harness, a, text("two"));
    let newer = hold(harness, [a], 0);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(two, "two"));
    let message = "a hold on a table keeps its version whether or not it is current";
    assert_eq!(text_at(harness, a, one), Readiness::Ready("one".into()), "{message}");
    let gone = is_pending(&harness.catalog().get(d, delta));
    assert!(gone, "a version a table hold keeps keeps nothing it declares once not current");
    harness.withdraw(a, one);
    release(harness, newer);
    harness.withdraw(a, two);
    settle_whole(harness);
    assert_eq!(text_at(harness, a, one), Readiness::Ready("one".into()), "nor in any source");
    assert_eq!(answered(harness, held, "kept, so ready"), table_of([(a, one)]));
    release(harness, held);
    assert!(is_pending(&harness.catalog().get(a, one)), "and it goes with the hold");

    // A load the hold found in flight stays when the claim that asked for it is withdrawn.
    let [a, first] = assets("table/keeps/found");
    let one = offer(harness, a, text("found"));
    offer(harness, first, text("first"));
    window(harness, 5);
    let held;
    {
        let _closed = gate.close();
        harness.catalog().request_newest(first, LoadPriority(9));
        harness.catalog().request(a, one, PRIORITY);
        held = hold_table(harness, [(a, one)], 0);
        let cancelled = stats(harness).cancelled;
        harness.residency().unload(a, one);
        let message = "a hold on a table wants the load of a version it names";
        assert_eq!(stats(harness).cancelled, cancelled, "{message}");
    }
    settle_whole(harness);
    assert_eq!(answered(harness, held, "the load ran on"), table_of([(a, one)]));
    release(harness, held);

    // Its priority is the load's while it is live, and no longer.
    let [a, b, c, first] = assets("table/keeps/priority");
    let entries = [(a, "a low"), (b, "b mid"), (c, "c low")]
        .map(|(id, content)| (id, offer(harness, id, text(content))));
    offer(harness, first, text("gated"));
    let before = gate.entered().len();
    let held;
    {
        let _closed = gate.close();
        harness.catalog().request_newest(first, LoadPriority(9));
        for ((id, version), priority) in entries.into_iter().zip([1, 2, 1]) {
            harness.catalog().request(id, version, LoadPriority(priority));
        }
        let ended = hold_table(harness, [entries[0]], 7);
        held = hold_table(harness, [entries[2]], 7);
        release(harness, ended);
    }
    settle_whole(harness);
    let order = entered_since(gate, before);
    let message = "a hold on a table wants a load at its own priority while it is live";
    assert_eq!(order, ["gated", "c low", "b mid", "a low"], "{message}");
    release(harness, held);

    // And that of what its entry declares, the load of which a claim waited for lower.
    let [a, b, d, first] = assets("table/keeps/declared");
    offer(harness, d, text("delta"));
    offer(harness, b, text("other"));
    offer(harness, first, text("gated"));
    let one = offer(harness, a, text_with("entry", [d]));
    let before = gate.entered().len();
    let held;
    {
        let _closed = gate.close();
        harness.catalog().request_newest(first, LoadPriority(9));
        harness.catalog().request_newest(d, LoadPriority(1));
        harness.catalog().request_newest(b, LoadPriority(2));
        held = hold_table(harness, [(a, one)], 7);
    }
    settle_whole(harness);
    let order = entered_since(gate, before);
    let message = "what an entry of a table hold declares loads at the hold's priority";
    assert_eq!(order, ["gated", "delta", "entry", "other"], "{message}");
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);

    // Two live holds whose tables name two versions of one asset, each asked for its own.
    let [a] = assets("table/keeps/versions");
    let (one, two) = (offer(harness, a, text("one")), offer(harness, a, text("two")));
    let holds = [one, two].map(|version| {
        let held = hold_table(harness, [(a, version)], 0);
        settle_whole(harness);
        (held, version)
    });
    let message = "holds on tables that name two versions of one asset keep both";
    for (held, version) in holds {
        assert!(!is_pending(&harness.catalog().get(a, version)), "{message}");
        assert_eq!(answered(harness, held, message), table_of([(a, version)]), "{message}");
    }
    for (held, version) in holds {
        release(harness, held);
        assert!(is_pending(&harness.catalog().get(a, version)), "each goes with its own hold");
    }

    // The claim that asked for a resident version is withdrawn.
    let [a] = assets("table/keeps/claimed");
    let one = offer(harness, a, text("claimed"));
    harness.catalog().request(a, one, PRIORITY);
    let held = hold_table(harness, [(a, one)], 0);
    settle_whole(harness);
    harness.residency().unload(a, one);
    let message = "an unload leaves a resident version a table hold keeps";
    assert_eq!(text_at(harness, a, one), Readiness::Ready("claimed".into()), "{message}");
    release(harness, held);
    assert!(is_pending(&harness.catalog().get(a, one)), "and it goes with the hold");

    // What only the hold wanted is cancelled in the step of its release: an entry's load
    // and that of what the entry declares.
    let [a, d] = assets("table/keeps/cancelled");
    offer(harness, d, text("delta"));
    let one = offer(harness, a, text_with("alpha", [d]));
    let before = stats(harness);
    {
        let _closed = gate.close();
        let held = hold_table(harness, [(a, one)], 0);
        release(harness, held);
        let now = stats(harness);
        let message = "a table hold's release cancels the loads only it wanted";
        assert_eq!(now.cancelled, before.cancelled + 2, "{message}");
        assert_eq!(now.charged_bytes, before.charged_bytes, "{message}");
    }
    settle_whole(harness);
    assert!(is_pending(&harness.catalog().get(a, one)), "a cancelled load publishes nothing");
}

/// *What it does not follow.*
pub(super) fn a_hold_on_a_table_follows_nothing<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    // The index names newer versions of an entry and of what it declares, and then none.
    let [a, d] = assets("table/follows/index");
    let d_one = offer(harness, d, text("d one"));
    let one = offer(harness, a, text_with("a one", [d]));
    let held = hold_table(harness, [(a, one), (d, d_one)], 0);
    settle_whole(harness);
    let loaded = gate.entered().len();
    let newer =
        [(a, "a two"), (d, "d two")].map(|(id, content)| (id, offer(harness, id, text(content))));
    settle_whole(harness);
    for (id, version) in newer.into_iter().chain([(a, one), (d, d_one)]) {
        harness.withdraw(id, version);
    }
    settle_whole(harness);
    let asked = entered_since(gate, loaded);
    assert_eq!(asked, [""; 0], "nothing is asked for on a table hold's account");
    assert_eq!(answered(harness, held, "its table stands"), table_of([(a, one), (d, d_one)]));
    release(harness, held);

    // A change of the index renames none of its entries' loads. What an entry declares is
    // loaded at the version the index names, as for every wanted load.
    let [a, d] = assets("table/follows/loads");
    let d_one = offer(harness, d, text("d one"));
    let one = offer(harness, a, text_with("a one", [d]));
    let (held, d_two);
    {
        let _closed = gate.close();
        held = hold_table(harness, [(a, one)], 0);
        let before = stats(harness);
        offer(harness, a, text("a two"));
        let now = stats(harness);
        let same = (now.cancelled, now.charged_bytes) == (before.cancelled, before.charged_bytes);
        assert!(same, "a change of the index renames no load of a table hold's entries");
        d_two = offer(harness, d, text("d two"));
    }
    settle_whole(harness);
    assert_eq!(answered(harness, held, "its load ran on"), table_of([(a, one)]));
    assert!(is_pending(&harness.catalog().newest(a)), "nothing asked for the newer version");
    assert!(is_pending(&harness.catalog().get(d, d_one)), "the dependency's load was renamed");
    release(harness, held);
    let left = is_pending(&harness.catalog().get(d, d_two));
    assert!(left, "a dependency's version goes with the last load that wanted it");

    // An entry that is current without what it declares: a hold on a set of it lacks that,
    // and asks at the step's end.
    let [c, d] = assets("table/follows/lacks");
    let (one, delta) = current_without(harness, c, d);
    let loaded = gate.entered().len();
    let held = hold_table(harness, [(c, one)], 0);
    settle_whole(harness);
    let asked = entered_since(gate, loaded);
    let message = "a hold on a table lacks nothing, so the step's end asks for nothing";
    assert_eq!(asked, [""; 0], "{message}");
    assert_eq!(failure_of(harness.catalog().newest(d)), exhausted(d, delta));
    assert_eq!(answered(harness, held, "its one version is kept"), table_of([(c, one)]));
    release(harness, held);
}

/// *What a table hold does not pin.*
pub(super) fn a_table_holds_load_waits_at_the_versions_the_index_names<H: ResidencyHarness>(
    harness: &H,
    _gate: &Gate,
) {
    let [a, d] = assets("table/pins");
    let d_one = offer(harness, d, text("d one"));
    let d_two = offer(harness, d, text("d two, and larger"));
    let one = offer(harness, a, text_with("alpha", [d]));
    // The table's version of the dependency is resident and is not current; the index's
    // does not fit beside the dependant.
    let older = hold_table(harness, [(d, d_one)], 0);
    settle_whole(harness);
    assert_eq!(text_at(harness, d, d_one), Readiness::Ready("d one".into()));
    room(harness, 5);
    let table = table_of([(a, one), (d, d_one)]);
    let both = || harness.residency().hold_table(&table, PRIORITY);
    let held = both();
    settle_whole(harness);
    let refused = exhausted(a, one);
    let message = "an entry's load waits at the version the index names";
    assert_eq!(failure_of(pinned(harness, held)), refused, "{message}");
    assert_eq!(failure_of(harness.catalog().newest(d)), exhausted(d, d_two), "{message}");
    assert_eq!(text_at(harness, d, d_one), Readiness::Ready("d one".into()), "and is kept");
    let retry = both();
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, retry)), refused, "a retry fails the same way");

    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let fits = both();
    settle_whole(harness);
    assert_eq!(answered(harness, fits, "the index's version is current"), table);
    assert_eq!(newest_text(harness, d), ready_text(d_two, "d two, and larger"));
    // The limit is of loads: an entry that is published is kept as it is.
    room(harness, 0);
    let published = both();
    assert_eq!(answered(harness, published, "nothing is loaded"), table);
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    for held in [older, held, retry, fits, published] {
        release(harness, held);
    }
}

/// *Its own loads.*
pub(super) fn a_table_holds_own_loads_are_those_of_its_entries<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    // A load the step found in flight, each entry's failure being recorded before.
    let [a] = assets("table/own/found");
    let one = offer(harness, a, text("found"));
    refuse_entry(harness, (a, one));
    let held;
    {
        let _closed = gate.close();
        harness.catalog().request(a, one, PRIORITY);
        held = hold_table(harness, [(a, one)], 0);
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "a load a table hold's step found in flight is its own");
    }
    settle_whole(harness);
    assert_eq!(answered(harness, held, "published"), table_of([(a, one)]));
    release(harness, held);

    // Through a change of the index, which leaves the hold's load its own.
    let [a] = assets("table/own/renamed");
    let one = offer(harness, a, text("one"));
    refuse_entry(harness, (a, one));
    let held;
    {
        let _closed = gate.close();
        held = hold_table(harness, [(a, one)], 0);
        offer(harness, a, text("two"));
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "a load the index renames stays a table hold's own");
    }
    settle_whole(harness);
    assert_eq!(answered(harness, held, "published"), table_of([(a, one)]));
    release(harness, held);

    // The load of what an entry declares, which a claim keeps going when the entry's own is
    // refused.
    let [a, d] = assets("table/own/dependency");
    offer(harness, d, text("delta"));
    let one = offer(harness, a, text_with("alpha alpha", [d]));
    window(harness, 11);
    let held;
    {
        let _closed = gate.close();
        harness.catalog().request_newest(d, LoadPriority(9));
        held = hold_table(harness, [(a, one)], 0);
        assert!(is_pending(&pinned(harness, held)), "in flight");
        window(harness, 5);
        let answer = failure_of(pinned(harness, held));
        assert_eq!(answer, exhausted(a, one), "a dependency's load is not a table hold's own");
    }
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, held)), exhausted(a, one));
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);
}

/// *Its answer and the generation.*
pub(super) fn a_table_holds_answer_stands_while_the_generation_does<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let [a] = assets("table/generation");
    let one = offer(harness, a, text("one"));
    room(harness, 0);
    let earlier = hold_table(harness, [(a, one)], 0);
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, earlier)), exhausted(a, one), "a refusal is an answer");
    harness.residency().set_budgets(Budgets::UNBOUNDED);

    let before = generation(harness);
    let later;
    {
        let _closed = gate.close();
        harness.catalog().request(a, one, PRIORITY);
        later = hold_table(harness, [(a, one)], 0);
        assert!(is_pending(&pinned(harness, later)));
        let answer = failure_of(pinned(harness, earlier));
        assert_eq!(answer, exhausted(a, one), "another call's retry is not an earlier hold's");
        assert_eq!(generation(harness), before, "accepting a load moves nothing");
    }
    settle_whole(harness);
    assert!(generation(harness) > before, "the retry's end moves the generation");
    for held in [earlier, later] {
        let table = answered(harness, held, "each hold takes the outcome of the retry");
        assert_eq!(table, table_of([(a, one)]));
    }
    release(harness, earlier);
    release(harness, later);
}

/// *Two holds on one table, and a hold of each kind.*
pub(super) fn holds_share_the_versions_their_tables_name<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    // A second hold on the table retries what the first failed for, and the first goes.
    let [a, b] = assets("table/share/two");
    let one = offer(harness, a, text("a fits"));
    let two = offer(harness, b, text("b was refused"));
    let entries = [(a, one), (b, two)];
    room(harness, 6);
    let first = hold_table(harness, entries, 0);
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, first)), exhausted(b, two));
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let second;
    {
        let _closed = gate.close();
        second = hold_table(harness, entries, 0);
        assert_ne!(first, second);
        let before = stats(harness);
        release(harness, first);
        let now = stats(harness);
        let message = "a release cancels no load another hold on the table wants";
        assert_eq!(now.cancelled, before.cancelled, "{message}");
        let message = "a release unloads no version another hold on the table keeps";
        assert_eq!(now.unloaded, before.unloaded, "{message}");
        assert!(is_pending(&pinned(harness, second)));
    }
    settle_whole(harness);
    assert_eq!(answered(harness, second, "the retry is published"), table_of(entries));
    release(harness, second);

    // A hold of each kind on one version, released in both orders.
    for set_first in [true, false] {
        let [a] = assets(if set_first { "table/share/set" } else { "table/share/table" });
        let one = offer(harness, a, text("shared"));
        let (loaded, before) = (gate.entered().len(), stats(harness));
        let on_set = hold(harness, [a], 0);
        settle_whole(harness);
        let on_table = hold_table(harness, [(a, one)], 0);
        settle_whole(harness);
        assert_eq!(entered_since(gate, loaded), ["shared"], "one load for both");
        let now = stats(harness);
        let charged = (now.charged_bytes, now.resident_bytes);
        let once = (before.charged_bytes + 6, before.resident_bytes + 6);
        assert_eq!(charged, once, "a version a hold of each kind keeps is charged once");
        assert_eq!(now.holds, 2, "holds of both kinds are counted");

        let (goes, stays) = if set_first { (on_set, on_table) } else { (on_table, on_set) };
        let moved = generation(harness);
        release(harness, goes);
        assert_eq!(generation(harness), moved, "nothing was unloaded");
        assert!(harness.residency().pinned(goes).is_none(), "a released hold answers nothing");
        let refused = harness.residency().release(goes).expect_err("released already");
        assert_eq!(refused.kind(), ErrorKind::NotFound);
        assert_eq!(answered(harness, stays, "the other hold keeps it"), table_of([(a, one)]));
        release(harness, stays);
        assert!(is_pending(&harness.catalog().get(a, one)), "the last release unloads it");
        assert_eq!(stats(harness).charged_bytes, before.charged_bytes);
    }
}
