//! A front-facing menu card. The same measured box holds the page chrome,
//! the scroll viewport and the interactive controls at every screen size.

mod controls;
mod dialog;
mod options;

pub use controls::{binding, checkbox, disclosure, icon, info, section, text_field, with_help};
pub use options::{list, option};

use crate::element::{
    Align, Element, Justify, Overflow, Position, Shown, TextAlign, column, row, text,
};
use crate::widgets::{button, icons, screen::whole_window};
use kit_base::geometry::Window;
use kit_base::paint::MenuSurface;
use kit_base::tokens::{color, gradient, ratio, shadow, size, space, type_style};
use kit_base::typography::TypeStyle;
use kit_frame::frame::Role;

/// The first action here is the default when the body has no controls.
pub const FOOTER: &str = "menu footer";
/// The scroll position of this region belongs to the current menu page.
pub const BODY: &str = "menu body";

/// The outer rectangle is stable across pages, including pages with a footer.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    window: Window,
    pub width: f32,
    pub height: f32,
    scale: f32,
    compact: bool,
}

impl Card {
    /// Keep fractional points until layout has placed both sides of every edge.
    #[must_use]
    pub fn fit(window: Window, compact: bool) -> Self {
        let safe = window.safe_rect();
        let width = safe.width;
        let height = safe.height;
        let gutter = if width > height {
            size::AMETHYST_SHORT_GUTTER
        } else {
            size::AMETHYST_GUTTER
        };
        let available = height - 2.0 * gutter;
        let limit = if compact {
            available
        } else {
            available.min(height * ratio::AMETHYST_HEIGHT_CAP)
        };
        let height = ((width - 2.0 * gutter) * ratio::AMETHYST_ASPECT)
            .min(limit)
            .max(0.0);
        Self {
            window,
            width: height / ratio::AMETHYST_ASPECT,
            height,
            scale: height / size::AMETHYST_REFERENCE,
            compact,
        }
    }

    fn display_type(self, mut style: TypeStyle, minimum: f32) -> TypeStyle {
        style.size = (style.size * self.scale).max(minimum);
        style.letter_spacing *= self.scale;
        style
    }

    /// A main action retains its accessible label when a translation needs
    /// smaller lettering to fit the available width.
    #[must_use]
    pub fn action(self, label: &str) -> Element {
        button(label)
            .surface(MenuSurface::Button)
            .style(self.display_type(type_style::AMETHYST_ACTION, type_style::AMETHYST_LABEL.size))
            .padding(0.0)
            .height((self.height * ratio::AMETHYST_ACTION_HEIGHT).max(size::AMETHYST_TARGET))
            .min_width(0.0)
            .shrink(0.0)
            .radius(self.scale * size::AMETHYST_RADIUS)
            .background(color::AMETHYST_FIELD)
            .background_image(vec![gradient::AMETHYST_FACE])
            .border((color::AMETHYST_SILVER, size::AMETHYST_HAIRLINE))
            .box_shadow(shadow::AMETHYST_FACE.to_vec())
            .color(color::AMETHYST_TEXT)
    }

    /// A shorter header on small screens leaves space for four touch targets.
    #[must_use]
    pub fn home(self, title: &str, actions: [Element; 4]) -> Element {
        let count = actions.len() as f32;
        let free = (self.height - count * size::AMETHYST_TARGET).max(0.0);
        let spaces = count + 1.0;
        let gap = (self.height * ratio::AMETHYST_ACTION_GAP).min(free / (2.0 * spaces));
        let top = (self.height * ratio::AMETHYST_MASTHEAD)
            .min((free - spaces * gap).max(self.height * ratio::AMETHYST_SHORT_HEADER));
        let inset = (self.width * (1.0 - ratio::AMETHYST_ACTION_WIDTH) / 2.0
            - size::AMETHYST_HAIRLINE)
            .max(0.0);
        let header = column()
            .height(top - gap)
            .justify_content(Justify::Center)
            .padding(inset)
            .child(
                text(title)
                    .style(self.display_type(type_style::AMETHYST_WORDMARK, 0.0))
                    .color(color::AMETHYST_TEXT)
                    .text_align(TextAlign::Center)
                    .fit(true)
                    .min_width(0.0),
            )
            .child(divider(inset, gap));
        let mut body = column().gap(gap).children(actions);
        body.style.padding = [gap, inset, gap, inset];
        self.assemble(header, body, None)
    }

    /// Center the title on the card. On very short windows, give it the
    /// space opposite Close so that it stays legible at phone widths.
    #[must_use]
    pub fn header(self, title: &str, close: Element) -> Element {
        let side = size::ICON_BUTTON.max(size::AMETHYST_TARGET);
        row()
            .align_items(Align::Center)
            .gap(space::S)
            .padding(space::S)
            .children(
                (self.width >= ratio::AMETHYST_CENTERED_HEADER * side)
                    .then(|| row().width(side).shrink(0.0)),
            )
            .child(
                text(title)
                    .style(self.display_type(
                        type_style::AMETHYST_TITLE,
                        type_style::AMETHYST_SECTION.size,
                    ))
                    .text_align(TextAlign::Center)
                    .color(color::AMETHYST_TEXT)
                    .fit(true)
                    .min_width(0.0)
                    .grow(1.0)
                    .basis(0.0),
            )
            .child(
                close
                    .width(side)
                    .height(side)
                    .shrink(0.0)
                    .surface(MenuSurface::Button)
                    .background(color::AMETHYST_FIELD)
                    .box_shadow(shadow::AMETHYST_FACE.to_vec())
                    .color(color::AMETHYST_HEADING),
            )
    }

    /// Only the body scrolls. Its padding leaves space for shadows and
    /// navigation rings inside the clip.
    #[must_use]
    pub fn assemble(self, header: Element, body: Element, footer: Option<Element>) -> Element {
        self.assemble_named("start", header, body, footer)
    }

    /// The menu card keeps the screen's own semantic name on other routes.
    #[must_use]
    pub fn assemble_named(
        self,
        name: &str,
        header: Element,
        body: Element,
        footer: Option<Element>,
    ) -> Element {
        fn has_popup(element: &Element) -> bool {
            element.style.surface == Some(MenuSurface::Popup)
                || element.children.iter().any(has_popup)
        }
        let bar = (!has_popup(&body)).then(scrollbar);
        let body = body
            .name(BODY)
            .children(bar)
            .scroll_fade(space::S)
            .overflow(Overflow::ScrollY)
            .min_height(0.0)
            .grow(1.0)
            .shrink(1.0)
            .basis(0.0);
        let panel = column()
            .name("menu")
            .width(self.width)
            .height(self.height)
            .shrink(0.0)
            .surface(MenuSurface::Panel)
            .radius(self.scale * size::AMETHYST_RADIUS)
            .background(color::AMETHYST_PANEL)
            .background_image(vec![gradient::AMETHYST_PANEL])
            .box_shadow(shadow::AMETHYST_PANEL.to_vec())
            .border((color::AMETHYST_SILVER, size::AMETHYST_HAIRLINE))
            .child(header.shrink(0.0))
            .child(body)
            .children(footer.map(|element| element.name(FOOTER).shrink(0.0)));
        let safe = self.window.safe_area;
        let mut root = column()
            .name(name)
            .background([0; 4])
            .border(([0; 4], 0.0))
            .align_items(Align::Center)
            .justify_content(Justify::Center)
            .child(panel);
        root.style.padding = [safe.top, safe.right, safe.bottom, safe.left];
        whole_window(self.window.size, root)
    }
}

/// Reserve the foot of an assembled card for a notice. The body can
/// shrink and scroll while the title and footer keep their touch targets.
pub fn append_notice(root: &mut Element, notice: Element) {
    fn panel(node: &mut Element) -> Option<&mut Element> {
        if node.style.surface == Some(MenuSurface::Panel) {
            return Some(node);
        }
        node.children.iter_mut().find_map(panel)
    }
    if let Some(card) = panel(root) {
        card.children.push(notice.shrink(0.0));
    }
}

/// The divider sits above the first action without consuming space in the
/// wordmark's line box. Its reflection never takes focus or a pointer hit.
fn divider(inset: f32, gap: f32) -> Element {
    let side = f32::from(icons::BUTTON_SIDE);
    let mut glint = Element::new(Role::Icon)
        .width(side)
        .height(side)
        .background_image(vec![gradient::AMETHYST_GLINT])
        .color(color::AMETHYST_TEXT)
        .passes(true);
    glint.shows = Some(Shown::Icon(icons::GLINT, icons::BUTTON_SIDE));
    row()
        .position(Position::Absolute)
        .inset([None, Some(inset), Some(gap), Some(inset)])
        .height(size::AMETHYST_HAIRLINE)
        .background_image(vec![gradient::AMETHYST_DIVIDER])
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .passes(true)
        .child(glint)
}

/// Use exactly the travel of the menu slider's larger thumb.
#[must_use]
pub fn level_at(x: f32, left: f32, width: f32) -> u8 {
    super::slider::level_with_thumb(x, left, width, size::AMETHYST_THUMB)
}

/// Layout places this last child in the right gutter of the viewport.
fn scrollbar() -> Element {
    let mut thumb = row()
        .position(Position::Absolute)
        .inset([Some(0.0), Some(0.0), None, None])
        .width(size::AMETHYST_RULE)
        .height(0.0)
        .passes(true)
        .radius(size::AMETHYST_RULE / 2.0)
        .background(color::AMETHYST_SILVER)
        .child(
            controls::chevron(false)
                .name("more below")
                .position(Position::Absolute),
        );
    thumb.role = kit_frame::frame::Role::Custom("scrollbar");
    thumb
}
