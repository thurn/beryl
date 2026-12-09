//! The Audio tab: the three levels and the two ways to mute, then who made the sounds.

use super::super::Inputs;
use super::{compact, credits, level, switch};
use crate::settings::Setting;
use kit_ui::element::Element;
use vellum_messages::Msg;

/// The tab's rows, in the order of the settings list. A phone's operating system decides what
/// plays in the background, so a phone shows no muting in the background.
pub(super) fn rows(input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let words = &input.words;
    let said = |message: Msg| words.format(&message);
    let mut rows = vec![
        level(
            &said(Msg::screen_master()),
            Setting::Master(settings.master),
        ),
        level(&said(Msg::screen_music()), Setting::Music(settings.music)),
        level(
            &said(Msg::screen_effects()),
            Setting::Effects(settings.effects),
        ),
        switch(
            words,
            &said(Msg::screen_mute()),
            settings.muted,
            Setting::Muted,
        ),
    ];
    if !compact(input) {
        rows.push(switch(
            words,
            &said(Msg::screen_mute_in_background()),
            settings.mute_in_background,
            Setting::MuteInBackground,
        ));
    }
    rows.push(credits(words));
    rows
}
