//! Random runs of the packer over a real server's world, a poor link and a real client's
//! world: what the runs taken in from `lactose-net-host` leave perfect is not here. The
//! channel loses what the datagrams lose, the client's requests are spaced, a cut and its
//! documents are late, and the budget may be too small for what changes.

use lactose_ecs::{LayoutConfig, RegionId};
use lactose_net_host::interest::SendBudget;
use lactose_net_host::wire::DATAGRAM_STATE;

use super::common::*;
use crate::pack::JoinBudget;

const R1: RegionId = REGIONS[0];
const R2: RegionId = REGIONS[1];

/// One run of `ticks`, then of what it takes the packer to say what is left to say.
fn run(seed: u64, ticks: u32, budget: SendBudget) -> Replication {
    let executor = executor(2);
    let mut replication = Replication::new(LayoutConfig::default(), 40, &[R1, R2], seed);
    replication.set_budget(budget, JoinBudget::default());
    let mut cooked = CookedChurn::new(&mut replication, 0..0);
    cooked.gated = false;
    replication.link = LinkConfig::POOR;
    replication.channel_lossy = true;
    replication.spaced = true;
    replication.lag = 6;
    replication.doc_delay = (0, 20);
    replication.cut_delay = (0, 4);
    replication.app.store_delay = (0, 4);
    let mut script = Rng::new(seed * 31);
    let mut events = Rng::new(seed * 77 + 5);
    let mut next = 41;
    for n in 0..ticks {
        churn(replication.world_mut(), &mut script, &mut next);
        cooked.step(&mut replication, &mut events, n);
        change_interest(&mut replication, &mut script, next, cooked.fixed());
        if n % 170 == 120 {
            replication.change(Change::Resync);
        }
        if n == ticks / 2 {
            replication.change(Change::FullGather);
        }
        replication.tick(&executor);
    }
    calm(&mut replication, &executor, next);
    // A request that waits for its spacing, and the round trips of a channel that loses.
    for _ in 0..1200 {
        let packer = &replication.packer;
        if packer.waiting().is_empty() && packer.joining().is_empty() && !replication.owes() {
            break;
        }
        replication.tick(&executor);
    }
    for _ in 0..60 {
        replication.tick(&executor);
    }
    replication
}

#[test]
fn the_client_converges_over_a_channel_that_loses_and_late_documents() {
    for seed in 1..=6 {
        println!("seed {seed}");
        let replication = run(seed, 500, SendBudget::default());
        replication.assert_converged(&format!("seed {seed}"));
        assert!(replication.cuts >= 3, "seed {seed}: {} cuts", replication.cuts);
    }
}

#[test]
fn the_client_converges_at_a_quarter_of_the_budget() {
    let budget = SendBudget { bytes_per_packet: 275, ..SendBudget::default() };
    for seed in 11..=14 {
        println!("seed {seed}");
        let replication = run(seed, 400, budget);
        replication.assert_converged(&format!("seed {seed}"));
        let longest =
            replication.sent.iter().filter(|bytes| bytes[0] == DATAGRAM_STATE).map(Vec::len).max();
        assert!(longest.is_some_and(|longest| longest <= 275), "seed {seed}: {longest:?}");
    }
}

#[test]
#[ignore = "200 seeds"]
fn the_client_converges_over_many_seeds() {
    for seed in 100..300 {
        println!("seed {seed}");
        let bytes = if seed % 2 == 0 { 1100 } else { 300 };
        let budget = SendBudget { bytes_per_packet: bytes, ..SendBudget::default() };
        run(seed, 400, budget).assert_converged(&format!("seed {seed}"));
    }
}

#[test]
fn one_script_run_twice_makes_the_same_bytes() {
    let first = run(5, 300, SendBudget::default());
    let second = run(5, 300, SendBudget::default());
    assert!(first.sent.len() > 200, "{} datagrams", first.sent.len());
    assert!(first.sent == second.sent);
}
