//! The rules of `io_pool.rs`'s own text, applied to one run's arms. What a run answers here is
//! half of an answer: two runs an hour apart must agree.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::timing::percentile;

/// The slice background work yields at (architecture section 5.1): more than this between two
/// pools' read frames is contention.
const CONTENDED: Duration = Duration::from_micros(500);

/// The most an arm's two passes may differ by, at their read frames' 90th percentile.
const REPEATS: Duration = Duration::from_micros(250);

/// The fewest read frames of a pass that say anything.
const ENOUGH: usize = 10;

/// The longest a region may take to be drawn, and another caller's request to be answered.
const SOON: Duration = Duration::from_secs(1);

/// What the rules read of one pass of an arm.
#[derive(Clone, Debug)]
pub struct Reading {
    /// The steps at the borders that ran beside a pool thread's read.
    pub read_frames: Vec<Duration>,
    /// The worst time to drawn, the join among them.
    pub drawn: Duration,
    /// The longer of the other caller's two waits beside the join.
    pub waited: Duration,
}

/// What the rules read of one arm.
#[derive(Clone, Debug)]
pub struct Judged {
    /// Whether its pack was to be cold and was not shown to be: no rule may read it.
    pub not_cold: bool,
    pub passes: Vec<Reading>,
}

/// The arms of a run, by number.
pub type Arms = BTreeMap<u32, Judged>;

/// What a rule answers, or why the run gives it no result.
pub type Answer = Result<String, String>;

/// The two passes of arm `number`, its pack as cold as it should be.
fn passes(arms: &Arms, number: u32) -> Result<&[Reading; 2], String> {
    let arm = arms.get(&number).ok_or_else(|| format!("arm {number} was not run"))?;
    if arm.not_cold {
        return Err(format!("arm {number} was not shown cold"));
    }
    arm.passes[..].try_into().map_err(|_| format!("arm {number} has not two passes"))
}

/// The 90th percentile of `steps`, of which there is one at the least.
pub fn p90(mut steps: Vec<Duration>) -> Duration {
    steps.sort_unstable();
    percentile(&steps, 0.9)
}

/// Whether `figure` of arm `number` is within `bound`, as both of its passes say.
fn within(
    arms: &Arms,
    number: u32,
    figure: fn(&Reading) -> Duration,
    bound: Duration,
) -> Result<bool, String> {
    let [one, other] = passes(arms, number)?.each_ref().map(|pass| figure(pass) <= bound);
    if one == other {
        Ok(one)
    } else {
        Err(format!("arm {number}'s two passes fall on either side of {bound:?}"))
    }
}

/// Rule 1, verification's row "Client IO pool size": what the client's pool should be.
pub fn pool_size(arms: &Arms) -> Answer {
    let mut read = BTreeMap::new();
    for number in 1..=6 {
        read.insert(number, passes(arms, number)?);
    }
    let few: Vec<_> = read
        .iter()
        .map(|(number, passes)| (number, passes.each_ref().map(|pass| pass.read_frames.len())))
        .filter(|(_, counts)| counts.iter().any(|&count| count < ENOUGH))
        .map(|(number, [one, other])| format!("arm {number} {one} and {other}"))
        .collect();
    if !few.is_empty() {
        return Err(format!("too few frames ran beside a read: {}", few.join(", ")));
    }
    let mut both = BTreeMap::new();
    for (&number, passes) in &read {
        let [one, other] = passes.each_ref().map(|pass| pass.read_frames.clone());
        both.insert(number, p90([&one[..], &other].concat()));
        if p90(one).abs_diff(p90(other)) > REPEATS {
            return Err(format!("arm {number}'s two passes are more than 0.25 ms apart"));
        }
    }

    let over = |number, one| both[&number] > both[&one] + CONTENDED;
    if !over(3, 1) && !over(6, 4) {
        return Ok("no contention: half the cores stays".to_owned());
    }
    // The client's threads, which are the number of their cold arm too.
    let threads = if over(2, 1) || over(5, 4) { 1 } else { 2 };
    if read[&threads].iter().all(|pass| pass.drawn <= SOON) {
        Ok(format!("contention: the client takes {threads}"))
    } else {
        Ok(format!(
            "contention, and {threads} draws a region after more than a second: a planner's"
        ))
    }
}

/// Rule 2, verification's row "Utility QoS and IO on Apple": whether the pool's class stays.
pub fn class(arms: &Arms) -> Answer {
    if within(arms, 8, |pass| pass.drawn, SOON)? {
        return Ok("within a second beside the competing read: utility stays".to_owned());
    }
    let [one, other] = passes(arms, 8)?;
    if within(arms, 9, |pass| pass.drawn, one.drawn.max(other.drawn) / 2)? {
        return Ok("over a second, and at most half of it with no class: a planner's".to_owned());
    }
    Ok("over a second, and over half of it with no class: utility stays, the throttle not the cause"
        .to_owned())
}

/// Rule 3, D173's clause: whether the one FIFO queue starves another caller.
pub fn queue(arms: &Arms) -> Answer {
    let mut soon = true;
    for number in 1..=3 {
        soon &= within(arms, number, |pass| pass.waited, SOON)?;
    }
    let answer =
        if soon { "within a second: one FIFO queue stays" } else { "over a second: a planner's" };
    Ok(answer.to_owned())
}

/// Nine arms that agree and answer soon, each pass with [`ENOUGH`] read frames of 1 ms.
#[cfg(test)]
fn calm() -> Arms {
    let pass = Reading {
        read_frames: vec![Duration::from_millis(1); ENOUGH],
        drawn: Duration::from_millis(200),
        waited: Duration::from_millis(50),
    };
    let arm = Judged { not_cold: false, passes: vec![pass; 2] };
    (1..=9).map(|number| (number, arm.clone())).collect()
}

/// Changes pass `at` of arm `number`.
#[cfg(test)]
fn change(arms: &mut Arms, number: u32, at: usize, change: impl FnOnce(&mut Reading)) {
    change(&mut arms.get_mut(&number).unwrap().passes[at]);
}

/// Makes each read frame of both passes of arm `number` last `micros`.
#[cfg(test)]
fn slow(arms: &mut Arms, number: u32, micros: u64) {
    for at in 0..2 {
        change(arms, number, at, |pass| pass.read_frames.fill(Duration::from_micros(micros)));
    }
}

#[test]
fn the_pool_keeps_half_the_cores_unless_four_threads_cost_the_frames_beside_a_read() {
    let mut arms = calm();
    let stays = Ok("no contention: half the cores stays".to_owned());
    assert_eq!(pool_size(&arms), stays);
    // At the bound, not over it.
    slow(&mut arms, 3, 1500);
    slow(&mut arms, 6, 1500);
    assert_eq!(pool_size(&arms), stays);

    // Over it warm alone: two threads, which cost nothing.
    slow(&mut arms, 6, 1501);
    assert_eq!(pool_size(&arms).unwrap(), "contention: the client takes 2");
    // Two cost it too, cold alone.
    slow(&mut arms, 2, 1501);
    assert_eq!(pool_size(&arms).unwrap(), "contention: the client takes 1");
    // And one thread draws a region late.
    change(&mut arms, 1, 1, |pass| pass.drawn = SOON + Duration::from_nanos(1));
    assert!(pool_size(&arms).unwrap().ends_with("a planner's"));
}

#[test]
fn the_pool_s_rule_reads_the_90th_percentile_of_frames_enough_that_repeat() {
    // One frame of ten is past the percentile, and two are not.
    let mut arms = calm();
    let late = Duration::from_millis(9);
    for at in 0..2 {
        change(&mut arms, 3, at, |pass| pass.read_frames[0] = late);
    }
    assert!(pool_size(&arms).unwrap().starts_with("no contention"));
    for at in 0..2 {
        change(&mut arms, 3, at, |pass| pass.read_frames[1] = late);
    }
    assert!(pool_size(&arms).unwrap().starts_with("contention"));

    let mut arms = calm();
    change(&mut arms, 5, 1, |pass| pass.read_frames.fill(Duration::from_micros(1250)));
    assert!(pool_size(&arms).is_ok(), "at the bound");
    change(&mut arms, 5, 1, |pass| pass.read_frames.fill(Duration::from_micros(1251)));
    assert_eq!(pool_size(&arms).unwrap_err(), "arm 5's two passes are more than 0.25 ms apart");

    let mut arms = calm();
    change(&mut arms, 4, 1, |pass| pass.read_frames.truncate(ENOUGH - 1));
    change(&mut arms, 6, 0, |pass| pass.read_frames.clear());
    let few = "too few frames ran beside a read: arm 4 10 and 9, arm 6 0 and 10";
    assert_eq!(pool_size(&arms).unwrap_err(), few);
}

#[test]
fn the_class_stays_unless_a_pool_without_one_draws_in_half_the_time() {
    let mut arms = calm();
    let set = |arms: &mut Arms, number, millis: [u64; 2]| {
        for (at, millis) in millis.into_iter().enumerate() {
            change(arms, number, at, |pass| pass.drawn = Duration::from_millis(millis));
        }
    };
    set(&mut arms, 8, [1000, 200]);
    assert!(class(&arms).unwrap().starts_with("within a second"));
    set(&mut arms, 8, [1001, 1000]);
    assert_eq!(class(&arms).unwrap_err(), "arm 8's two passes fall on either side of 1s");
    set(&mut arms, 8, [1001, 1200]);
    set(&mut arms, 9, [600, 300]);
    assert!(class(&arms).unwrap().ends_with("a planner's"));
    set(&mut arms, 9, [601, 700]);
    assert!(class(&arms).unwrap().ends_with("not the cause"));
    set(&mut arms, 9, [601, 600]);
    assert_eq!(class(&arms).unwrap_err(), "arm 9's two passes fall on either side of 600ms");
}

#[test]
fn the_queue_stays_unless_another_caller_waits_a_second() {
    let mut arms = calm();
    let late = SOON + Duration::from_nanos(1);
    change(&mut arms, 1, 0, |pass| pass.waited = SOON);
    assert!(queue(&arms).unwrap().ends_with("stays"));
    change(&mut arms, 1, 0, |pass| pass.waited = late);
    assert_eq!(queue(&arms).unwrap_err(), "arm 1's two passes fall on either side of 1s");
    change(&mut arms, 1, 1, |pass| pass.waited = late);
    assert!(queue(&arms).unwrap().ends_with("a planner's"));
}

#[test]
fn no_rule_reads_an_arm_not_shown_cold_and_a_wait_s_rules_read_no_frame() {
    type Rule = fn(&Arms) -> Answer;
    let rules: [(Rule, u32); 3] = [(pool_size, 3), (class, 8), (queue, 2)];
    for (rule, number) in rules {
        let mut arms = calm();
        arms.get_mut(&number).unwrap().not_cold = true;
        assert_eq!(rule(&arms).unwrap_err(), format!("arm {number} was not shown cold"));
        arms.remove(&number);
        assert_eq!(rule(&arms).unwrap_err(), format!("arm {number} was not run"));
    }
    // Frames that do not repeat, and none at all, void neither rule that reads a wait.
    let mut arms = calm();
    for number in 1..=9 {
        change(&mut arms, number, 0, |pass| pass.read_frames.fill(SOON));
        change(&mut arms, number, 1, |pass| pass.read_frames.clear());
    }
    assert!(pool_size(&arms).is_err());
    assert!(class(&arms).is_ok() && queue(&arms).is_ok());
}
