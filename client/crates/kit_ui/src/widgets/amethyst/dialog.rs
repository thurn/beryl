//! The safe answer comes first in reading order. Long questions scroll
//! independently so both answers stay available at large text sizes.

use super::Card;
use crate::element::{Element, TextAlign, column, text};
use kit_base::tokens::{color, space, type_style};

impl Card {
    fn heading(self, title: &str) -> Element {
        text(title)
            .style(self.display_type(
                type_style::AMETHYST_TITLE,
                type_style::AMETHYST_SECTION.size,
            ))
            .color(color::AMETHYST_TEXT)
            .padding(space::L)
            .text_align(TextAlign::Center)
            .fit(true)
    }

    #[must_use]
    pub fn question(self, title: &str, detail: &str, safe: Element, accept: Element) -> Element {
        self.assemble(
            self.heading(title),
            self.body()
                .child(column().grow(1.0))
                .child(
                    text(detail)
                        .style(type_style::AMETHYST_LABEL)
                        .color(color::AMETHYST_TEXT)
                        .shrink(0.0),
                )
                .child(column().grow(1.0)),
            Some(self.footer([safe, accept])),
        )
    }

    /// Once the session accepts a request there is no second action to take.
    #[must_use]
    pub fn progress(self, title: &str, status: &str) -> Element {
        self.assemble(
            self.heading(title),
            self.body()
                .child(column().grow(1.0))
                .child(self.action(status).enabled(false))
                .child(column().grow(1.0)),
            None,
        )
    }
}
