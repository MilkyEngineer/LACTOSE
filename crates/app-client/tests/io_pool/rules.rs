//! The rules of `io_pool.rs`'s own text, applied to one run's arms. What a run answers here is
//! half of an answer: two runs an hour apart must agree.

use std::collections::BTreeMap;
use std::time::Duration;

/// The slice background work yields at (architecture section 5.1): more than this between two
/// pools' load frames is contention.
const CONTENDED: Duration = Duration::from_micros(500);

/// The most an arm's two passes may differ by, at the load frames' 99th percentile.
const REPEATS: Duration = Duration::from_micros(250);

/// The longest a region may take to be drawn, and another caller's request to be answered.
const SOON: Duration = Duration::from_secs(1);

/// What the rules read of one arm.
#[derive(Clone, Debug)]
pub struct Judged {
    /// Whether its pack was to be cold and was not shown to be: no rule may read it.
    pub not_cold: bool,
    /// The load frames' 99th percentile: each pass's, where it had the samples, and both's.
    pub passes: Vec<Option<Duration>>,
    pub p99: Duration,
    /// The worst time to drawn, the join among them.
    pub drawn: Duration,
    /// The other caller's worst wait beside the join.
    pub waited: Duration,
}

/// The arms of a run, by number.
pub type Arms = BTreeMap<u32, Judged>;

/// The arms `numbers` name, or why nothing may be read from them.
fn readable<const N: usize>(arms: &Arms, numbers: [u32; N]) -> Result<[&Judged; N], String> {
    for number in numbers {
        let why = match arms.get(&number) {
            None => "was not run",
            Some(arm) if arm.not_cold => "was not shown cold",
            Some(arm) => match arm.passes[..] {
                [Some(one), Some(other)] if one.abs_diff(other) <= REPEATS => continue,
                [Some(_), Some(_)] => "has two passes more than 0.25 ms apart at P99",
                _ => "has not two passes of enough samples",
            },
        };
        return Err(format!("no result: arm {number} {why}"));
    }
    Ok(numbers.map(|number| &arms[&number]))
}

/// Rule 1, verification's row "Client IO pool size": what the client's pool should be.
pub fn pool_size(arms: &Arms) -> String {
    let (cold, warm) = match (readable(arms, [1, 2, 3]), readable(arms, [4, 5, 6])) {
        (Ok(cold), Ok(warm)) => (cold, warm),
        (Err(why), _) | (_, Err(why)) => return why,
    };
    let over = |[one, two, four]: [&Judged; 3]| {
        let over = |arm: &Judged| arm.p99 > one.p99 + CONTENDED;
        (over(two), over(four))
    };
    let (cold_over, warm_over) = (over(cold), over(warm));
    if !cold_over.1 && !warm_over.1 {
        return "no contention: half the cores stays".to_owned();
    }
    let (threads, taken) = if cold_over.0 || warm_over.0 { (1, cold[0]) } else { (2, cold[1]) };
    if taken.drawn <= SOON {
        format!("contention: the client takes {threads}")
    } else {
        format!("contention, and {threads} draws a region after more than a second: a planner's")
    }
}

/// Rule 2, verification's row "Utility QoS and IO on Apple": whether the pool's class stays.
pub fn class(arms: &Arms) -> String {
    match readable(arms, [8]) {
        Err(why) => return why,
        Ok([utility]) if utility.drawn <= SOON => {
            return "within a second beside the competing read: utility stays".to_owned();
        }
        Ok(_) => {}
    }
    match readable(arms, [8, 9]) {
        Err(why) => why,
        Ok([utility, none]) if none.drawn <= utility.drawn / 2 => {
            "over a second, and at most half of it with no class: a planner's".to_owned()
        }
        Ok(_) => "over a second with a class and without: utility stays, and the throttle is \
                  not the cause"
            .to_owned(),
    }
}

/// Rule 3, D173's clause: whether the one FIFO queue starves another caller.
pub fn queue(arms: &Arms) -> String {
    match readable(arms, [1, 2, 3]) {
        Err(why) => why,
        Ok(cold) if cold.iter().all(|arm| arm.waited <= SOON) => {
            "within a second: one FIFO queue stays".to_owned()
        }
        Ok(_) => "over a second: a planner's".to_owned(),
    }
}

/// Nine arms that agree and answer soon, their load frames' 99th percentile at 2 ms.
#[cfg(test)]
fn calm() -> Arms {
    let p99 = Duration::from_millis(2);
    let arm = Judged {
        not_cold: false,
        passes: vec![Some(p99), Some(p99)],
        p99,
        drawn: Duration::from_millis(200),
        waited: Duration::from_millis(50),
    };
    (1..=9).map(|number| (number, arm.clone())).collect()
}

#[cfg(test)]
fn slower(arms: &mut Arms, number: u32, by: u64) {
    let arm = arms.get_mut(&number).unwrap();
    arm.p99 += Duration::from_micros(by);
    arm.passes = vec![Some(arm.p99); 2];
}

#[test]
fn the_pool_keeps_half_the_cores_unless_four_threads_cost_the_load_frames() {
    let mut arms = calm();
    assert!(pool_size(&arms).contains("half the cores stays"));
    // At the bound, not over it.
    slower(&mut arms, 3, 500);
    slower(&mut arms, 6, 500);
    assert!(pool_size(&arms).contains("half the cores stays"));

    // Over it warm alone: two threads, which cost nothing.
    slower(&mut arms, 6, 1);
    assert_eq!(pool_size(&arms), "contention: the client takes 2");
    // Two cost it too, cold alone.
    slower(&mut arms, 2, 501);
    assert_eq!(pool_size(&arms), "contention: the client takes 1");
    // And one thread draws a region late.
    arms.get_mut(&1).unwrap().drawn = SOON + Duration::from_nanos(1);
    assert!(pool_size(&arms).contains("a planner's"));
}

#[test]
fn the_class_stays_unless_a_pool_without_one_draws_in_half_the_time() {
    let mut arms = calm();
    let set = |arms: &mut Arms, number, millis| {
        arms.get_mut(&number).unwrap().drawn = Duration::from_millis(millis);
    };
    set(&mut arms, 8, 1000);
    assert!(class(&arms).contains("within a second"));
    set(&mut arms, 8, 1001);
    set(&mut arms, 9, 500);
    assert!(class(&arms).contains("a planner's"));
    set(&mut arms, 9, 501);
    assert!(class(&arms).contains("not the cause"));
}

#[test]
fn the_queue_stays_unless_another_caller_waits_a_second() {
    let mut arms = calm();
    arms.get_mut(&1).unwrap().waited = SOON;
    assert!(queue(&arms).contains("stays"));
    arms.get_mut(&1).unwrap().waited += Duration::from_nanos(1);
    assert!(queue(&arms).contains("a planner's"));
}

#[test]
fn no_rule_reads_an_arm_that_does_not_repeat_or_was_not_cold() {
    type Rule = fn(&Arms) -> String;
    let rules: [(Rule, u32); 4] = [(pool_size, 3), (pool_size, 5), (class, 8), (queue, 2)];
    for (rule, number) in rules {
        let apart = Duration::from_micros(2_251);
        for passes in [vec![Some(apart), Some(Duration::from_millis(2))], vec![Some(apart), None]] {
            let mut arms = calm();
            arms.get_mut(&number).unwrap().passes = passes;
            assert!(rule(&arms).starts_with(&format!("no result: arm {number} ")));
        }
        let mut arms = calm();
        arms.get_mut(&number).unwrap().not_cold = true;
        assert!(rule(&arms).ends_with("was not shown cold"));
        arms.remove(&number);
        assert!(rule(&arms).ends_with("was not run"));
    }
}
