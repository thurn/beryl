//! The manual table's token search (docs/manual-multiplayer.md, "Tokens"): Create token opens a
//! searchable list of tokens over the table. Before anything is typed it lists the deck's own
//! tokens; typing searches the card store's tokens by name, which the session answers
//! (`SessionCommand::CardSearch`, as the web's `card_search` does), and the deck's tokens that
//! match stay first. The last row opens the custom token form, which asks for a name, a type
//! line, colors, a power and toughness and a note. Return or a press makes the highlighted
//! token, and Shift makes it face down. This is the web's `TokenSearch` and `CustomToken`
//! (`ui/src/table/TokenSearch.tsx`), with the deck's tokens as its related tokens.

use crate::features::tokens::Message as TokensMessage;
use beryl_messages::Msg;
use beryl_protocol::PlayerView;
use beryl_protocol::ipc::decks::{CardSearchHit, CardSearchRequest, CardTokenLink};
use beryl_protocol::protocol::TableAction;
use beryl_protocol::protocol::table_action::Card;
use glam::Vec2;

use super::ask::parse;
use super::commands::Values;
use super::palette::list_row;
use game_table::words::Words;
use kit_base::data::flat::Palette as PaletteMetrics;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Anchor, Element, Overflow, column, row, text};
use kit_ui::input::Size;
use kit_ui::widgets::{Fields, button, field, primary};

/// The token search's field, by its name, which is also its placeholder.
#[must_use]
pub fn search_field(words: &Words) -> String {
    words.format(&Msg::table_tokens_search())
}

/// How many tokens a search asks the store for (`limit` in `TokenSearch`).
pub const LIMIT: usize = 36;

/// What the session asks the card store for a token search for `text` (`CardSearch`): its
/// tokens, as many as the web's token search asks for.
#[must_use]
pub fn request(text: String) -> CardSearchRequest {
    CardSearchRequest {
        text,
        tokens: true,
        limit: LIMIT,
    }
}

/// The open token search: the command that opened it (an index of `COMMANDS`), the last
/// answer of the store with the text it answered, the highlighted row and the query it was
/// chosen under.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenSearch {
    pub command: u16,
    /// Whether the token chosen is made face down, as Shift on the command that opened the
    /// search asks.
    pub face_down: bool,
    pub answer: Option<(String, Vec<CardSearchHit>)>,
    /// The last text the store was asked for, answered or not.
    pub asked: Option<String>,
    pub highlight: usize,
    pub query: String,
}

/// One row of the token search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A token of the deck or the store, with its group and what its card is.
    Token {
        token: CardTokenLink,
        group: Group,
        detail: Option<Detail>,
    },
    /// Make a token that is no card, named by the player.
    Custom,
}

/// The heading a token row stands under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// The deck's own tokens.
    Related,
    /// A token only the store has.
    Store,
}

impl Group {
    fn message(self) -> Msg {
        match self {
            Self::Related => Msg::table_tokens_related(),
            Self::Store => Msg::table_tokens_store(),
        }
    }
}

/// What a token's card is: its type line and, for a creature, its power and toughness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub types: String,
    pub stats: Option<(String, String)>,
}

impl Detail {
    /// The words a row shows after the token's name.
    fn text(&self, words: &Words) -> String {
        words.format(&match &self.stats {
            Some((power, toughness)) => Msg::table_tokens_detail_stats(
                self.types.as_str(),
                power.as_str(),
                toughness.as_str(),
            ),
            None => Msg::table_tokens_detail(self.types.as_str()),
        })
    }
}

impl Choice {
    /// What the row says.
    #[must_use]
    pub fn label(&self, words: &Words) -> String {
        match self {
            Self::Token { token, .. } => token.name.clone(),
            Self::Custom => words.format(&Msg::table_tokens_custom()),
        }
    }
}

impl TokenSearch {
    /// The token search opened by the command at `command` of `COMMANDS`, making its token
    /// face down if `face_down`.
    #[must_use]
    pub fn open(command: u16, face_down: bool) -> Self {
        Self {
            command,
            face_down,
            ..Self::default()
        }
    }

    /// The text the store should be searched for now, if any: `query` trimmed, unless it is
    /// empty or already asked for.
    #[must_use]
    pub fn wants(&self, query: &str) -> Option<String> {
        let text = query.trim();
        let asked = self.asked.as_deref() == Some(text);
        (!text.is_empty() && !asked).then(|| text.to_owned())
    }

    /// Whether the store's answer for `query` has not come yet.
    #[must_use]
    pub fn searching(&self, query: &str) -> bool {
        let text = query.trim();
        !text.is_empty() && self.answer.as_ref().is_none_or(|(asked, _)| asked != text)
    }

    /// Keeps `query` as what the field holds, starting the highlight again at the first row if
    /// it changed.
    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.highlight = 0;
        }
    }

    /// Moves the highlight one row down, or up if not `down`, going round at the ends.
    pub fn move_highlight(&mut self, down: bool, view: &PlayerView, words: &Words) {
        let count = self.choices(view, words).len();
        self.highlight = if down {
            (self.highlight + 1) % count
        } else {
            (self.highlight + count - 1) % count
        };
    }

    /// The rows for the query kept, at `view`: the deck's tokens whose name holds it, then the
    /// store's answer for it, each token once, then the custom token. Names are compared in
    /// the player's language's lower case.
    #[must_use]
    pub fn choices(&self, view: &PlayerView, words: &Words) -> Vec<Choice> {
        let text = words.lower(self.query.trim());
        let hits: &[CardSearchHit] = match &self.answer {
            Some((asked, hits)) if words.lower(asked) == text => hits,
            _ => &[],
        };
        let detail = |hit: &CardSearchHit| Detail {
            types: hit.type_line.clone(),
            stats: match (&hit.power, &hit.toughness) {
                (Some(power), Some(toughness)) => Some((power.clone(), toughness.clone())),
                _ => None,
            },
        };
        let mut choices: Vec<Choice> = Vec::new();
        let mut add = |token: CardTokenLink, group: Group, detail: Option<Detail>| {
            let seen = choices.iter().any(|choice| match choice {
                Choice::Token { token: other, .. } => other.scryfall_id == token.scryfall_id,
                Choice::Custom => false,
            });
            if !seen {
                choices.push(Choice::Token {
                    token,
                    group,
                    detail,
                });
            }
        };
        let deck = view.table.iter().flat_map(|table| &table.deck_tokens);
        for token in deck.filter(|token| words.lower(&token.name).contains(&text)) {
            let hit = hits.iter().find(|hit| hit.scryfall_id == token.scryfall_id);
            add(token.clone(), Group::Related, hit.map(detail));
        }
        for hit in hits {
            let token = CardTokenLink {
                name: hit.name.clone(),
                scryfall_id: hit.scryfall_id.clone(),
            };
            add(token, Group::Store, Some(detail(hit)));
        }
        choices.push(Choice::Custom);
        choices
    }
}

/// The token search as it stands over a window of `window`'s size, where the command list
/// stands: the field, the rows under their groups' headings with the highlighted one drawn as
/// a menu's active row, and a notice when a search found nothing.
#[must_use]
pub fn panel(
    search: &TokenSearch,
    view: &PlayerView,
    fields: &Fields,
    window: Size,
    metrics: PaletteMetrics,
    words: &Words,
) -> Element {
    let field_name = search_field(words);
    let mut state = fields.get(&field_name);
    field_name.clone_into(&mut state.placeholder);
    let choices = search.choices(view, words);
    let mut rows: Vec<Element> = Vec::new();
    let mut group: Option<Option<Group>> = None;
    for (at, choice) in choices.iter().enumerate() {
        let (heading, detail) = match choice {
            Choice::Token { group, detail, .. } => (
                Some(*group),
                detail.as_ref().map(|detail| detail.text(words)),
            ),
            Choice::Custom => (None, None),
        };
        if group != Some(heading) {
            group = Some(heading);
            if let Some(heading) = heading {
                rows.push(
                    text(&words.format(&heading.message()))
                        .style(type_style::MENU_HINT)
                        .color(color::TEXT_FAINT),
                );
            }
        }
        let at_u16 = u16::try_from(at).unwrap_or(u16::MAX);
        rows.push(list_row(
            &choice.label(words),
            (detail.as_deref(), None),
            at == search.highlight,
            TokensMessage::Choose(at_u16),
        ));
    }
    let text_typed = search.query.trim();
    let searching = search.searching(&search.query);
    if !text_typed.is_empty() && !searching && choices.len() == 1 {
        rows.insert(
            0,
            text(&words.format(&Msg::table_tokens_none())).color(color::TEXT_DIM),
        );
    }
    let mut list = column()
        .name("Tokens")
        .gap(size::MENU_ROW_GAP)
        .overflow(Overflow::Scroll)
        .max_height(metrics.height)
        .children(rows);
    list.role = Role::List;
    let mut panel = column()
        .name("Token search")
        .holds_focus()
        .width(metrics.width)
        .gap(space::M)
        .padding(size::MENU_PADDING)
        .background(color::SURFACE)
        .border((color::METAL, size::MENU_BORDER))
        .radius(size::MENU_RADIUS)
        .child(field(&field_name, &state))
        .child(list);
    let top = metrics.top;
    panel.anchor = Some(Anchor::Point(
        Vec2::new(window.width / 2.0, top),
        Vec2::new(0.5, 0.0),
    ));
    panel
}

/// A token the player chose, as the table makes it: its card (a token of the store, or a custom
/// token the player described) and its note, if any (the web's `TokenChoice` in
/// `ui/src/table/cardState.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TokenChoice {
    pub card: Card,
    pub note: Option<String>,
}

impl TokenChoice {
    /// The token `action` makes, if it is a token action.
    #[must_use]
    pub fn of(action: &TableAction) -> Option<Self> {
        let TableAction::Token { card, note, .. } = action else {
            return None;
        };
        Some(Self {
            card: card.clone(),
            note: note.clone(),
        })
    }

    /// The values a token command fills its template with to make this token, face down if
    /// `face_down` (`commands::actions_with`).
    #[must_use]
    pub fn values(&self, face_down: bool) -> Values {
        let mut values = Values::new();
        values.insert("card", serde_json::json!(self.card));
        values.insert("text", self.note.clone().into());
        values.insert("face_down", face_down.into());
        values
    }
}

/// The message that names a color of a custom token.
pub type ColorName = fn() -> Msg;

/// The colors a custom token may have, by the letter the table takes and the word the form
/// shows (`colors` in TokenSearch.tsx).
pub const COLORS: [(&str, ColorName); 5] = [
    ("W", Msg::table_color_white),
    ("U", Msg::table_color_blue),
    ("B", Msg::table_color_black),
    ("R", Msg::table_color_red),
    ("G", Msg::table_color_green),
];

/// A field of the custom token form. Its label is also its name in `Fields`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomField {
    Name,
    Types,
    Power,
    Toughness,
    Note,
}

impl CustomField {
    /// Every field of the custom token form, in the order it shows them.
    pub const ALL: [Self; 5] = [
        Self::Name,
        Self::Types,
        Self::Power,
        Self::Toughness,
        Self::Note,
    ];

    /// The field's label, which is also its name in `Fields`.
    #[must_use]
    pub fn label(self, words: &Words) -> String {
        words.format(&match self {
            Self::Name => Msg::table_tokens_name(),
            Self::Types => Msg::table_tokens_types(),
            Self::Power => Msg::table_tokens_power(),
            Self::Toughness => Msg::table_tokens_toughness(),
            Self::Note => Msg::table_tokens_note(),
        })
    }
}

/// The open custom token form: the token search's command (an index of `COMMANDS`), whether
/// the token is made face down, and which of `COLORS` are on. What its fields hold is kept in
/// `Fields`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomToken {
    pub command: u16,
    pub face_down: bool,
    pub colors: [bool; COLORS.len()],
}

impl CustomToken {
    /// The form for the token search's command at `command`, made face down if `face_down`,
    /// with no color on.
    #[must_use]
    pub fn open(command: u16, face_down: bool) -> Self {
        Self {
            command,
            face_down,
            colors: [false; COLORS.len()],
        }
    }

    /// The token the form describes with what `fields` hold, or `None` while it has no name or
    /// a power or toughness that is no number within the table's bounds. Power and toughness
    /// left both empty make a token with neither.
    #[must_use]
    pub fn choice(&self, fields: &Fields, words: &Words) -> Option<TokenChoice> {
        let text = |field: CustomField| fields.get(&field.label(words)).text.trim().to_owned();
        let name = text(CustomField::Name);
        if name.is_empty() {
            return None;
        }
        let (power, toughness) = (text(CustomField::Power), text(CustomField::Toughness));
        let stat =
            |entry: &str| parse(entry, None).and_then(|(value, _)| i32::try_from(value).ok());
        let stats = if power.is_empty() && toughness.is_empty() {
            None
        } else {
            Some((stat(&power)?, stat(&toughness)?))
        };
        let colors = (COLORS.iter().zip(self.colors))
            .filter(|(_, on)| *on)
            .map(|((code, _), _)| (*code).to_owned())
            .collect();
        let note = text(CustomField::Note);
        Some(TokenChoice {
            card: Card::Custom {
                name,
                types: text(CustomField::Types),
                colors,
                stats,
            },
            note: (!note.is_empty()).then_some(note),
        })
    }
}

/// The custom token form where the token search stands over a window of `window`'s size: its
/// heading, the name, the type line, a switch for each color, power and toughness side by
/// side, the note, and Cancel and Create token, which is enabled once the form describes a
/// token (`CustomToken::choice`).
#[must_use]
pub fn custom_panel(
    form: &CustomToken,
    fields: &Fields,
    window: Size,
    metrics: PaletteMetrics,
    words: &Words,
) -> Element {
    let input = |kind: CustomField| {
        let name = kind.label(words);
        column()
            .gap(space::S)
            .child(
                text(&name)
                    .style(type_style::MENU_HINT)
                    .color(color::TEXT_DIM),
            )
            .child(field(&name, &fields.get(&name)))
    };
    let colors = (COLORS.iter().zip(form.colors).enumerate()).map(|(at, ((_, word), on))| {
        let word = words.format(&word());
        let mut toggle = button(&word).name(&word).selected(on);
        toggle.role = Role::Toggle;
        let at = u8::try_from(at).unwrap_or(u8::MAX);
        toggle.on_press(TokensMessage::Color(at))
    });
    let stats = row()
        .name("stats")
        .gap(space::M)
        .child(input(CustomField::Power).grow(1.0))
        .child(input(CustomField::Toughness).grow(1.0));
    let footer = row()
        .name("footer")
        .gap(space::M)
        .justify_content(kit_ui::element::Justify::End)
        .child(
            button(&words.format(&Msg::table_cancel()))
                .name("close")
                .on_press(TokensMessage::Close),
        )
        .child(
            primary(&words.format(&Msg::table_tokens_create()))
                .name("confirm")
                .enabled(form.choice(fields, words).is_some())
                .on_press(TokensMessage::Create),
        );
    let heading = words.format(&Msg::table_tokens_custom());
    let mut panel = column()
        .name(&heading)
        .width(metrics.width)
        .gap(space::M)
        .padding(size::MENU_PADDING)
        .background(color::SURFACE)
        .border((color::METAL, size::MENU_BORDER))
        .radius(size::MENU_RADIUS)
        .child(text(&heading).style(type_style::MENU))
        .child(input(CustomField::Name))
        .child(input(CustomField::Types))
        .child(
            row()
                .name("Colors")
                .gap(space::S)
                .wrap(true)
                .align_items(Align::Center)
                .children(colors),
        )
        .child(stats)
        .child(input(CustomField::Note))
        .child(footer);
    let top = metrics.top;
    panel.anchor = Some(Anchor::Point(
        Vec2::new(window.width / 2.0, top),
        Vec2::new(0.5, 0.0),
    ));
    panel
}
