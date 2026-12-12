//! The Gameplay tab: the automatic choices, full control, the language and what the app may
//! send home.

use super::super::{Info, Inputs, Message, State};
use super::{choice, explained, labelled, switch};
use crate::settings::{Locale, Setting};
use game_table::words::Words;
use kit_base::tokens::space;
use kit_ui::element::{Align, Element};
use kit_ui::widgets::{button, list};
use vellum_messages::Msg;

/// The tab's rows, in the order of the settings list.
pub(super) fn rows(state: &State, input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let words = &input.words;
    let said = |message: Msg| words.format(&message);
    let mut rows = vec![
        explained(
            state,
            Info::AutoTap,
            &said(Msg::screen_auto_tap()),
            switch(
                words,
                &said(Msg::screen_auto_tap()),
                settings.auto_tap,
                Setting::AutoTap,
            ),
        ),
        explained(
            state,
            Info::AutoOrder,
            &said(Msg::screen_auto_order_triggers()),
            switch(
                words,
                &said(Msg::screen_auto_order_triggers()),
                settings.auto_order,
                Setting::AutoOrder,
            ),
        ),
        explained(
            state,
            Info::AutoReplacement,
            &said(Msg::screen_auto_choose_replacements()),
            switch(
                words,
                &said(Msg::screen_auto_choose_replacements()),
                settings.auto_replacement,
                Setting::AutoReplacement,
            ),
        ),
        switch(
            words,
            &said(Msg::screen_full_control()),
            settings.full_control,
            Setting::FullControl,
        ),
    ];
    rows.extend(privacy(state, input));
    rows
}

pub(super) fn privacy(state: &State, input: &Inputs) -> Vec<Element> {
    let settings = input.settings;
    let words = &input.words;
    let said = |message: Msg| words.format(&message);
    let mut rows = language(words, state.languages_open, settings.locale);
    rows.push(explained(
        state,
        Info::CrashReports,
        &said(Msg::screen_send_crash_reports()),
        switch(
            words,
            &said(Msg::screen_send_crash_reports()),
            settings.collect_crash_reports,
            Setting::CollectCrashReports,
        ),
    ));
    rows.push(explained(
        state,
        Info::GameplayLogs,
        &said(Msg::screen_send_gameplay_logs()),
        switch(
            words,
            &said(Msg::screen_send_gameplay_logs()),
            settings.collect_gameplay_logs,
            Setting::CollectGameplayLogs,
        ),
    ));
    rows
}

/// The language row: a button showing the chosen language that opens the list of every
/// language under it while `open`. The list is a plain list in the sheet rather than a menu
/// sheet of its own, so it scrolls with the other rows.
fn language(words: &Words, open: bool, chosen: Locale) -> Vec<Element> {
    let label = words.format(&Msg::screen_language());
    let row = labelled(
        &label,
        button(&words.format(&native(chosen)))
            .name(&label)
            .min_width(0.0)
            .on_press(Message::Languages),
    );
    let languages = open.then(|| {
        list(
            "languages",
            Locale::ALL.iter().map(|&locale| {
                choice(
                    &label,
                    &words.format(&native(locale)),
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
fn native(locale: Locale) -> Msg {
    match locale {
        Locale::English => Msg::screen_language_english(),
        Locale::Japanese => Msg::screen_language_japanese(),
        Locale::French => Msg::screen_language_french(),
        Locale::Italian => Msg::screen_language_italian(),
        Locale::German => Msg::screen_language_german(),
        Locale::Spanish => Msg::screen_language_spanish(),
    }
}
