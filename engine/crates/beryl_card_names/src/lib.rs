//! Every card name as a constant, so that a misspelled card is a compile error, and the
//! decklists, which are only names.
//!
//! Code that names cards, such as the search's heuristics, depends on this crate rather than
//! on `beryl_cards`, the registry over every card file. Cargo recompiles every crate that
//! depends on a changed crate, so a crate that depended on `beryl_cards` for its names
//! recompiled after an edit to any card file. This crate's only input is the card store.

mod families;

/// A constant for each card of the card store, by its own name: `names::COUNTERSPELL` is
/// `"Counterspell"` (`beryl_card_build`'s `names_source`). A name two cards would spell as one
/// constant has none.
pub mod names {
    include!(concat!(env!("OUT_DIR"), "/names.rs"));
}

/// Decklists.
pub mod decks {
    use crate::names;

    /// The deck a game starts with when its request names none, as owned name strings. Callers
    /// outside the card crates use this instead of naming a deck.
    #[must_use]
    pub fn default_deck() -> Vec<(u8, String)> {
        WU_CONTROL
            .iter()
            .map(|&(count, name)| (count, name.to_owned()))
            .collect()
    }

    /// A deck a game may be started with, by the key a start request or a fixture names it with
    /// ([`named`]).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NamedDeck {
        /// The decklist: each player's own in a constructed game, the one both draw from in a
        /// shared-deck game.
        pub list: &'static [(u8, &'static str)],
        /// Whether both players share the list as one library and one graveyard
        /// (`Format::SHARED_DECK`), rather than each playing a copy of it.
        pub shared: bool,
    }

    /// The deck the key `key` names: `wu-control` (each player plays [`WU_CONTROL`]) or
    /// `forgetful-fish` (both players share [`FORGETFUL_FISH`]).
    #[must_use]
    pub fn named(key: &str) -> Option<NamedDeck> {
        match key {
            "wu-control" => Some(NamedDeck {
                list: WU_CONTROL,
                shared: false,
            }),
            "forgetful-fish" => Some(NamedDeck {
                list: FORGETFUL_FISH,
                shared: true,
            }),
            _ => None,
        }
    }

    /// The 40-card main deck of `docs/sample-decks/2025-11-18-17lands-cb8d5d5f-wu-control.txt`, the
    /// Milestone 1 mirror: a mythic drafter's deck from an Arena run of 2025-10-30.
    pub const WU_CONTROL: &[(u8, &str)] = &[
        (1, names::JACE_VRYNS_PRODIGY),
        (1, names::SNAPCASTER_MAGE),
        (1, names::TRINKET_MAGE),
        (1, names::ABHORRENT_OCULUS),
        (1, names::BEZA_THE_BOUNDING_SPRING),
        (1, names::SUBTLETY),
        (1, names::COUNTERSPELL),
        (1, names::NO_MORE_LIES),
        (1, names::REPRIEVE),
        (1, names::OUST),
        (1, names::THIRST_FOR_DISCOVERY),
        (1, names::STOCK_UP),
        (1, names::DAMN),
        (1, names::WINDS_OF_ABANDON),
        (1, names::FRACTURED_IDENTITY),
        (1, names::TEFERI_TIME_RAVELER),
        (1, names::THE_WANDERING_EMPEROR),
        (1, names::JACE_WIELDER_OF_MYSTERIES),
        (1, names::JACE_THE_MIND_SCULPTOR),
        (1, names::TEFERI_HERO_OF_DOMINARIA),
        (1, names::MANA_CRYPT),
        (1, names::PORTABLE_HOLE),
        (1, names::CURRENCY_CONVERTER),
        (1, names::STAFF_OF_THE_STORYTELLER),
        (1, names::TUNDRA),
        (1, names::SEACHROME_COAST),
        (1, names::FLOODFARM_VERGE),
        (1, names::SPARAS_HEADQUARTERS),
        (6, names::PLAINS),
        (6, names::ISLAND),
    ];

    /// The 40-card main deck of `docs/sample-decks/2026-10-17-PrinceJools-wu-control.txt`, the
    /// MTGO deck that was the mirror before. It plays implemented cards the mirror
    /// lacks, which UI fixtures reach in play.
    pub const VINTAGE_WU_CONTROL: &[(u8, &str)] = &[
        (1, names::MANA_TITHE),
        (1, names::SWIFT_RECONFIGURATION),
        (1, names::OUST),
        (1, names::THUNDERTRAP_TRAINER),
        (1, names::JACE_VRYNS_PRODIGY),
        (1, names::THIEVING_SKYDIVER),
        (1, names::MALCOLM_ALLURING_SCOUNDREL),
        (1, names::OVERLORD_OF_THE_MISTMOORS),
        (1, names::ELITE_SPELLBINDER),
        (1, names::TEFERI_TIME_RAVELER),
        (1, names::AANGS_ICEBERG),
        (1, names::ADELINE_RESPLENDENT_CATHAR),
        (1, names::THE_WANDERING_EMPEROR),
        (1, names::JACE_THE_MIND_SCULPTOR),
        (1, names::SPHINX_OF_FALSE_CONCLUSIONS),
        (1, names::TIME_SPIRAL),
        (1, names::STRIP_MINE),
        (1, names::MANA_CRYPT),
        (1, names::SEACHROME_COAST),
        (1, names::SPARAS_HEADQUARTERS),
        (1, names::TUNDRA),
        (7, names::PLAINS),
        (6, names::ISLAND),
        (1, names::STAFF_OF_THE_STORYTELLER),
        (1, names::GET_LOST),
        (1, names::NO_MORE_LIES),
        (1, names::MANA_DRAIN),
        (1, names::SINK_INTO_STUPOR),
        (1, names::TIMETWISTER),
    ];

    /// The 80-card shared library of the Secret Lair Dandân deck ("From the Chaos Vault: Secret
    /// Lair Dandân Decklist", magic.wizards.com, 2026-03-15), which both players draw from in
    /// the shared-deck format (`Format::SHARED_DECK`). Deck key `forgetful-fish`.
    pub const FORGETFUL_FISH: &[(u8, &str)] = &[
        (10, names::DANDAN),
        (20, names::ISLAND),
        (8, names::MEMORY_LAPSE),
        (4, names::ACCUMULATED_KNOWLEDGE),
        (2, names::MAGICAL_HACK),
        (2, names::MYSTIC_SANCTUARY),
        (2, names::BRAINSTORM),
        (2, names::CAPTURE_OF_JINGZHOU),
        (2, names::CHART_A_COURSE),
        (2, names::CONTROL_MAGIC),
        (2, names::CRYSTAL_SPRAY),
        (2, names::DAYS_UNDOING),
        (2, names::MENTAL_NOTE),
        (2, names::METAMORPHOSE),
        (2, names::PREDICT),
        (2, names::TELLING_TIME),
        (2, names::UNSUBSTANTIATE),
        (2, names::HALIMAR_DEPTHS),
        (2, names::HAUNTED_FENGRAF),
        (2, names::LONELY_SANDBAR),
        (2, names::REMOTE_ISLE),
        (2, names::THE_SURGICAL_BAY),
        (2, names::SVYELUNITE_TEMPLE),
    ];

    pub use crate::families::KEYSTONE_FAMILIES;
}
