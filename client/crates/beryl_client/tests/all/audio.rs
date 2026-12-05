//! Sound: every file the manifest lists decodes, the looping tracks are cut at loops.json's
//! exact lengths, effects respect priority and the voice cap, and an audio thread with no
//! output starts and drops what it is sent.

use std::time::{Duration, Instant};

use app_screens::screens::Music;
use beryl_client::audio::files::{self, Manifest};
use beryl_client::audio::voices::{Ask, Playing, Priority, choose};
use beryl_client::audio::{Audio, Output};
use kit_frame::frame::{Sound, SoundId};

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

/// A host's version folder is where the sounds are looked for first, and without one the
/// lookup is the static binary's and the phones'.
#[test]
fn folder_prefers_the_version_dir() {
    let dir = std::path::Path::new("/versions/1");
    assert_eq!(files::folder_in(Some(dir)), dir.join("audio"));
    assert_ne!(files::folder_in(None), dir.join("audio"));
    assert_eq!(files::folder_in(None), files::folder());
}
