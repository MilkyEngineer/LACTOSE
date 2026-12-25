//! The reconciliation (`README.md`, "Reconciliation"): which frames are compared, the
//! substituted samples replaced and repaired, the oldest difference found, and the
//! rollback from it.

use std::collections::{BTreeMap, BTreeSet};

use lactose_core::{Result, StableKey, Tick};
use lactose_ecs::{Executor, RegionId, World};
use lactose_input::PlayerInput;
use lactose_net_api::{StagedFrame, StagedInbox};
use lactose_reflect::Registry;
use lactose_sim::{RunError, Simulation};

use super::{PredictError, Predictor, REPEAT_WINDOW, State, next, prev};
use crate::fact::{self, Checked, Fact, Judge, Mismatches, Resolved};
use crate::hook::{Popped, before, record};
use crate::reconcile::{Correction, CorrectionCause, Divergence, Reconciled, ResyncReason};

/// What a call found before anything was restored: the facts to compare at each tick and
/// every tick a rollback could start from, with its cause.
#[derive(Default)]
struct Plan {
    facts: BTreeMap<Tick, Vec<Resolved>>,
    /// At a tick that holds kept facts of an entity no frame of the call named, the facts
    /// whose absorbed differences count: the others were counted by the call that first
    /// compared them.
    fresh: BTreeMap<Tick, Vec<Resolved>>,
    points: BTreeMap<Tick, CorrectionCause>,
}

impl Predictor {
    #[expect(
        clippy::result_large_err,
        reason = "the run's public output: a failure hands the predictor back by value"
    )]
    pub(super) async fn run_reconcile(
        self,
        executor: &Executor,
    ) -> core::result::Result<(Self, Reconciled), PredictError> {
        let Self { mut simulation, mut state } = self;
        let present = simulation.tick();
        let popped = match record(simulation.world_mut()) {
            Ok(record) => core::mem::take(&mut record.popped),
            Err(error) => {
                return Err(PredictError { error, predictor: Some(state.join(simulation)) });
            }
        };
        let mut out = Reconciled::default();
        let mut plan = state.plan(popped, present, &mut out);
        let mut absorbed = BTreeMap::new();
        let mut mismatched = Vec::new();
        for &tick in plan.facts.keys() {
            if state.ring.slot(tick).is_some() {
                let checked = state.check(simulation.world().registry(), &plan, tick);
                if !checked.mismatches.is_empty() {
                    mismatched.push(tick);
                }
                absorbed.insert(tick, checked.absorbed);
            }
        }
        for tick in mismatched {
            plan.points.insert(tick, CorrectionCause::Mismatch);
        }
        let oldest = plan.points.keys().copied().reduce(|a, b| if before(b, a) { b } else { a });
        // What a tick a rollback re-simulates absorbed is counted there, against its new slot.
        for (&tick, within) in &absorbed {
            if oldest.is_none_or(|from| !before(from, tick)) {
                state.stats.absorbed.add(within);
            }
        }
        if let Some(from) = oldest {
            simulation =
                match state.rollback(simulation, executor, &plan, from, present, &mut out).await {
                    Ok(simulation) => simulation,
                    Err(failure) => {
                        state.count(&out);
                        return Err(state.failed(failure));
                    }
                };
        }
        let world = simulation.world_mut();
        state.horizon(world);
        if out.resync.is_none()
            && let Some(server) =
                world.service::<StagedInbox>().and_then(|inbox| inbox.oldest_after(present))
        {
            out.resync = Some(ResyncReason::Behind { server, present });
        }
        state.count(&out);
        Ok((state.join(simulation), out))
    }
}

impl State {
    /// Adds what a reconciliation did to the counters: all of it, or, for one whose
    /// rollback failed part way, what it did before the failure.
    fn count(&mut self, out: &Reconciled) {
        let stats = &mut self.stats;
        stats.frames_reconciled += u64::from(out.frames);
        for correction in &out.corrections {
            stats.corrections += 1;
            stats.mismatched_entities += u64::from(correction.divergence.entities);
            stats.mismatched_fields += u64::from(correction.divergence.fields);
            stats.deepest_correction = stats.deepest_correction.max(correction.depth);
        }
    }

    /// The facts of one frame the reconciliation acts on, each resolved and learned in the
    /// frame's order.
    ///
    /// What the server has claimed is what its frames say, not what the world made of them: a
    /// spawn with a slot of an entity the map knows is a release, though the hook found
    /// nothing claimed (a claim it left out, an entity the prediction world despawned too
    /// early), and a tombstone ends the claim of one it found a proxy. Else a removal behind
    /// the release would be written over the proxy.
    ///
    /// A tombstone of an entity the map knows that the hook told no fact of is one its step
    /// left out: what the server ended stood in the ticks before the step all the same, and
    /// may be kept there. It is a fact as one of a `raised` entity is: what the step's own slot
    /// holds, if anything, is of the document a later frame of the step brought.
    fn resolve(&mut self, frame: &StagedFrame, facts: Vec<Fact>) -> Vec<Resolved> {
        let known = &mut self.known;
        let released = |key| {
            facts.iter().any(|fact| matches!(fact, Fact::Released { .. }) && fact.key() == key)
        };
        let unseen: Vec<Fact> = frame
            .spawns
            .iter()
            .filter(|(_, spawn)| spawn.slot.is_some())
            .map(|(&net, spawn)| (spawn.key(net), spawn))
            .filter(|&(key, _)| known.contains_key(&key) && !released(key))
            .map(|(key, spawn)| Fact::Released {
                key,
                region: spawn.region,
                components: spawn.components.clone(),
            })
            .collect();
        let mut resolved: Vec<Resolved> = unseen
            .into_iter()
            .chain(facts)
            .filter_map(|fact| {
                let resolved = fact.resolve(known)?;
                resolved.fact.learn(resolved.region, known);
                Some(resolved)
            })
            .collect();
        for &key in frame.despawns.keys() {
            // One the hook told a fact of was learned above, and is known no longer.
            if known.remove(&key).is_some() {
                let fact = Fact::Destroyed { key, claimed: true, raised: true };
                resolved.push(Resolved { fact, region: None });
            }
        }
        resolved
    }

    /// Classifies the frames the hook popped, oldest first, by the README's four rules;
    /// replaces and repairs the ring's samples in ascending input tick; and returns the
    /// facts to compare (a band frame's, its exact rows dropped, at the restart's slot; the
    /// kept ones at the tick they were kept at, first) with the substitution points.
    /// Replaces the regions of claimed entities at a full frame and learns them from every
    /// fact it keeps.
    fn plan(&mut self, popped: Vec<Popped>, present: Tick, out: &mut Reconciled) -> Plan {
        let mut plan = Plan::default();
        let mut replaced: Vec<(Tick, CorrectionCause)> = Vec::new();
        let mut band: Vec<Resolved> = Vec::new();
        // The kept ticks with an entity whose kept facts a frame of this call named.
        let mut touched: BTreeSet<(Tick, StableKey)> = BTreeSet::new();
        if let Some(oldest) = self.ring.oldest() {
            self.kept.retain(|&tick, _| !before(tick, oldest));
        }
        self.forget_substitutions(present);
        let newest_full = popped.iter().rposition(|popped| popped.frame.full);
        for (index, popped) in popped.into_iter().enumerate() {
            let tick = popped.frame.tick;
            let confirm = |out: &mut Reconciled| {
                out.frames += 1;
                out.confirmed = Some(tick);
            };
            // Rule 1, and rule 2's first half: the newest full frame restarts the ring at
            // the tick it was applied at and supersedes what was popped before it.
            match newest_full {
                Some(full) if index < full => {
                    confirm(out);
                    continue;
                }
                Some(full) if index == full => {
                    self.ring.rebuild_at(popped.applied_at);
                    let restart = popped.applied_at;
                    self.awaiting.retain(|&tick| before(restart, tick));
                    // Every tick a call acted on is at or before the restart, so the
                    // restart alone skips their repeats.
                    self.substituted.clear();
                    self.restart = Some(restart);
                    // A full frame states every entity the server has claimed for the
                    // player, so it replaces the map: an entry whose tombstone was lost
                    // (a resync's gap) goes here.
                    self.known = popped
                        .frame
                        .spawns
                        .iter()
                        .filter(|(_, spawn)| spawn.slot.is_none())
                        .map(|(&net, spawn)| (spawn.key(net), spawn.region))
                        .collect();
                    for key in popped.frame.despawns.keys() {
                        self.known.remove(key);
                    }
                    self.kept.clear();
                    touched.clear();
                    confirm(out);
                    continue;
                }
                _ => {}
            }
            // Rule 2's second half: a frame from the band between the full frame's tick and
            // the restart has its facts but exact rows compared at the restart's slot (or
            // kept), since its own slot is gone; the first later frame that carries an entity
            // restates its rows, never its tombstone, move, removal, claim or release.
            if let Some(restart) = self.ring.rebuilt_at()
                && before(tick, restart)
            {
                let mut facts = self.resolve(&popped.frame, popped.facts);
                facts.retain(|resolved| !matches!(resolved.fact, Fact::Rows { .. }));
                self.keep(facts, tick, restart, popped.applied_at, &mut touched, &mut band);
                confirm(out);
                continue;
            }
            let Some(oldest) = self.ring.oldest() else { break };
            if before(tick, oldest) {
                out.resync = Some(ResyncReason::TooOld { frame: tick, oldest });
                break;
            }
            let Some(frame_replaced) = self.substitutions(&popped, present, oldest) else {
                out.resync = Some(ResyncReason::TooOld { frame: tick, oldest });
                break;
            };
            replaced.extend(frame_replaced);
            let facts = self.resolve(&popped.frame, popped.facts);
            let mut compared = plan.facts.remove(&tick).unwrap_or_default();
            self.keep(facts, tick, tick, popped.applied_at, &mut touched, &mut compared);
            if !compared.is_empty() {
                plan.facts.insert(tick, compared);
            }
            confirm(out);
        }
        // Before the facts of a frame for the restart's own tick.
        if let Some(restart) = self.ring.rebuilt_at()
            && !band.is_empty()
        {
            band.extend(plan.facts.remove(&restart).unwrap_or_default());
            plan.facts.insert(restart, band);
        }
        // Kept facts are older than any frame for their tick, so they come first.
        for (&at, kept) in &self.kept {
            let own = plan.facts.remove(&at).unwrap_or_default();
            if kept.iter().any(|resolved| !touched.contains(&(at, resolved.fact.key()))) {
                let fresh = kept.iter().filter(|r| touched.contains(&(at, r.fact.key())));
                plan.fresh.insert(at, fresh.chain(&own).cloned().collect());
            }
            plan.facts.insert(at, kept.iter().cloned().chain(own).collect());
        }
        let base = self.ring.oldest().unwrap_or(present);
        replaced.sort_by_key(|&(tick, _)| tick.0.wrapping_sub(base.0));
        for (tick, cause) in replaced {
            if self.replace_sample(tick, cause) {
                plan.points.entry(prev(tick)).or_insert(cause);
            }
        }
        plan
    }

    /// Folds into the kept facts those of `facts`, compared at `tick` by the rules and
    /// popped at `applied`, that `kept_at` places there, noting their entities in
    /// `touched`; adds the rest to `compared`, the facts to compare at `tick`.
    ///
    /// A release with a later frame of its step behind it, and a tombstone whose own step
    /// raised the entity again, is never compared at that step's slot, which holds the proxy as
    /// the later frames left it: those the hook wrote as no fact, and no replay follows a
    /// correction at that slot to write them again. Nor is what is kept of the entity there,
    /// which it ends. It then goes where any fact does, to `tick` or to an earlier step's slot
    /// that keeps something of the entity, whose replay reaches the step; and nowhere if `tick`
    /// is the step's (a full frame the step popped restarted the ring there, and no replay
    /// reaches the step), with what the step stated of the entity before it. `stated` is the
    /// frame's own tick: at `applied`, the frame is the step's last, and its release is compared
    /// there, since a replay of the step leaves it to that slot's facts.
    fn keep(
        &mut self,
        facts: Vec<Resolved>,
        stated: Tick,
        tick: Tick,
        applied: Tick,
        touched: &mut BTreeSet<(Tick, StableKey)>,
        compared: &mut Vec<Resolved>,
    ) {
        for resolved in facts {
            let key = resolved.fact.key();
            let proxy = match resolved.fact {
                Fact::Destroyed { raised, .. } => raised,
                Fact::Released { .. } => stated != applied,
                _ => false,
            };
            if proxy {
                if let Some(kept) = self.kept.get_mut(&applied) {
                    kept.retain(|kept| kept.fact.key() != key);
                }
                self.kept.retain(|_, kept| !kept.is_empty());
                if tick == applied {
                    compared.retain(|earlier| earlier.fact.key() != key);
                    continue;
                }
            }
            // Asked once the step's slot keeps nothing of the entity: what an earlier step's
            // keeps of it is then what the release or tombstone follows.
            match self.kept_at(&resolved, tick, applied) {
                Some(at) => {
                    let Some(resolved) = self.confined(resolved, at, applied) else { continue };
                    // A move or removal folded into the entity's statement states no
                    // component, so what the tolerance absorbed of it is not counted again.
                    let states = matches!(resolved.fact, Fact::Claimed { .. } | Fact::Rows { .. });
                    if fact::fold(self.kept.entry(at).or_default(), resolved) && states {
                        touched.insert((at, key));
                    }
                }
                None => compared.push(resolved),
            }
        }
        debug_assert_eq!(
            self.still_claims(tick),
            None,
            "what is kept of an entity the server no longer has claimed ends with its end"
        );
    }

    /// An entity whose kept facts break their rule (`README.md`, "Reconciliation"), if any,
    /// after a frame compared at `tick` was classified: the server's frames have it claimed no
    /// longer, yet the newest fact kept of it at `tick` or later is no release or tombstone. A
    /// rollback of a later call would write the fact, and nothing would end what it states.
    fn still_claims(&self, tick: Tick) -> Option<StableKey> {
        let mut newest: BTreeMap<StableKey, (Tick, &Fact)> = BTreeMap::new();
        for (&at, kept) in self.kept.iter().filter(|&(&at, _)| !before(at, tick)) {
            for resolved in kept {
                let entry = newest.entry(resolved.fact.key()).or_insert((at, &resolved.fact));
                if !before(at, entry.0) {
                    *entry = (at, &resolved.fact);
                }
            }
        }
        let ends = |fact: &Fact| matches!(fact, Fact::Released { .. } | Fact::Destroyed { .. });
        newest
            .into_iter()
            .find(|&(key, (_, fact))| !self.known.contains_key(&key) && !ends(fact))
            .map(|(key, _)| key)
    }

    /// The tick a fact compared at `tick` by the rules, popped at `applied`, is kept at
    /// instead, if any. It follows the newest tick at or after `tick` holding kept facts
    /// about its entity, and is compared there; but if it places the entity in a region the
    /// slot it is compared at lacks (`lacked`) and slot `applied` holds, it is kept at
    /// `applied`: a correction at that slot could not place it there, or would place it in
    /// what a later step's load replaces, and the hook applied it at `applied`. A region
    /// slot `applied` does not hold is logged, a sender defect or a region made irrelevant
    /// again: where its own slot lacks it too the comparison skips it, where that slot holds
    /// what a later load replaced the fact is compared there and ends with it, and `confined`
    /// keeps both out of the kept facts.
    fn kept_at(&self, resolved: &Resolved, tick: Tick, applied: Tick) -> Option<Tick> {
        let key = resolved.fact.key();
        let follows = self
            .kept
            .iter()
            .filter(|(_, kept)| kept.iter().any(|kept| kept.fact.key() == key))
            .map(|(&at, _)| at)
            .reduce(|a, b| if before(a, b) { b } else { a })
            .filter(|&at| !before(at, tick));
        let compared = follows.unwrap_or(tick);
        let Some(region) = self.lacked(resolved, compared, applied) else { return follows };
        if self.ring.slot(applied).is_some_and(|slot| slot.regions.contains(&region)) {
            return Some(applied);
        }
        let held = self.ring.slot(compared).is_some_and(|slot| slot.regions.contains(&region));
        let what = if held {
            "a fact is of a region loaded again after its slot and gone by the popped tick: \
             compared at its slot, whose region ended"
        } else {
            "a fact names a region neither its slot nor the popped tick holds: skipped"
        };
        tracing::warn!(target: "predict", ?key, ?region, tick = compared.0, "{what}");
        follows
    }

    /// `resolved`, which follows its entity's kept facts at `at`, as it is folded there: if
    /// it names a region slot `at` lacks (neither slot holds it, and `kept_at` logged it),
    /// the region is skipped as the comparison skips it, so the kept statement keeps the
    /// region it names and a rollback through `at` still places the entity. A move is
    /// dropped; a claimed spawn takes the region the entity's kept facts there name, so its
    /// components still fold. A kept release or tombstone names none, the entity being
    /// absent from the record at `at`, and a claim after it is dropped, as one about an
    /// absent entity in such a region is skipped.
    fn confined(&self, mut resolved: Resolved, at: Tick, applied: Tick) -> Option<Resolved> {
        if self.lacked(&resolved, at, applied).is_none() {
            return Some(resolved);
        }
        let key = resolved.fact.key();
        match &mut resolved.fact {
            Fact::Moved { .. } => None,
            Fact::Claimed { region, .. } => {
                let kept = self.kept.get(&at)?.iter().filter(|kept| kept.fact.key() == key);
                let kept_region = kept.map(|kept| kept.region).next()??;
                *region = kept_region;
                resolved.region = Some(kept_region);
                Some(resolved)
            }
            _ => Some(resolved),
        }
    }

    /// The region `resolved`, popped at `applied`, is of, if a correction at slot `tick` could
    /// not place the entity there to stay: the slot lacks the region, or a step after `tick`,
    /// up to `applied`'s, loaded it again, and what stood in it at the slot ended with it. An
    /// entity the slot records in the region that had left it before each such step, by the
    /// slots as they are, lived through them: what is stated of it is of the region the slot
    /// holds, and at a later slot would undo what the entity has done since.
    ///
    /// The region is a claimed spawn's or move's own; for a removal or exact rows, the one the
    /// slot records the entity in, or, absent from it, the one the predictor knows it in. A
    /// release and a tombstone need none: what they leave the hook's replay makes again.
    fn lacked(&self, resolved: &Resolved, tick: Tick, applied: Tick) -> Option<RegionId> {
        let slot = self.ring.slot(tick)?;
        let key = resolved.fact.key();
        let recorded = slot.record.get(&key).map(|entry| entry.region);
        let region = match &resolved.fact {
            Fact::Claimed { region, .. } | Fact::Moved { region, .. } => *region,
            Fact::Removed { .. } | Fact::Rows { .. } => recorded.or(resolved.region)?,
            Fact::Released { .. } | Fact::Destroyed { .. } => return None,
        };
        let replaced = || {
            self.ring.loaded_since(tick, applied, region)
                && (recorded != Some(region) || self.ring.taken_since(tick, applied, region, key))
        };
        (!slot.regions.contains(&region) || replaced()).then_some(region)
    }

    /// The substitutions a frame reports and the repairs it makes due, by input tick,
    /// with the awaited repairs updated and the first reports remembered and counted;
    /// `None` if one of them reaches before `oldest`, which is `TooOld`, and then nothing
    /// changed. A repeat, a tick a call already acted on as substituted (`substituted`,
    /// an earlier frame of this call's included), is skipped and arms no repair: rolling
    /// back again would re-simulate claims and releases an earlier call reconciled, which
    /// a replay never re-applies. A due repair of such a tick, armed by a first report of
    /// the tick before it, is a re-substitution: its substitute continues the new one, and
    /// the repair after it is due again.
    fn substitutions(
        &mut self,
        popped: &Popped,
        present: Tick,
        oldest: Tick,
    ) -> Option<Vec<(Tick, CorrectionCause)>> {
        let restart = self.restart;
        let skipped = |tick: Tick| restart.is_some_and(|restart| !before(restart, tick));
        let mut awaiting = self.awaiting.clone();
        let mut first = Vec::new();
        let mut replaced = Vec::new();
        for &tick in &popped.frame.substituted {
            // Before the horizon check: a repeat is no `TooOld`, wherever the ring stands.
            if skipped(tick) || self.substituted.contains(&tick) {
                continue;
            }
            if before(prev(tick), oldest) {
                return None;
            }
            if before(present, tick) {
                tracing::warn!(
                    target: "predict",
                    tick = tick.0,
                    "the server substituted an input tick the prediction world has not run: \
                     skipped"
                );
                continue;
            }
            awaiting.remove(&tick);
            awaiting.insert(next(tick));
            first.push(tick);
            replaced.push((tick, CorrectionCause::Substituted));
        }
        let frame = popped.frame.tick;
        while let Some(tick) = awaiting.iter().copied().find(|&tick| !before(frame, tick)) {
            awaiting.remove(&tick);
            if skipped(tick) || before(present, tick) {
                continue;
            }
            if before(prev(tick), oldest) {
                return None;
            }
            if self.substituted.contains(&tick) {
                awaiting.insert(next(tick));
                replaced.push((tick, CorrectionCause::Substituted));
            } else {
                replaced.push((tick, CorrectionCause::Repaired));
            }
        }
        self.awaiting = awaiting;
        self.stats.substitutions += first.len() as u64;
        self.substituted.extend(first);
        Some(replaced)
    }

    /// Forgets the substitutions acted on, and the restart, that the ring no longer holds
    /// and that are more than [`REPEAT_WINDOW`] ticks before `present`.
    fn forget_substitutions(&mut self, present: Tick) {
        let window = Tick(present.0.wrapping_sub(REPEAT_WINDOW));
        let oldest = self.ring.oldest();
        let forgotten =
            |tick: Tick| before(tick, window) && oldest.is_none_or(|oldest| before(tick, oldest));
        self.substituted.retain(|&tick| !forgotten(tick));
        if self.restart.is_some_and(forgotten) {
            self.restart = None;
        }
    }

    /// Replaces the ring's sample of the local player for input tick `tick`: with the
    /// previous tick's (as replaced) through `PlayerInput::substitute`, or with its own
    /// through `PlayerInput::after_substitute` against the previous tick's. Whether that
    /// changed its bytes, which alone makes `tick - 1` a correction point: slot `tick`
    /// already ran a replacement equal to the sample, so the replacement is no reason to
    /// roll back; a fact the tolerance absorbed stays absorbed, as without it. A sample
    /// that does not decode is logged and left.
    fn replace_sample(&mut self, tick: Tick, cause: CorrectionCause) -> bool {
        let player = self.local.player;
        let decode = |bytes: &[u8]| {
            PlayerInput::from_sample_bytes(bytes)
                .inspect_err(|error| {
                    tracing::warn!(
                        target: "predict",
                        tick = tick.0,
                        %error,
                        "a recorded sample does not decode: not replaced"
                    );
                })
                .ok()
        };
        // A slot without the player's sample (the first, or one after a resync) applied
        // none, which the server's substitute treats as the idle sample.
        let applied =
            match self.ring.slot(prev(tick)).and_then(|slot| slot.input.inputs.get(&player)) {
                Some(sample) => match decode(&sample.sample) {
                    Some(applied) => applied,
                    None => return false,
                },
                None => PlayerInput::IDLE,
            };
        let Some(sample) =
            self.ring.slot_mut(tick).and_then(|slot| slot.input.inputs.get_mut(&player))
        else {
            return false;
        };
        let replacement = match cause {
            CorrectionCause::Repaired => match decode(&sample.sample) {
                Some(own) => own.after_substitute(&applied),
                None => return false,
            },
            _ => applied.substitute(),
        };
        // The mark is the journal's: by `lactose_sim::InputApplier`'s rule, of the entry,
        // what an applier writes depends on the sample and its input tick alone, never on
        // the mark, so it changes no tick.
        sample.substituted = cause == CorrectionCause::Substituted;
        let replacement = replacement.to_sample_bytes();
        if sample.sample == replacement {
            return false;
        }
        sample.sample = replacement.to_vec();
        true
    }

    /// Restores the slot of `from`, corrects it and re-simulates every tick after it to
    /// `present`, comparing and correcting again at every tick with facts. A failure hands
    /// the simulation back where the world survived, the ring trimmed to its tick.
    #[expect(
        clippy::result_large_err,
        reason = "sim's `RunError`, which hands the simulation back by value"
    )]
    async fn rollback(
        &mut self,
        mut simulation: Simulation,
        executor: &Executor,
        plan: &Plan,
        from: Tick,
        present: Tick,
        out: &mut Reconciled,
    ) -> core::result::Result<Simulation, RunError> {
        let kept = |error, simulation| RunError { error, simulation: Some(simulation) };
        let slot = self.ring.slot(from).expect("a correction point is held by the ring");
        let world = simulation.world_mut();
        if let Err(error) = world.restore(&slot.world) {
            return Err(kept(error, simulation));
        }
        let had_physics = slot.physics.is_some();
        if let Some(physics) = &slot.physics
            && let Err(error) = lactose_physics_api::restore(world, physics)
        {
            self.ring.truncate_after(from);
            return Err(kept(error, simulation));
        }
        let cause = plan.points.get(&from).copied().unwrap_or(CorrectionCause::Mismatch);
        let facts = plan.facts.get(&from).map_or(&[][..], Vec::as_slice);
        // What it absorbed was counted by the call's first comparison of the same slot.
        let mismatches = self.check(world.registry(), plan, from).mismatches;
        out.corrections.push(self.correct(
            world,
            from,
            facts,
            mismatches,
            cause,
            had_physics,
            present,
        ));
        out.resimulated = present.0.wrapping_sub(from.0);
        let mut tick = from;
        while tick != present {
            tick = next(tick);
            let slot = self.ring.slot(tick).expect("the ring holds every tick to the present");
            let stored = slot.input.clone();
            let mut input = stored.clone();
            // The first application stamped them.
            input.failures.clear();
            if let Err(error) = replay(simulation.world_mut(), slot.frames.clone()) {
                self.ring.truncate_after(prev(tick));
                return Err(kept(error, simulation));
            }
            simulation = match simulation.step(executor, input).await {
                Ok(simulation) => simulation,
                Err(mut failure) => {
                    if let Some(simulation) = &mut failure.simulation {
                        let _ = record(simulation.world_mut()).map(|record| record.replay = None);
                        self.ring.truncate_after(simulation.tick());
                    }
                    return Err(failure);
                }
            };
            self.stats.ticks_resimulated += 1;
            let world = simulation.world_mut();
            if let Err(error) = self.finish_step(world, stored, true) {
                self.ring.truncate_after(tick);
                return Err(kept(error, simulation));
            }
            let facts = plan.facts.get(&tick).map_or(&[][..], Vec::as_slice);
            let Checked { mut mismatches, absorbed } = self.check(world.registry(), plan, tick);
            self.stats.absorbed.add(&absorbed);
            // The record holds the claimed alone, and a replay claims nothing: an entity a
            // fact of the tick claims and a later one ends stands here as the proxy it was
            // before its claim, which the record does not show.
            for resolved in facts {
                match resolved.fact {
                    Fact::Destroyed { key, claimed: true, .. } if world.contains(key) => {
                        mismatches.entry(key).or_insert(0);
                    }
                    _ => {}
                }
            }
            if !mismatches.is_empty() {
                let cause = CorrectionCause::Mismatch;
                out.corrections
                    .push(self.correct(world, tick, facts, mismatches, cause, true, present));
            }
        }
        Ok(simulation)
    }

    /// The plan's facts of `tick` compared with its slot: the mismatches of them all, and
    /// what the tolerance absorbed of those the call counts.
    fn check(&self, registry: &Registry, plan: &Plan, tick: Tick) -> Checked {
        let judge = Judge { registry, tolerance: &self.tolerance };
        let facts = plan.facts.get(&tick).map_or(&[][..], Vec::as_slice);
        let (Some(slot), false) = (self.ring.slot(tick), facts.is_empty()) else {
            return Checked::default();
        };
        let before = self.ring.slot(prev(tick));
        let mut checked = fact::check(facts, slot, before, &judge);
        if let Some(fresh) = plan.fresh.get(&tick) {
            checked.absorbed = fact::check(fresh, slot, before, &judge).absorbed;
        }
        checked
    }

    /// Writes the facts of `tick` into `world`, which is at that tick, tells the physics
    /// which rows were written, and takes the slot again (its physics part only if it had
    /// one, `physics`); the correction it made.
    #[expect(clippy::too_many_arguments, reason = "one correction's inputs, private")]
    fn correct(
        &mut self,
        world: &mut World,
        tick: Tick,
        facts: &[Resolved],
        mismatches: Mismatches,
        cause: CorrectionCause,
        physics: bool,
        present: Tick,
    ) -> Correction {
        let written: Vec<_> =
            fact::write(world, self.local, &self.recorded, facts).into_iter().collect();
        if self.physics
            && !written.is_empty()
            && let Err(error) = lactose_physics_api::corrected(world, &written)
        {
            tracing::warn!(target: "predict", %error, "the physics was not told of a correction");
        }
        if let Some(slot) = self.ring.slot(tick) {
            let (input, frames) = (slot.input.clone(), slot.frames.clone());
            let slot = self.take(world, input, frames, physics);
            self.ring.replace(slot);
        }
        let divergence = Divergence {
            entities: u32::try_from(mismatches.len()).unwrap_or(u32::MAX),
            fields: mismatches.values().fold(0u32, |sum, &fields| sum.saturating_add(fields)),
        };
        let cause = if mismatches.is_empty() { cause } else { CorrectionCause::Mismatch };
        Correction {
            tick,
            depth: present.0.wrapping_sub(tick.0),
            cause,
            entities: written,
            divergence,
        }
    }
}

/// Hands the hook the frames to apply in the next step instead of popping.
fn replay(world: &mut World, frames: Vec<super::FrameRef>) -> Result<()> {
    record(world)?.replay = Some(frames);
    Ok(())
}
