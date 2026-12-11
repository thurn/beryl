//! The music's part of the state one version of the library hands to the next when the app
//! updates itself while it runs (`app_client::Client::handoff`): the track playing and how far
//! into it the music has played, so that the new version plays on from there rather than
//! starting the menu music again.
//!
//! It is written as
//! `"music": {"track": "menu", "variant": 1, "position_ms": 81250, "written_unix_ms": ...}`.
//! The old version keeps playing until the host closes it, and the new one starts playing only
//! once its library has loaded and it has decoded the track, so `written_unix_ms` (the wall
//! clock when the position was taken) lets the new version add the time the swap took and play
//! on from where the music would be had it never stopped. A reader ignores fields it does not
//! know, takes nothing when a field is missing or names a track it does not have, and treats a
//! handoff with no `written_unix_ms` as written just now.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use app_screens::screens::Music;
use serde_json::{Map, Value, json};

use super::{Position, Resume};

/// The key the music is handed over under.
const KEY: &str = "music";

/// Each music's name in a handoff.
const NAMES: [(Music, &str); 4] = [
    (Music::Menu, "menu"),
    (Music::Game, "game"),
    (Music::Win, "win"),
    (Music::Loss, "loss"),
];

/// Adds where the music is now to `handoff`.
pub fn write(position: Position, handoff: &mut Map<String, Value>) {
    let Some((_, track)) = NAMES.iter().find(|(music, _)| *music == position.music) else {
        return;
    };
    let position_ms = u64::try_from(position.at.as_millis()).unwrap_or(u64::MAX);
    handoff.insert(
        KEY.to_owned(),
        json!({
            "track": track,
            "variant": position.variant,
            "position_ms": position_ms,
            "written_unix_ms": unix_ms(),
        }),
    );
}

/// Where the music was in a handoff, if it says, and when it was there.
#[must_use]
pub fn read(handoff: &Value) -> Option<Resume> {
    let music = handoff.get(KEY)?;
    let track = music.get("track")?.as_str()?;
    let (music_of, _) = NAMES.iter().find(|(_, name)| *name == track)?;
    let position = Position {
        music: *music_of,
        variant: usize::try_from(music.get("variant")?.as_u64()?).ok()?,
        at: Duration::from_millis(
            music
                .get("position_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        ),
    };
    // A clock set back between the two versions counts as no time passing.
    let since = music
        .get("written_unix_ms")
        .and_then(Value::as_u64)
        .map_or(Duration::ZERO, |written| {
            Duration::from_millis(unix_ms().saturating_sub(written))
        });
    let now = Instant::now();
    Some(Resume {
        position,
        taken: now.checked_sub(since).unwrap_or(now),
    })
}

/// The wall clock in milliseconds since 1970, which both versions of the library share since
/// they run in one process.
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_reads_back_as_written_and_a_strange_track_reads_as_none() {
        let position = Position {
            music: Music::Menu,
            variant: 2,
            at: Duration::from_millis(81_250),
        };
        let mut handoff = Map::new();
        write(position, &mut handoff);
        let resume = read(&Value::Object(handoff)).unwrap();
        assert_eq!(resume.position, position);
        assert!(resume.taken.elapsed() < Duration::from_secs(1));
        let strange = json!({"music": {"track": "credits", "variant": 0, "position_ms": 5}});
        assert!(read(&strange).is_none());
        assert!(read(&json!({"screen": "start"})).is_none());
    }
}
