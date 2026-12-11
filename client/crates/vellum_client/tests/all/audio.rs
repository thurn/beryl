//! Sound: every file the manifest lists decodes, the looping tracks are cut at loops.json's
//! exact lengths, effects respect priority and the voice cap, and the audio thread recovers
//! when its output changes or disappears.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZero;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_screens::screens::Music;
use kit_frame::frame::{Sound, SoundId};
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};
use vellum_client::audio::device::{Mixer, Sink};
use vellum_client::audio::files::{self, Clip, Manifest};
use vellum_client::audio::voices::{Ask, Playing, Priority, choose};
use vellum_client::audio::{Audio, Output};

#[test]
fn thirty_effects_keep_the_sixteen_highest_priority_and_newest() {
    let priorities = [Priority::Ambient, Priority::Theirs, Priority::Own];
    let asked: Vec<_> = (0..30)
        .map(|id| Ask {
            cue: SoundId(id),
            priority: priorities[usize::from(id) % priorities.len()],
        })
        .collect();

    let choice = choose(&asked, &[]);
    let started: Vec<_> = choice.start.iter().map(|ask| ask.cue.0).collect();
    assert_eq!(
        started,
        [2, 5, 8, 11, 13, 14, 16, 17, 19, 20, 22, 23, 25, 26, 28, 29]
    );
    assert!(choice.stop.is_empty());
}

#[test]
fn a_full_mixer_replaces_the_oldest_voice_at_the_lowest_priority() {
    let now = Instant::now();
    let mut playing: Vec<_> = (0..16)
        .map(|id| Playing {
            id,
            priority: Priority::Theirs,
            started: now + Duration::from_millis(id),
        })
        .collect();
    playing[9].priority = Priority::Ambient;
    playing[12].priority = Priority::Ambient;
    playing.reverse();

    let own = Ask {
        cue: SoundId(20),
        priority: Priority::Own,
    };
    let choice = choose(&[own], &playing);
    assert_eq!(choice.start, [own]);
    assert_eq!(choice.stop, [9]);

    let choice = choose(&[own, own], &playing);
    assert_eq!(choice.stop, [9, 12]);

    for voice in &mut playing {
        voice.priority = Priority::Theirs;
    }
    let ambient = Ask {
        cue: SoundId(21),
        priority: Priority::Ambient,
    };
    let choice = choose(&[ambient], &playing);
    assert!(choice.start.is_empty());
    assert!(choice.stop.is_empty());
}

#[test]
fn the_manifest_can_give_a_cue_ambient_priority_for_both_seats() {
    let manifest = Manifest::read().unwrap();
    let cue = |name| manifest.sounds[usize::from(game_play::sound::id(name).0)];
    assert_eq!(cue("step").priority(false), Priority::Ambient);
    assert_eq!(cue("step").priority(true), Priority::Ambient);
    assert_eq!(cue("cast").priority(false), Priority::Own);
    assert_eq!(cue("cast").priority(true), Priority::Theirs);
}

#[test]
fn every_sound_effect_decodes() {
    let manifest = Manifest::read().unwrap();
    let effects = files::decode_effects(&manifest).unwrap();
    assert_eq!(effects.len(), game_play::sound::NAMES.len());
    for (clips, cue) in effects.iter().zip(&manifest.sounds) {
        assert_eq!(clips.len(), cue.variants);
        assert!(clips.iter().all(|clip| clip.frames > 0));
    }
}

/// Every variant of every music decodes, and each loop is cut at exactly its length in
/// loops.json, which the file is at least as long as.
#[test]
fn every_track_decodes_and_loops_at_its_exact_length() {
    let manifest = Manifest::read().unwrap();
    let mut variants = Vec::new();
    for music in files::MUSIC {
        for n in 0..manifest.track(music).variants {
            variants.push((music, n));
        }
    }
    let decoded: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = variants
            .chunks(variants.len().div_ceil(4))
            .map(|chunk| {
                scope.spawn(|| {
                    chunk
                        .iter()
                        .map(|(music, n)| {
                            (*music, *n, files::decode(&files::music_path(*music, *n)))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    for (music, n, clip) in decoded {
        let clip = clip.unwrap();
        let Some(seconds) = manifest.track(music).loops.get(n) else {
            assert!(matches!(music, Music::Win | Music::Loss));
            continue;
        };
        let rate = f64::from(rodio::Source::sample_rate(&clip.buffer).get());
        let exact = (seconds * rate).round() as usize;
        assert!(
            clip.frames >= exact,
            "{music:?} {n}: {} < {exact}",
            clip.frames
        );
        assert_eq!(clip.cut(*seconds).frames, exact, "{music:?} {n}");
    }
}

#[test]
fn the_game_loops_are_listed_for_every_variant() {
    let manifest = Manifest::read().unwrap();
    let game = manifest.track(Music::Game);
    assert!(game.looped());
    assert_eq!(game.loops.len(), game.variants);
    assert!(!manifest.track(Music::Win).looped());
}

#[test]
fn with_no_output_the_thread_drops_what_it_is_sent() {
    let audio = Audio::start(Output::Silent);
    let sound = Sound {
        id: SoundId(0),
        theirs: false,
    };
    audio.levels(100, 50, 50, false);
    audio.play(sound);
    audio.play(Sound {
        theirs: true,
        ..sound
    });
    audio.music(Some(Music::Game));
    audio.music(None);
    assert_eq!(audio.stop(), 4);
}

#[derive(Debug, PartialEq)]
enum OutputEvent {
    Open,
    Played(u8),
}

struct ScriptedSink {
    devices: VecDeque<Option<(u8, bool)>>,
    events: Arc<Mutex<Vec<OutputEvent>>>,
}

impl Sink for ScriptedSink {
    fn open(&mut self) -> Result<Box<dyn Mixer>, String> {
        self.events.lock().unwrap().push(OutputEvent::Open);
        match self.devices.pop_front().flatten() {
            Some((id, lost_after_play)) => Ok(Box::new(FakeMixer {
                id,
                lost_after_play,
                playing: RefCell::default(),
                events: Arc::clone(&self.events),
            })),
            None => Err("no output device".to_owned()),
        }
    }
}

struct FakeMixer {
    id: u8,
    lost_after_play: bool,
    playing: RefCell<Vec<Box<dyn Source + Send>>>,
    events: Arc<Mutex<Vec<OutputEvent>>>,
}

const FORMAT: (ChannelCount, SampleRate) =
    (NonZero::new(1).unwrap(), NonZero::new(48_000).unwrap());

impl Mixer for FakeMixer {
    fn format(&self) -> (ChannelCount, SampleRate) {
        FORMAT
    }

    fn add(&self, mut source: Box<dyn Source + Send>) {
        assert!(source.next().is_some());
        self.events
            .lock()
            .unwrap()
            .push(OutputEvent::Played(self.id));
        // Keep the voice playing until the device is dropped.
        self.playing.borrow_mut().push(source);
    }

    fn lost(&self) -> bool {
        self.lost_after_play && !self.playing.borrow().is_empty()
    }
}

/// A fake mixer lets us exercise device recovery, which the frame and scene checks cannot
/// observe. A scripted device change and an already-decoded cue avoid timing dependencies.
fn play_through_outputs(
    devices: impl Into<VecDeque<Option<(u8, bool)>>>,
    cues: usize,
) -> (usize, Vec<OutputEvent>) {
    // This cue allows one copy, so reopening must free its slot while it is still playing.
    let id = game_play::sound::id("tick");
    let index = usize::from(id.0);
    let cue = Manifest::read().unwrap().sounds[index];
    assert_eq!(cue.voices, 1);
    let mut effects = vec![Vec::new(); index + 1];
    effects[index] = vec![
        Clip {
            buffer: SamplesBuffer::new(FORMAT.0, FORMAT.1, vec![0.5; 16]),
            frames: 16,
        };
        cue.variants
    ];

    let events = Arc::new(Mutex::new(Vec::new()));
    let opener = ScriptedSink {
        devices: devices.into(),
        events: Arc::clone(&events),
    };
    let audio = Audio::start_with_opener(opener, Some(effects));
    for _ in 0..cues {
        audio.play(Sound { id, theirs: false });
    }
    let dropped = audio.stop();
    let events = Arc::try_unwrap(events).unwrap().into_inner().unwrap();
    (dropped, events)
}

#[test]
fn a_missing_device_drops_each_cue_after_one_open_attempt() {
    use OutputEvent::Open;
    assert_eq!(play_through_outputs([None, None], 2), (2, vec![Open, Open]));
}

#[test]
fn a_device_that_appears_plays_the_next_cue() {
    use OutputEvent::{Open, Played};
    assert_eq!(
        play_through_outputs([None, Some((1, false))], 3),
        (1, vec![Open, Open, Played(1)])
    );
}

#[test]
fn losing_the_device_reopens_once_before_the_next_cue() {
    use OutputEvent::{Open, Played};
    assert_eq!(
        play_through_outputs([Some((1, true)), Some((2, false))], 3),
        (0, vec![Open, Played(1), Open, Played(2)])
    );
}

#[test]
fn a_failed_reopen_can_recover_on_a_later_cue() {
    use OutputEvent::{Open, Played};
    assert_eq!(
        play_through_outputs([Some((1, true)), None, Some((2, false))], 3),
        (1, vec![Open, Played(1), Open, Open, Played(2)])
    );
}

/// A host's version folder is where the sounds are looked for first, and without one the
/// lookup is the static binary's and the phones'.
#[test]
fn folder_prefers_the_version_dir() {
    let dir = std::path::Path::new("/versions/1");
    assert_eq!(files::folder_in(Some(dir)), dir.join("audio"));
    assert_ne!(files::folder_in(None), dir.join("audio"));
    assert_eq!(files::folder_in(None), files::folder());
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Two-stage ITU-R BS.1770 K-weighting filters at `rate` Hz.
fn k_weighting_filters(rate: f64) -> (Biquad, Biquad) {
    let pi = std::f64::consts::PI;

    // Stage 1: high-shelf pre-filter.
    let f0 = 1_681.974_450_955_533;
    let g = 3.999_843_853_973_347;
    let q = 0.707_175_236_955_419_6;
    let k = (pi * f0 / rate).tan();
    let vh = 10_f64.powf(g / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let stage1 = Biquad::new(
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    );

    // Stage 2: RLB high-pass filter.
    let f0 = 38.135_470_876_024_44;
    let q = 0.500_327_037_323_877_3;
    let k = (pi * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let stage2 = Biquad::new(
        1.0 / a0,
        -2.0 / a0,
        1.0 / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    );

    (stage1, stage2)
}

/// ITU-R BS.1770 integrated loudness (LUFS) for `clip`, scaled by `gain_db`.
/// When `active_only` is true, only frames whose scaled sample magnitude exceeds -50 dBFS
/// are included in the gated loudness average (after K-weighting the continuous signal).
fn integrated_loudness(clip: &files::Clip, gain_db: f64, active_only: bool) -> (f64, f64) {
    let channels = usize::from(rodio::Source::channels(&clip.buffer).get());
    let rate = f64::from(rodio::Source::sample_rate(&clip.buffer).get());
    let gain = 10_f64.powf(gain_db / 20.0);
    let silence_threshold = 10_f64.powf(-50.0 / 20.0);

    let samples: Vec<f64> = clip.buffer.clone().map(|s| f64::from(s) * gain).collect();
    let peak = samples.iter().map(|s| s.abs()).fold(0.0_f64, f64::max);
    let peak_db = if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f64::NEG_INFINITY
    };

    let (s1, s2) = k_weighting_filters(rate);
    let mut filters = vec![(s1, s2); channels];
    let mut weighted_power = Vec::with_capacity(clip.frames);

    for frame in samples.chunks_exact(channels) {
        let mut active = !active_only;
        let mut frame_power = 0.0;
        for (ch, &sample) in frame.iter().enumerate() {
            if active_only && sample.abs() >= silence_threshold {
                active = true;
            }
            let (ref mut f1, ref mut f2) = filters[ch];
            let y = f2.process(f1.process(sample));
            frame_power += y * y;
        }
        if active {
            weighted_power.push(frame_power);
        }
    }

    let n = weighted_power.len();
    assert!(n > 0, "clip has no non-silent samples");

    let block_len = ((0.4 * rate).round() as usize).max(1);
    let hop_len = ((0.1 * rate).round() as usize).max(1);
    let mut block_powers = Vec::new();
    if n < block_len {
        let mean_power = weighted_power.iter().sum::<f64>() / n as f64;
        block_powers.push(mean_power);
    } else {
        for start in (0..=n - block_len).step_by(hop_len) {
            let mean_power =
                weighted_power[start..start + block_len].iter().sum::<f64>() / block_len as f64;
            block_powers.push(mean_power);
        }
    }

    let power_to_lufs = |p: f64| {
        if p > 0.0 {
            -0.691 + 10.0 * p.log10()
        } else {
            f64::NEG_INFINITY
        }
    };

    let abs_gated: Vec<f64> = block_powers
        .into_iter()
        .filter(|&p| power_to_lufs(p) > -70.0)
        .collect();
    assert!(!abs_gated.is_empty(), "all blocks below -70 LUFS");

    let abs_mean = abs_gated.iter().sum::<f64>() / abs_gated.len() as f64;
    let rel_threshold = power_to_lufs(abs_mean) - 10.0;

    let rel_gated: Vec<f64> = abs_gated
        .into_iter()
        .filter(|&p| power_to_lufs(p) > rel_threshold)
        .collect();
    assert!(!rel_gated.is_empty(), "all blocks below relative gate");

    let rel_mean = rel_gated.iter().sum::<f64>() / rel_gated.len() as f64;
    (peak_db, power_to_lufs(rel_mean))
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        f64::midpoint(sorted[mid - 1], sorted[mid])
    } else {
        sorted[mid]
    }
}

/// Every effect's sample peak and gated loudness (after applying `Cue::gain`) and every music
/// track's integrated loudness stay within the set's range of the median.
///
/// Effects must stay within 3.5 dB of the median peak and 8 LU of the median loudness. Music
/// must stay within 4.5 LU of the median loudness. `game-17` (`pool_party_loopable.wav`) is
/// 4.33 LU below the median, because `music_gain` caps the transcode gain so that its true peak
/// stays under `PEAK_DB`, so the rest of the tracks could be held to 3 LU but it could not.
#[test]
fn every_sound_and_track_is_within_loudness_range() {
    const EFFECT_PEAK_RANGE_DB: f64 = 3.5;
    const EFFECT_LOUDNESS_RANGE_LU: f64 = 8.0;
    const MUSIC_LOUDNESS_RANGE_LU: f64 = 4.5;

    let manifest = Manifest::read().unwrap();
    let effects = files::decode_effects(&manifest).unwrap();

    let mut effect_rows = Vec::new();
    for (id, (clips, cue)) in effects.iter().zip(&manifest.sounds).enumerate() {
        let name = game_play::sound::NAMES[id];
        for (variant, clip) in clips.iter().enumerate() {
            let (peak_db, lufs) = integrated_loudness(clip, f64::from(cue.gain), true);
            effect_rows.push((format!("{name}-{variant}"), peak_db, lufs));
        }
    }

    let mut variants = Vec::new();
    for music in files::MUSIC {
        for n in 0..manifest.track(music).variants {
            variants.push((music, n));
        }
    }
    let music_rows: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = variants
            .chunks(variants.len().div_ceil(4))
            .map(|chunk| {
                scope.spawn(|| {
                    chunk
                        .iter()
                        .map(|(music, n)| {
                            let clip = files::decode_music(&manifest, *music, *n).unwrap();
                            let (_peak_db, lufs) = integrated_loudness(&clip, 0.0, false);
                            (format!("{}-{n}", files::music_name(*music)), lufs)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });

    let effect_peaks: Vec<f64> = effect_rows.iter().map(|(_, peak, _)| *peak).collect();
    let effect_lufs: Vec<f64> = effect_rows.iter().map(|(_, _, lufs)| *lufs).collect();
    let music_lufs: Vec<f64> = music_rows.iter().map(|(_, lufs)| *lufs).collect();

    let median_effect_peak = median(&effect_peaks);
    let median_effect_lufs = median(&effect_lufs);
    let median_music_lufs = median(&music_lufs);

    println!(
        "Effects ({} files): median peak = {median_effect_peak:.2} dBFS, median loudness = {median_effect_lufs:.2} LUFS",
        effect_rows.len()
    );
    println!("{:<28} {:>10} {:>12}", "effect", "peak_dBFS", "loud_LUFS");
    for (name, peak, lufs) in &effect_rows {
        println!("{name:<28} {peak:>10.2} {lufs:>12.2}");
    }

    println!(
        "\nMusic ({} files): median loudness = {median_music_lufs:.2} LUFS",
        music_rows.len()
    );
    println!("{:<28} {:>12}", "track", "loud_LUFS");
    for (name, lufs) in &music_rows {
        println!("{name:<28} {lufs:>12.2}");
    }

    let mut failures = Vec::new();
    for (name, peak, lufs) in &effect_rows {
        if (peak - median_effect_peak).abs() > EFFECT_PEAK_RANGE_DB {
            failures.push(format!(
                "effect {name}: peak {peak:.2} dBFS differs from median {median_effect_peak:.2} dBFS by more than {EFFECT_PEAK_RANGE_DB:.1} dB"
            ));
        }
        if (lufs - median_effect_lufs).abs() > EFFECT_LOUDNESS_RANGE_LU {
            failures.push(format!(
                "effect {name}: loudness {lufs:.2} LUFS differs from median {median_effect_lufs:.2} LUFS by more than {EFFECT_LOUDNESS_RANGE_LU:.1} LU"
            ));
        }
    }
    for (name, lufs) in &music_rows {
        if (lufs - median_music_lufs).abs() > MUSIC_LOUDNESS_RANGE_LU {
            failures.push(format!(
                "music {name}: loudness {lufs:.2} LUFS differs from median {median_music_lufs:.2} LUFS by more than {MUSIC_LOUDNESS_RANGE_LU:.1} LU"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Waits for the audio thread to say where its music is, which it does once it has decoded a
/// track and started it.
fn first_position(audio: &Audio) -> vellum_client::audio::Position {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(position) = audio.position() {
            return position;
        }
        assert!(Instant::now() < until, "no music started");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn one_device() -> ScriptedSink {
    ScriptedSink {
        devices: [Some((1, false))].into(),
        events: Arc::default(),
    }
}

/// When the app updates itself, the old version of the library hands over where its music is
/// and is closed, and the new one starts after its library loads. The new version plays the
/// same track from where it would have got to had it never stopped: the old position plus the
/// time the swap took, here a pause of 600 milliseconds. Through the menu music, and through a
/// game's music, which stays the game's rather than becoming the menu's.
#[test]
fn an_update_plays_the_music_on_from_where_it_would_have_got_to() {
    use vellum_client::audio::handoff;

    const SWAP: Duration = Duration::from_millis(600);
    for music in [Music::Menu, Music::Game] {
        let old = Audio::start_with_opener(one_device(), Some(Vec::new()));
        old.music(Some(music));
        first_position(&old);
        std::thread::sleep(Duration::from_millis(200));
        let stopped = old.position().unwrap();
        let mut written = serde_json::Map::new();
        handoff::write(stopped, &mut written);
        let handed = Instant::now();
        let _ = old.stop();
        std::thread::sleep(SWAP);

        let new = Audio::start_with_opener(one_device(), Some(Vec::new()));
        new.resume(handoff::read(&serde_json::Value::Object(written)).unwrap());
        new.music(Some(music));
        let resumed = first_position(&new);
        let expected = stopped.at + handed.elapsed();
        let _ = new.stop();

        assert_eq!((resumed.music, resumed.variant), (music, stopped.variant));
        let off = resumed.at.abs_diff(expected);
        assert!(
            off < Duration::from_millis(250),
            "{music:?} resumed at {:?}, {off:?} from {expected:?}",
            resumed.at
        );
    }
}
