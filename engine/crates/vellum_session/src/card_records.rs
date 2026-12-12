//! The card store's records for the cards and tokens in a view. The session maps a
//! token's definition to the printing its maker links in the card store.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use vellum_card::{CardDef, FaceIx};
pub use vellum_card_records::{TokenMakers, add_printings, token_printing_key};
use vellum_card_store::{Record, STORE};
use vellum_engine::state::Object;
use vellum_engine::{CardTable, GameTable, Layout, Observation};
pub use vellum_protocol::card_records::*;

use crate::ipc::FixtureMessage;

#[derive(Clone, Default)]
struct EngineTokens {
    /// The registry order also gives name-only requests their fallback printing.
    makers: Vec<(&'static str, &'static str)>,
    /// Definitions are static and the game table preserves their identity when it creates
    /// or copies a token. Makers that share a definition share its first linked printing.
    keys: HashMap<usize, Box<str>>,
}

impl EngineTokens {
    fn new(cards: &CardTable) -> Self {
        let mut tokens = Self::default();
        for &card in cards.cards().iter().filter(|card| !card.tokens.is_empty()) {
            let maker = card.face_name(FaceIx::FRONT);
            let links = STORE
                .card(maker)
                .map(|record| record.tokens)
                .unwrap_or_default();
            for &token in card.tokens {
                tokens
                    .makers
                    .extend(token.face_ixs().map(|face| (token.face_name(face), maker)));
                if let Some(link) = links.iter().find(|link| link.name == token.name) {
                    tokens
                        .keys
                        .entry(std::ptr::from_ref(token).addr())
                        .or_insert_with(|| {
                            token_printing_key(&link.name, &link.scryfall_id).into_boxed_str()
                        });
                }
            }
        }
        tokens
    }

    fn makers(&self) -> TokenMakers<'_> {
        TokenMakers::new(&self.makers)
    }
}

fn engine_tokens(cards: &'static CardTable) -> Cow<'static, EngineTokens> {
    static ENGINE_TOKENS: OnceLock<(&'static CardTable, EngineTokens)> = OnceLock::new();
    let (kept, tokens) = ENGINE_TOKENS.get_or_init(|| (cards, EngineTokens::new(cards)));
    if std::ptr::eq(*kept, cards) {
        Cow::Borrowed(tokens)
    } else {
        Cow::Owned(EngineTokens::new(cards))
    }
}

/// The card-record key of the token or emblem printing linked by its maker.
pub fn token_record_key(cards: &'static CardTable, token: &'static CardDef) -> Option<Box<str>> {
    engine_tokens(cards)
        .keys
        .get(&std::ptr::from_ref(token).addr())
        .cloned()
}

/// A hidden object or face-down token gives the viewer no printing key.
pub(crate) fn shown_token_printing<L: Layout>(
    table: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    object: &Object<L>,
) -> Option<Box<str>> {
    if object.is_token() && !object.face().is_face_down() {
        token_record_key(table.cards(), table.def(obs.card(slot)?))
    } else {
        None
    }
}

/// The committed store's records for `request`'s names.
pub fn card_records(request: &CardRecordsRequest, cards: &'static CardTable) -> CardRecords {
    vellum_card_records::card_records(request, engine_tokens(cards).makers())
}

/// The committed store's records for every card or token name among `strings`, whatever else
/// they hold: a recorded fixture's, for every string its views and events show.
pub fn card_records_among<'a>(
    strings: impl IntoIterator<Item = &'a str>,
    cards: &'static CardTable,
) -> CardRecords {
    vellum_card_records::card_records_among(strings, engine_tokens(cards).makers())
}

/// A recorded fixture's [`crate::ipc::CARD_RECORDS`] response: the records of every card or
/// token name its views and events show, so its page draws every card with no server.
pub fn fixture_message(messages: &[FixtureMessage], cards: &'static CardTable) -> FixtureMessage {
    vellum_card_records::fixture_message(messages, engine_tokens(cards).makers())
}

/// The same printing the card records endpoint uses for the supplied name.
pub fn record(name: &str, is_token: bool, cards: &'static CardTable) -> Option<Record> {
    vellum_card_records::record(name, is_token, engine_tokens(cards).makers())
}
