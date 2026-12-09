//! One game's measurements for the telemetry's `game_finished` event: frame-time and AI
//! decision-time percentiles, the late frames, the peak resident memory and the run's first
//! frame time. The app's feed collects them as the game plays ([`Measures`]) and builds a
//! [`GameMeasures`] when a view says the game is over.

use app_client::Input;
use serde::Serialize;
use vellum_host::Ticked;
use vellum_session::SessionId;

use crate::frame_log::FrameLog;

/// The width of one bucket of frame times, in nanoseconds: a tenth of a millisecond.
const BUCKET: u64 = 100_000;
/// How many buckets the frame times are counted in. The last holds every frame of 100 ms or
/// more. The frame log counts the waits for a drawable in buckets of the same shape.
const BUCKETS: usize = 1001;
/// A game of fewer frames than this has no frame-time percentiles: too few to mean anything.
const FEWEST_FRAMES: u64 = 10;

/// The median, 95th and 99th percentiles of a set of times, and the slowest, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Percentiles {
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

/// What one game measured. A number the game could not measure is `None`, never zero.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GameMeasures {
    /// The time each frame took, from its tick being handled to its frame finished, including
    /// any wait for a drawable. A percentile is the lower edge of its tenth-of-a-millisecond
    /// bucket. `None` for a game of fewer than ten frames.
    pub frame_ms: Option<Percentiles>,
    /// The frames that came late against the rate the host asked for (`FrameLog::is_late`).
    pub late_frames: u64,
    /// The AI's thinking time per decision, with the animation throttle's time taken out, and
    /// its wall time from the decision opening to its answer (`vellum_session::ai::AgentMove`).
    /// `None` for a game in which the AI made no decision.
    pub ai_think_ms: Option<Percentiles>,
    pub ai_wall_ms: Option<Percentiles>,
    /// The most resident memory the process had used when the game ended, where the system
    /// says.
    pub peak_memory_bytes: Option<u64>,
    /// The time from the process start to its first presented frame, which every game of the
    /// run reports.
    pub first_frame_ms: Option<f64>,
}

/// Frame times counted in tenth-of-a-millisecond buckets. The buckets are made at the first
/// frame recorded, so that recording a frame after that allocates nothing.
#[derive(Default)]
pub struct FrameTimes {
    counts: Option<Box<[u32; BUCKETS]>>,
    frames: u64,
    slowest_ns: u64,
}

impl FrameTimes {
    /// Counts a frame that took `ns` nanoseconds.
    pub fn record(&mut self, ns: u64) {
        let counts = self.counts.get_or_insert_with(|| Box::new([0; BUCKETS]));
        let bucket = usize::try_from(ns / BUCKET).unwrap_or(usize::MAX);
        let count = &mut counts[bucket.min(BUCKETS - 1)];
        *count = count.saturating_add(1);
        self.frames += 1;
        self.slowest_ns = self.slowest_ns.max(ns);
    }

    /// Forgets every frame counted, keeping the buckets.
    pub fn reset(&mut self) {
        if let Some(counts) = &mut self.counts {
            counts.fill(0);
        }
        self.frames = 0;
        self.slowest_ns = 0;
    }

    /// The percentiles of the frames counted, or `None` for fewer than ten.
    #[must_use]
    pub fn percentiles(&self) -> Option<Percentiles> {
        let counts = self
            .counts
            .as_ref()
            .filter(|_| self.frames >= FEWEST_FRAMES)?;
        let at = |q: f64| {
            let rank = ((self.frames as f64 * q).ceil() as u64).max(1);
            let mut seen = 0;
            let bucket = counts
                .iter()
                .position(|&count| {
                    seen += u64::from(count);
                    seen >= rank
                })
                .unwrap_or(BUCKETS - 1);
            // Tenths of a millisecond, divided rather than multiplied so that 40 is 4.0 exactly.
            bucket as f64 / 10.0
        };
        Some(Percentiles {
            p50: at(0.5),
            p95: at(0.95),
            p99: at(0.99),
            max: self.slowest_ns as f64 / 1e6,
        })
    }
}

/// The nearest-rank percentiles of `times`, in milliseconds, or `None` when there are none.
/// Sorts `times`.
#[must_use]
pub fn percentiles_of(times: &mut [u64]) -> Option<Percentiles> {
    times.sort_unstable();
    let max = *times.last()?;
    let at = |q: f64| {
        let rank = ((times.len() as f64 * q).ceil() as usize).max(1);
        times[rank - 1] as f64
    };
    Some(Percentiles {
        p50: at(0.5),
        p95: at(0.95),
        p99: at(0.99),
        max: max as f64,
    })
}

/// What the game in progress has measured so far, and the measures of the last game that
/// ended.
#[derive(Default)]
pub struct Measures {
    /// The game the counts are for: the session of the latest view or AI decision.
    session: Option<SessionId>,
    frames: FrameTimes,
    late_frames: u64,
    /// Every AI decision's thinking and wall time, in milliseconds, kept whole however long
    /// the game, where the session keeps only its latest decisions.
    think_ms: Vec<u64>,
    wall_ms: Vec<u64>,
    first_frame_ms: Option<f64>,
    finished: Option<GameMeasures>,
}

impl Measures {
    /// Counts a frame the host drew: its time, from `Client::frame` through any wait for a
    /// drawable to its encoding and presenting, and whether it came late.
    pub fn frame(&mut self, ticked: &Ticked) {
        let drawn = ticked.shown.map_or(0, |shown| shown.waited + shown.work());
        self.frames.record(ticked.client + drawn);
        self.late_frames += u64::from(FrameLog::is_late(ticked));
    }

    /// Notes a view's session, starting the counts again for a new game, and keeps an AI
    /// decision's times.
    pub fn input(&mut self, input: &Input) {
        match input {
            Input::Update(update) => self.game(update.session),
            Input::AiMove {
                session,
                think_ms,
                wall_ms,
            } => {
                self.game(*session);
                self.think_ms.push(*think_ms);
                self.wall_ms.push(*wall_ms);
            }
            _ => {}
        }
    }

    /// Starts the counts again when `session` is a game other than the one counted.
    fn game(&mut self, session: SessionId) {
        if self.session.replace(session) == Some(session) {
            return;
        }
        self.frames.reset();
        self.late_frames = 0;
        self.think_ms.clear();
        self.wall_ms.clear();
    }

    /// Notes the time from the process start to the first presented frame.
    pub fn first_frame(&mut self, ms: u64) {
        self.first_frame_ms = Some(ms as f64);
    }

    /// Builds the game's measures as it ends, with the peak memory `peak_memory_bytes` read,
    /// and keeps them for the `game_finished` event ([`Measures::finished`]).
    pub fn game_over(&mut self, peak_memory_bytes: Option<u64>) -> &GameMeasures {
        self.finished.insert(GameMeasures {
            frame_ms: self.frames.percentiles(),
            late_frames: self.late_frames,
            ai_think_ms: percentiles_of(&mut self.think_ms),
            ai_wall_ms: percentiles_of(&mut self.wall_ms),
            peak_memory_bytes,
            first_frame_ms: self.first_frame_ms,
        })
    }

    /// The measures of the last game that ended, if one has.
    #[must_use]
    pub fn finished(&self) -> Option<&GameMeasures> {
        self.finished.as_ref()
    }
}

#[cfg(test)]
#[expect(
    clippy::float_cmp,
    reason = "each percentile is a whole number of milliseconds or of tenths, made exactly"
)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use vellum_host::rate::Shown;

    /// The system allocator, counting the allocations this thread makes while `COUNTING` is
    /// set, as `vellum_inspect`'s `recorded_allocation` test does. Other tests of this crate
    /// never set it, so it counts nothing of theirs.
    struct Counting;

    thread_local! {
        static COUNTING: Cell<bool> = const { Cell::new(false) };
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    fn count() {
        if COUNTING.with(Cell::get) {
            ALLOCATIONS.with(|n| n.set(n.get() + 1));
        }
    }

    #[expect(unsafe_code, reason = "a global allocator is an unsafe trait")]
    // SAFETY: every call is passed straight to the system allocator.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            // SAFETY: the caller upholds `alloc`'s contract, which is the system allocator's.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            // SAFETY: `pointer` came from `alloc` above, so from the system allocator.
            unsafe { System.dealloc(pointer, layout) }
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count();
            // SAFETY: as for `dealloc`, and the caller upholds `realloc`'s contract.
            unsafe { System.realloc(pointer, layout, size) }
        }
    }

    #[global_allocator]
    static GLOBAL: Counting = Counting;

    const MS: u64 = 1_000_000;

    /// A frame shown at 60 Hz whose client, wait and encoding took `ms` milliseconds in all,
    /// `since_last` after the frame before it.
    fn ticked(ms: u64, since_last: u64) -> Ticked {
        Ticked {
            tick: 0,
            clock: 0,
            since_last: Some(since_last),
            client: ms * MS / 2,
            shown: Some(Shown {
                waited: ms * MS / 4,
                encoded: ms * MS / 4,
                presented: 0,
            }),
            assets_idle: false,
            hz: 60.0,
            step: None,
        }
    }

    fn ai_move(session: u32, think_ms: u64, wall_ms: u64) -> Input {
        Input::AiMove {
            session: SessionId(session),
            think_ms,
            wall_ms,
        }
    }

    #[test]
    fn frame_percentiles_come_from_the_buckets() {
        let mut frames = FrameTimes::default();
        for _ in 0..100 {
            frames.record(4 * MS);
        }
        let all_four = frames.percentiles().unwrap();
        assert_eq!((all_four.p50, all_four.p99, all_four.max), (4.0, 4.0, 4.0));

        frames.reset();
        for _ in 0..99 {
            frames.record(4 * MS);
        }
        frames.record(50 * MS);
        let one_slow = frames.percentiles().unwrap();
        assert_eq!(one_slow.p50, 4.0);
        assert!(one_slow.p99 <= 50.0, "{one_slow:?}");
        assert_eq!(one_slow.max, 50.0);

        frames.reset();
        for _ in 0..9 {
            frames.record(4 * MS);
        }
        assert_eq!(frames.percentiles(), None, "nine frames are too few");
        frames.record(250 * MS);
        assert_eq!(
            frames.percentiles().unwrap().p99,
            100.0,
            "the overflow bucket"
        );
    }

    #[test]
    fn ai_percentiles_are_nearest_rank_of_the_sorted_times() {
        let mut times: Vec<u64> = (1..=100).rev().collect();
        let p = percentiles_of(&mut times).unwrap();
        assert_eq!((p.p50, p.p95, p.p99, p.max), (50.0, 95.0, 99.0, 100.0));
        assert_eq!(percentiles_of(&mut [7]).unwrap().p99, 7.0);
        assert_eq!(percentiles_of(&mut []), None);
    }

    #[test]
    fn a_scripted_game_measures_every_group() {
        let mut measures = Measures::default();
        measures.first_frame(850);
        measures.input(&ai_move(1, 900, 1500));
        // A frame 40 ms after the one before is late at 60 Hz.
        for gap in [16, 16, 40, 16, 16, 16, 16, 16, 16, 16, 16] {
            measures.frame(&ticked(4, gap * MS));
        }
        measures.input(&ai_move(1, 100, 120));
        let game = measures.game_over(Some(1 << 30)).clone();
        let frame = game.frame_ms.unwrap();
        assert_eq!((frame.p50, frame.max), (4.0, 4.0));
        assert_eq!(game.late_frames, 1);
        let think = game.ai_think_ms.unwrap();
        assert_eq!((think.p50, think.max), (100.0, 900.0));
        assert_eq!(game.ai_wall_ms.unwrap().max, 1500.0);
        assert_eq!(game.peak_memory_bytes, Some(1 << 30));
        assert_eq!(game.first_frame_ms, Some(850.0));
        assert_eq!(measures.finished(), Some(&game));
    }

    #[test]
    fn a_game_without_decisions_or_frames_leaves_those_groups_absent() {
        let mut measures = Measures::default();
        measures.input(&ai_move(1, 900, 1500));
        for _ in 0..20 {
            measures.frame(&ticked(4, 16 * MS));
        }
        // The next game's first decision starts the counts again.
        measures.input(&ai_move(2, 30, 40));
        measures.frame(&ticked(4, 16 * MS));
        let next = measures.game_over(None).clone();
        assert_eq!(next.frame_ms, None, "one frame is too few");
        assert_eq!(next.ai_think_ms.unwrap().max, 30.0);

        let mut quiet = Measures::default();
        for _ in 0..20 {
            quiet.frame(&ticked(4, 16 * MS));
        }
        let game = quiet.game_over(None);
        assert!(game.frame_ms.is_some());
        assert_eq!((game.ai_think_ms, game.ai_wall_ms), (None, None));
        assert_eq!((game.peak_memory_bytes, game.first_frame_ms), (None, None));
    }

    #[test]
    fn recording_a_frame_allocates_nothing_after_the_first() {
        let mut measures = Measures::default();
        measures.frame(&ticked(4, 16 * MS));
        COUNTING.with(|c| c.set(true));
        for ms in 0..2000 {
            measures.frame(&ticked(ms % 300, 16 * MS));
        }
        COUNTING.with(|c| c.set(false));
        assert_eq!(ALLOCATIONS.with(Cell::get), 0);
    }
}
