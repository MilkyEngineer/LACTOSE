//! What a pass of an arm gave, computed from the instants it kept once it has ended, and the
//! figures of it (`io_pool.rs`, "The figures").

use std::time::Duration;

use crate::timing::{figure, median, median_and_worst, micros, spread_of_enough};

use super::requests::Request;
use super::rules::{Judged, Reading, p90};
use super::walk::{Answered, Frame, Stage};

/// The reads that tell a cold pack from a warm one, and how many times a cold one's median the
/// warm one's is at the least.
const LARGE: u64 = 64 * 1024;
const COLD: u32 = 3;

/// One pass of an arm.
pub struct Pass {
    pub frames: Vec<Frame>,
    /// The join, then each border.
    pub stages: Vec<Stage>,
    /// The reads made from the join on, in the order they were submitted.
    pub requests: Vec<Request>,
    /// The files of the other caller, by the pool's numbers.
    pub others: [u64; 2],
    /// The other caller's requests at the join, and once the walk had ended.
    pub joined: Answered,
    pub rested: Answered,
    /// The bytes the competing read read, where one ran.
    pub competed: Option<u64>,
}

impl Pass {
    /// The steps that `of` keeps, the join's and then the borders'.
    fn steps(&self, of: impl Fn(&Frame) -> bool) -> [Vec<Duration>; 2] {
        let border = self.stages[1].asked;
        let (join, borders): (Vec<_>, Vec<_>) =
            self.frames.iter().filter(|frame| of(frame)).partition(|frame| frame.start < border);
        [join, borders].map(|steps| steps.into_iter().map(Frame::time).collect())
    }

    /// The steps begun while a region was still to be drawn.
    fn load_frames(&self) -> [Vec<Duration>; 2] {
        self.steps(|frame| frame.load)
    }

    /// The steps some part of which ran while a pool's thread was reading.
    fn read_frames(&self) -> [Vec<Duration>; 2] {
        self.steps(|frame| {
            self.requests
                .iter()
                .map(Request::worked)
                .any(|(entered, left)| entered < frame.end && frame.start < left)
        })
    }

    /// The pack's reads.
    fn reads(&self) -> impl Iterator<Item = &Request> {
        self.requests.iter().filter(|read| !self.others.contains(&read.file))
    }

    /// The pack's reads submitted in stage `at`.
    pub fn reads_of(&self, at: usize) -> impl Iterator<Item = &Request> {
        let (from, next) = (self.stages[at].asked, self.stages.get(at + 1));
        self.reads()
            .filter(move |read| read.made >= from && next.is_none_or(|next| read.made < next.asked))
    }

    fn drawn(&self) -> impl Iterator<Item = Duration> {
        self.stages.iter().map(|stage| stage.drawn - stage.asked)
    }

    /// What the rules read of the pass.
    fn reading(&self) -> Reading {
        let [_, read_frames] = self.read_frames();
        let drawn = self.drawn().max().expect("a join");
        Reading { read_frames, drawn, waited: self.joined.worst() }
    }

    /// Prints the pass's figures under `prefix`.
    pub fn report(&self, prefix: &str) {
        let at = |name: &str| format!("{prefix}.{name}");
        steps(prefix, std::slice::from_ref(self));

        figure(&at("drawn.join_us"), micros(self.drawn().next().expect("a join")));
        figure(&at("entered.join_us"), micros(self.stages[0].entered - self.stages[0].asked));
        median_and_worst(&at("drawn.border"), self.drawn().skip(1).collect());
        figure(&at("past_the_dwell"), self.stages.iter().map(|stage| stage.over).sum::<u32>());

        spread_of_enough(&at("read_wait"), self.reads().map(Request::queued).collect());
        spread_of_enough(&at("read"), self.reads().map(Request::took).collect());
        figure(&at("read.mb_per_s"), format!("{:.0}", rate(self.reads())));

        figure(&at("caller.join.read_us"), micros(self.joined.read));
        figure(&at("caller.join.replace_us"), micros(self.joined.replace));
        figure(&at("caller.quiet.read_us"), micros(self.rested.read));
        figure(&at("caller.quiet.replace_us"), micros(self.rested.replace));
        if let Some(bytes) = self.competed {
            figure(&at("competitor_mb"), bytes / 1_000_000);
        }

        let mut load = (0..self.stages.len())
            .map(|stage| (self.reads_of(stage).count(), bytes(self.reads_of(stage))));
        let (reads, bytes) = load.next().expect("a join");
        figure(&at("load.join.reads"), reads);
        figure(&at("load.join.bytes"), bytes);
        let (reads, bytes): (Vec<_>, Vec<_>) = load.unzip();
        figure(&at("load.border.reads"), format!("{reads:?}"));
        figure(&at("load.border.bytes"), format!("{bytes:?}"));
    }
}

/// The figures of the steps of `passes` together, by what each step ran beside.
fn steps(prefix: &str, passes: &[Pass]) {
    let all = |of: fn(&Pass) -> [Vec<Duration>; 2]| {
        let [mut join, mut borders] = [Vec::new(), Vec::new()];
        for [of_join, of_borders] in passes.iter().map(of) {
            join.extend(of_join);
            borders.extend(of_borders);
        }
        [join, borders]
    };
    let [quiet_join, quiet_borders] = all(|pass| pass.steps(|frame| !frame.load));
    let [read_join, read_borders] = all(Pass::read_frames);
    let [load_join, load_borders] = all(Pass::load_frames);
    if !read_borders.is_empty() {
        figure(&format!("{prefix}.read_frame.border.p90_us"), micros(p90(read_borders.clone())));
    }
    for (name, steps) in [
        ("read_frame.border", read_borders),
        ("read_frame.join", read_join),
        ("load_frame.border", load_borders),
        ("load_frame.join", load_join),
        ("quiet_frame", [quiet_join, quiet_borders].concat()),
    ] {
        figure(&format!("{prefix}.{name}.count"), steps.len());
        spread_of_enough(&format!("{prefix}.{name}"), steps);
    }
}

fn bytes<'a>(reads: impl Iterator<Item = &'a Request>) -> u64 {
    reads.map(|read| read.len).sum()
}

/// What one thread of the pool reads while it reads, in megabytes a second.
fn rate<'a>(reads: impl Iterator<Item = &'a Request>) -> f64 {
    let (mut bytes, mut took) = (0, Duration::ZERO);
    for read in reads {
        bytes += read.len;
        took += read.took();
    }
    bytes as f64 / 1e6 / took.as_secs_f64()
}

/// The median time of the passes' large reads.
fn large(passes: &[Pass]) -> Duration {
    let reads = passes.iter().flat_map(Pass::reads).filter(|read| read.len >= LARGE);
    median(reads.map(Request::took).collect())
}

/// Prints the figures of an arm's passes together under `prefix`, and gives what the rules read
/// of them. `warm` is the passes its reads are held to where its pack is to be cold.
pub fn judged(prefix: &str, passes: &[Pass], warm: Option<&[Pass]>) -> Judged {
    steps(prefix, passes);
    let read = large(passes);
    figure(&format!("{prefix}.large_read.p50_us"), micros(read));
    let not_cold = warm.is_some_and(|warm| read < large(warm) * COLD);
    if warm.is_some() {
        let shown = if not_cold { "not shown cold" } else { "shown cold" };
        figure(&format!("{prefix}.pack"), shown);
    }
    let passes: Vec<_> = passes.iter().map(Pass::reading).collect();
    let worst = |of: fn(&Reading) -> Duration| micros(passes.iter().map(of).max().expect("a pass"));
    figure(&format!("{prefix}.drawn.max_us"), worst(|pass| pass.drawn));
    figure(&format!("{prefix}.caller.join.max_us"), worst(|pass| pass.waited));
    Judged { not_cold, passes }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const PACK: u64 = 7;
    const OTHER: u64 = 9;

    /// A walk of a join and one border: two load frames and a quiet one of each, each a
    /// millisecond long but the first, which takes nine. The join reads twice, the border once;
    /// each read waits `wait` and then takes `took`.
    fn pass(wait: u64, took: u64) -> Pass {
        let begun = Instant::now();
        let at = |millis| begun + Duration::from_millis(millis);
        let frame = |start, millis, load| Frame { start: at(start), end: at(start + millis), load };
        let read = |file, len, made| {
            Request::read(file, len, at(made), (at(made + wait), at(made + wait + took)))
        };
        let answered = |read, replace| Answered {
            read: Duration::from_millis(read),
            replace: Duration::from_millis(replace),
        };
        Pass {
            frames: vec![
                frame(0, 9, true),
                frame(16, 1, true),
                frame(33, 1, false),
                frame(100, 1, true),
                frame(116, 1, true),
                frame(133, 1, false),
            ],
            stages: vec![
                Stage { asked: at(0), drawn: at(17), entered: at(9), over: 0 },
                Stage { asked: at(99), drawn: at(117), entered: at(101), over: 0 },
            ],
            requests: vec![
                read(PACK, LARGE, 5),
                read(PACK, 100, 6),
                read(OTHER, 4096, 6),
                read(PACK, LARGE + 100, 100),
            ],
            others: [OTHER, OTHER + 1],
            joined: answered(40, 60),
            rested: answered(1, 2),
            competed: None,
        }
    }

    #[test]
    fn a_step_begun_before_the_regions_are_drawn_is_a_load_frame() {
        let pass = pass(1, 2);
        let [one, nine] = [1, 9].map(Duration::from_millis);
        assert_eq!(pass.load_frames(), [vec![nine, one], vec![one, one]]);
        assert_eq!(pass.steps(|frame| !frame.load), [[one], [one]]);
    }

    #[test]
    fn a_frame_is_beside_a_read_that_a_thread_works_on_and_not_one_that_waits() {
        // Submitted at 5, 6 and 100: worked on over 6 to 9 and 101 to 103, so the frame that
        // ends as the last is entered is beside none.
        let [one, nine] = [1, 9].map(Duration::from_millis);
        assert_eq!(pass(1, 2).read_frames(), [vec![nine], vec![]]);
        // Submitted in the first frame and worked on after it.
        assert_eq!(pass(50, 1).read_frames(), [[], []]);
        // The rules read the borders' alone.
        assert_eq!(pass(0, 2).read_frames(), [[nine], [one]]);
        assert_eq!(pass(0, 2).reading().read_frames, [one]);
    }

    #[test]
    fn a_read_s_time_leaves_out_its_wait_in_the_queue() {
        let pass = pass(30, 2);
        assert!(pass.reads().all(|read| read.queued() == Duration::from_millis(30)));
        assert!(pass.reads().all(|read| read.took() == Duration::from_millis(2)));
        let bytes = (2 * LARGE + 200) as f64;
        assert!((rate(pass.reads()) - bytes / 6e3).abs() < 1e-6, "a thread's own rate");
    }

    #[test]
    fn a_stage_s_reads_are_the_pack_s_submitted_in_it() {
        let pass = pass(200, 1);
        assert_eq!([0, 1].map(|stage| pass.reads_of(stage).count()), [2, 1]);
        assert_eq!([0, 1].map(|stage| bytes(pass.reads_of(stage))), [LARGE + 100, LARGE + 100]);
    }

    #[test]
    fn the_rules_read_the_worst_stage_the_worst_wait_and_a_pack_shown_cold() {
        let of = |took| [pass(1, took), pass(1, took)];
        let read = |prefix, took| judged(prefix, &of(took), Some(&of(2)));
        let cold = read("cold", 6);
        assert!(!cold.not_cold, "three times the warm read's median");
        assert!(read("lukewarm", 5).not_cold);
        assert!(!judged("warm", &of(2), None).not_cold, "a warm arm is held to nothing");
        let [one, _] = &cold.passes[..] else { panic!("a reading for each pass") };
        assert_eq!(one.drawn, Duration::from_millis(18), "the border's, longer than the join's");
        assert_eq!(one.waited, Duration::from_millis(60), "the replace, longer than the read");
    }
}
