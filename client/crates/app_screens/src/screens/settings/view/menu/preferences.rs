//! The sound levels, language and reporting preferences on the menu card.

use super::super::{compact, gameplay, graphics};
use super::{Dropdown, Info, Message, Page};
use crate::settings::{Locale, Setting};
use kit_ui::element::{Action, Element};
use vellum_messages::Msg;

impl Page<'_> {
    pub(super) fn audio(&self) -> Vec<Element> {
        let settings = self.input.settings;
        let words = &self.input.words;
        let slider = |name: Msg, setting: Setting| {
            let label = words.format(&name);
            let level = setting.level().expect("a volume control sets a level");
            let readout = graphics::percent(words, u32::from(level));
            let action = Action::new(Message::Change(setting));
            self.card
                .row(&label, self.card.slider(&label, level, &readout, action))
        };
        let mut rows = vec![
            slider(Msg::screen_master(), Setting::Master(settings.master)),
            slider(Msg::screen_music(), Setting::Music(settings.music)),
            slider(Msg::screen_effects(), Setting::Effects(settings.effects)),
            self.checkbox(
                &Msg::screen_mute(),
                settings.muted,
                Setting::Muted(!settings.muted),
                None,
            ),
        ];
        if !compact(self.input) {
            rows.push(self.checkbox(
                &Msg::screen_mute_in_background(),
                settings.mute_in_background,
                Setting::MuteInBackground(!settings.mute_in_background),
                None,
            ));
        }
        rows
    }

    pub(super) fn privacy(&self) -> [Element; 3] {
        let settings = self.input.settings;
        let words = &self.input.words;
        [
            // The client resolves the system language for display. A saved
            // preference is created only if the player confirms a choice.
            self.field(
                Dropdown::Language,
                Setting::Locale(settings.locale),
                Locale::ALL.iter().map(|&locale| {
                    (
                        Setting::Locale(locale),
                        words.format(&gameplay::native(locale)),
                    )
                }),
            ),
            self.checkbox(
                &Msg::screen_send_crash_reports(),
                settings.collect_crash_reports,
                Setting::CollectCrashReports(!settings.collect_crash_reports),
                Some(Info::CrashReports),
            ),
            self.checkbox(
                &Msg::screen_send_gameplay_logs(),
                settings.collect_gameplay_logs,
                Setting::CollectGameplayLogs(!settings.collect_gameplay_logs),
                Some(Info::GameplayLogs),
            ),
        ]
    }
}
