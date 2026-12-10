//! The analytics events the app sends to `PostHog`, each with its own properties.
//! [`crate::Telemetry::record`] adds the common properties ([`crate::facts::Facts`]) and the
//! install id, and applies the first-hour rule.
//!
//! The first-hour rule: while the install has spent less than 60 minutes in matches
//! ([`crate::State::match_tenths`] under [`FIRST_HOUR_TENTHS`]) every event is sent. After that
//! only the events whose [`Event::always_sent`] is true are sent.
//!
//! No property holds a path, a player's own deck name, card names the player typed or any other
//! free text.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

/// Sixty minutes of matches, in the tenths of a minute that [`crate::State`] counts.
pub const FIRST_HOUR_TENTHS: u64 = 600;

/// One analytics event. Its name is the variant's name in `snake_case`, and its fields are its
/// properties besides the common ones.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// Once per launch, after the first frame was shown.
    AppStarted {
        /// From the start of the process to the first frame shown, in milliseconds. In the
        /// desktop app the start is the library's, after `launch_wait_ms` and `host_ms`.
        first_frame_ms: u64,
        /// In the desktop app, from the kernel creating the process to the host's `main`, in
        /// milliseconds. On macOS this includes Gatekeeper's checks on a first launch. `None`
        /// where the host does not measure it.
        launch_wait_ms: Option<u64>,
        /// In the desktop app, from the host's `main` to starting the library, in milliseconds.
        host_ms: Option<u64>,
        /// Whether the run before this one ended cleanly.
        last_run_clean: bool,
    },
    /// The Analytics prompt was answered "Yes". A "No" sends nothing.
    ConsentAnswered,
    /// The startup measurement chose the tier.
    TierChosen {
        /// The graphics setting: `automatic`, `baseline` or `enhanced`.
        setting: String,
        /// The median measured frame, in milliseconds, when frames were measured.
        median_ms: Option<f64>,
        /// The slowest measured frame, in milliseconds, when frames were measured.
        slowest_ms: Option<f64>,
        /// The tier chosen: `baseline` or `enhanced`.
        tier: String,
    },
    /// The rate rule or the player changed the tier or the frame rate.
    TierChanged {
        /// A tier (`baseline`, `enhanced`) or a rate (`60hz`).
        from: String,
        to: String,
        /// `rate_rule`, `setting` or `low_memory`.
        reason: String,
    },
    /// The AI's calibration finished.
    CalibrationDone {
        steps_per_second: f64,
        /// The effort the calibration chose.
        effort: String,
    },
    /// A match began.
    MatchStarted {
        /// The decks' names from the built-in list, never a player's own deck name.
        decks: Vec<String>,
        /// The AI's effort.
        effort: String,
        /// The replay file's name without extension, when available.
        #[serde(skip_serializing_if = "Option::is_none")]
        game: Option<String>,
    },
    /// A game ended.
    GameFinished {
        /// `win`, `loss`, `draw`, `concession` or `stalled`, for the player.
        result: String,
        turns: u32,
        duration_s: f64,
        /// Frame times' 50th, 95th and 99th percentiles, in milliseconds.
        #[serde(skip_serializing_if = "Option::is_none")]
        frame_ms: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        late_frames: Option<u64>,
        /// The AI's thinking time per decision: 50th, 95th and 99th percentiles and the slowest,
        /// in milliseconds.
        #[serde(skip_serializing_if = "Option::is_none")]
        decision_thinking_ms: Option<[f64; 4]>,
        /// The same of the wall time per decision.
        #[serde(skip_serializing_if = "Option::is_none")]
        decision_wall_ms: Option<[f64; 4]>,
        /// The most memory the process held, in megabytes, where the platform says.
        #[serde(skip_serializing_if = "Option::is_none")]
        peak_memory_mb: Option<u64>,
        /// How many errors of each kind the game had.
        errors: BTreeMap<String, u32>,
        /// The replay file's name without extension, when available.
        #[serde(skip_serializing_if = "Option::is_none")]
        game: Option<String>,
    },
    /// A prompt was answered, in the first hour only.
    PromptAnswered {
        /// What the prompt was for.
        purpose: String,
        /// From when it was shown to when it was answered, in milliseconds.
        answer_ms: u64,
        /// `mouse`, `touch`, `keyboard` or `controller`.
        input_kind: String,
    },
    /// Something failed: a save, a resume, an image download, or a stall.
    Error {
        /// What failed.
        kind: String,
        /// A short code, never a path or message text.
        code: String,
    },
    /// An update was swapped in.
    UpdateApplied {
        /// The version before and after.
        from: String,
        to: String,
    },
    /// An update failed and the app fell back to the version it had.
    UpdateFailed {
        from: String,
        to: String,
        reason: String,
    },
}

impl Event {
    /// The AI's calibration finished at `steps_per_second`, choosing `effort`.
    #[must_use]
    pub fn calibration_done(steps_per_second: f64, effort: &str) -> Self {
        Self::CalibrationDone {
            steps_per_second,
            effort: effort.to_owned(),
        }
    }

    /// The update from version `from` to version `to` was swapped in.
    #[must_use]
    pub fn update_applied(from: &str, to: &str) -> Self {
        Self::UpdateApplied {
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }

    /// The update from version `from` to version `to` failed for `reason`, a short code.
    #[must_use]
    pub fn update_failed(from: &str, to: &str, reason: &str) -> Self {
        Self::UpdateFailed {
            from: from.to_owned(),
            to: to.to_owned(),
            reason: reason.to_owned(),
        }
    }

    /// The event's name as `PostHog` stores it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::AppStarted { .. } => "app_started",
            Self::ConsentAnswered => "consent_answered",
            Self::TierChosen { .. } => "tier_chosen",
            Self::TierChanged { .. } => "tier_changed",
            Self::CalibrationDone { .. } => "calibration_done",
            Self::MatchStarted { .. } => "match_started",
            Self::GameFinished { .. } => "game_finished",
            Self::PromptAnswered { .. } => "prompt_answered",
            Self::Error { .. } => "error",
            Self::UpdateApplied { .. } => "update_applied",
            Self::UpdateFailed { .. } => "update_failed",
        }
    }

    /// How many occurrences can wait in memory while the Analytics answer is pending.
    /// Startup measurements and the first game's measurements each get a slot. The app
    /// sends up to five different errors once per run, and an update may mark several
    /// versions bad between launches.
    pub(crate) const fn held_limit(&self) -> usize {
        match self {
            Self::AppStarted { .. }
            | Self::TierChosen { .. }
            | Self::CalibrationDone { .. }
            | Self::MatchStarted { .. }
            | Self::GameFinished { .. }
            | Self::UpdateApplied { .. } => 1,
            Self::Error { .. } => 5,
            Self::UpdateFailed { .. } => 8,
            Self::ConsentAnswered | Self::TierChanged { .. } | Self::PromptAnswered { .. } => 0,
        }
    }

    /// Whether the event is still sent after the first hour of matches.
    #[must_use]
    pub const fn always_sent(&self) -> bool {
        matches!(
            self,
            Self::AppStarted { .. }
                | Self::TierChosen { .. }
                | Self::GameFinished { .. }
                | Self::Error { .. }
                | Self::UpdateApplied { .. }
                | Self::UpdateFailed { .. }
        )
    }

    /// The event's own properties, keyed by its fields' names.
    #[must_use]
    pub fn properties(&self) -> Map<String, Value> {
        let Ok(Value::Object(mut map)) = serde_json::to_value(self) else {
            return Map::new();
        };
        map.remove("event");
        map
    }
}

#[cfg(test)]
mod tests {
    use super::Event;

    #[test]
    fn the_name_is_the_serialized_tag() {
        let events = [
            Event::ConsentAnswered,
            Event::calibration_done(1.0, "medium"),
            Event::update_applied("1", "2"),
            Event::update_failed("1", "2", "hash"),
        ];
        for event in events {
            let value = serde_json::to_value(&event).unwrap();
            assert_eq!(value["event"], event.name());
            assert!(!event.properties().contains_key("event"));
        }
    }
}
