//! The music's part of the state one version of the library hands to the next when the app
//! updates itself while it runs (`app_client::Client::handoff`): the track playing and how far
//! into it the music has played, so that the new version plays on from there rather than
//! starting the menu music again.
//!
//! It is written as `"music": {"track": "menu", "variant": 1, "position_ms": 81250}`. A reader
//! ignores fields it does not know, and takes nothing when a field is missing or names a track
//! it does not have.

use std::time::Duration;

use app_screens::screens::Music;
use serde_json::{Map, Value, json};

use super::Position;

/// The key the music is handed over under.
const KEY: &str = "music";

/// Each music's name in a handoff.
const NAMES: [(Music, &str); 4] = [
    (Music::Menu, "menu"),
    (Music::Game, "game"),
    (Music::Win, "win"),
    (Music::Loss, "loss"),
];

/// Adds where the music is to `handoff`.
pub fn write(position: Position, handoff: &mut Map<String, Value>) {
    let Some((_, track)) = NAMES.iter().find(|(music, _)| *music == position.music) else {
        return;
    };
    let position_ms = u64::try_from(position.at.as_millis()).unwrap_or(u64::MAX);
    handoff.insert(
        KEY.to_owned(),
        json!({"track": track, "variant": position.variant, "position_ms": position_ms}),
    );
}

/// Where the music was in a handoff, if it says.
#[must_use]
pub fn read(handoff: &Value) -> Option<Position> {
    let music = handoff.get(KEY)?;
    let track = music.get("track")?.as_str()?;
    let (music_of, _) = NAMES.iter().find(|(_, name)| *name == track)?;
    Some(Position {
        music: *music_of,
        variant: usize::try_from(music.get("variant")?.as_u64()?).ok()?,
        at: Duration::from_millis(
            music
                .get("position_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        ),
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
        assert_eq!(read(&Value::Object(handoff)), Some(position));
        let strange = json!({"music": {"track": "credits", "variant": 0, "position_ms": 5}});
        assert_eq!(read(&strange), None);
        assert_eq!(read(&json!({"screen": "start"})), None);
    }
}
