//! Sound: every file the manifest lists decodes, the looping tracks are cut at loops.json's
//! exact lengths, effects respect priority and the voice cap, and the audio thread recovers
//! when its output changes or disappears.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZero;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_screens::screens::Music;
use beryl_client::audio::device::{Mixer, Sink};
use beryl_client::audio::files::{self, Clip, Manifest};
use beryl_client::audio::voices::{Ask, Playing, Priority, choose};
use beryl_client::audio::{Audio, Output};
use kit_frame::frame::{Sound, SoundId};
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};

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
