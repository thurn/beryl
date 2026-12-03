//! The Gameplay tab: the automatic choices, full control, the language and what the app may
//! send home.

use super::super::{Inputs, Message, State};
use super::{choice, labelled, switch};
use crate::settings::{Locale, Setting};
use kit_base::tokens::space;
use kit_ui::element::{Align, Element};
use kit_ui::widgets::{button, list};

/// The tab's rows, in the order of the settings list.
pub(super) fn rows(state: &State, input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let mut rows = vec![
        switch("Auto Tap", settings.auto_tap, Setting::AutoTap),
        switch(
            "Auto-order triggers",
            settings.auto_order,
            Setting::AutoOrder,
        ),
        switch(
            "Auto-choose replacements",
            settings.auto_replacement,
            Setting::AutoReplacement,
        ),
        switch("Full control", settings.full_control, Setting::FullControl),
    ];
    rows.extend(language(state.languages_open, settings.locale));
    rows.push(switch(
        "Send crash reports",
        settings.collect_crash_reports,
        Setting::CollectCrashReports,
    ));
    rows.push(switch(
        "Send gameplay logs",
        settings.collect_gameplay_logs,
        Setting::CollectGameplayLogs,
    ));
    rows
}

/// The language row: a button showing the chosen language that opens the list of every
/// language under it while `open`. The list is a plain list in the sheet rather than a menu
/// sheet of its own, so it scrolls with the other rows.
fn language(open: bool, chosen: Locale) -> Vec<Element> {
    let row = labelled(
        "Language",
        button(native(chosen))
            .name("Language")
            .min_width(0.0)
            .on_press(Message::Languages),
    );
    let languages = open.then(|| {
        list(
            "languages",
            Locale::ALL.iter().map(|&locale| {
                choice(
                    "Language",
                    native(locale),
                    locale == chosen,
                    Setting::Locale(locale),
                )
            }),
        )
        .gap(space::S)
        .align_items(Align::Stretch)
        // As tall as its rows: the rows of the tab scroll, not the list.
        .shrink(0.0)
    });
    std::iter::once(row).chain(languages).collect()
}

/// The language's name in that language. Japanese is named in English, because no bundled font
/// has Japanese characters, which would be drawn as the missing-character glyph.
const fn native(locale: Locale) -> &'static str {
    match locale {
        Locale::English => "English",
        Locale::Japanese => "Japanese",
        Locale::French => "Français",
        Locale::Italian => "Italiano",
        Locale::German => "Deutsch",
        Locale::Spanish => "Español",
    }
}
