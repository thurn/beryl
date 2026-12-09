//! Downloads follow the effective locale. Ready assets are registered on the app thread.

use std::collections::HashSet;
use std::path::PathBuf;

use app_client::Client;
use app_client::settings::Locale;
use vellum_host::{Assets, LanguageTable};
use vellum_update::Updater;

const JAPANESE_FONT: &str = "font-ja";

pub(super) fn groups(locale: Locale) -> Vec<String> {
    let Some(code) = vellum_host::language_code(locale) else {
        return Vec::new();
    };
    let mut wanted = vec![format!("cards-{code}")];
    if locale == Locale::Japanese {
        wanted.push(JAPANESE_FONT.to_owned());
    }
    wanted
}

pub(crate) struct LocaleAssets {
    locale: Locale,
    // Registered font bytes stay in the shaper after a locale change. Reacquiring the same
    // downloaded file must not consume another font slot.
    fonts: HashSet<PathBuf>,
}

impl LocaleAssets {
    pub(crate) fn new(locale: Locale) -> Self {
        Self {
            locale,
            fonts: HashSet::new(),
        }
    }

    pub(crate) fn update(&mut self, updater: &Updater, client: &mut Client, assets: &mut Assets) {
        let locale = client.locale();
        if locale != self.locale {
            self.locale = locale;
            updater.set_wanted_groups(groups(locale));
        }
        for group in updater.take_ready_groups() {
            if group.name == JAPANESE_FONT {
                if self.locale != Locale::Japanese {
                    continue;
                }
                for file in group.files {
                    let font = file.path.extension().and_then(|ext| ext.to_str());
                    if !matches!(font, Some("ttf" | "otf")) || self.fonts.contains(&file.path) {
                        continue;
                    }
                    match assets.register_font(client, file.bytes) {
                        Ok(_) => {
                            self.fonts.insert(file.path);
                        }
                        Err(error) => {
                            log::warn!("Could not register font {}: {error}", file.path.display());
                        }
                    }
                }
            } else if let Some(code) = vellum_host::language_code(self.locale)
                && group.name.strip_prefix("cards-") == Some(code)
            {
                let filename = format!("{}.bin", group.name);
                if let Some(file) = group.files.into_iter().find(|file| {
                    file.path.file_name().and_then(|name| name.to_str()) == Some(filename.as_str())
                }) {
                    if let Some(table) = LanguageTable::from_bytes(file.bytes) {
                        assets.set_language_table(self.locale, table);
                    } else {
                        log::warn!("Could not open card printing table {}", file.path.display());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_japanese_adds_a_font_and_english_adds_nothing() {
        for (locale, wanted) in [
            (Locale::English, &[][..]),
            (Locale::Japanese, &["cards-ja", "font-ja"][..]),
            (Locale::French, &["cards-fr"][..]),
            (Locale::Italian, &["cards-it"][..]),
            (Locale::German, &["cards-de"][..]),
            (Locale::Spanish, &["cards-es"][..]),
        ] {
            assert_eq!(groups(locale), wanted);
        }
    }
}
