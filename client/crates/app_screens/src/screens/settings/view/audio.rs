//! The Audio tab: the three levels and the two ways to mute, then who made the sounds.

use super::super::Inputs;
use super::{compact, credits, level, switch};
use crate::settings::Setting;
use kit_ui::element::Element;

/// The tab's rows, in the order of the settings list. A phone's operating system decides what
/// plays in the background, so a phone shows no muting in the background.
pub(super) fn rows(input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let mut rows = vec![
        level("Master", Setting::Master(settings.master)),
        level("Music", Setting::Music(settings.music)),
        level("Effects", Setting::Effects(settings.effects)),
        switch("Mute", settings.muted, Setting::Muted),
    ];
    if !compact(input) {
        rows.push(switch(
            "Mute in background",
            settings.mute_in_background,
            Setting::MuteInBackground,
        ));
    }
    rows.push(credits());
    rows
}
