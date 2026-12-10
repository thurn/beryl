//! Every card name as a constant, so that a misspelled card is a compile error, and the
//! decklists, which are only names.
//!
//! Code that names cards, such as the search's heuristics, depends on this crate rather than
//! on `vellum_cards`, the registry over every card file. Cargo recompiles every crate that
//! depends on a changed crate, so a crate that depended on `vellum_cards` for its names
//! recompiled after an edit to any card file. This crate's only input is the card store.

mod commander;
mod commander_decks;
mod families;

/// A constant for each card of the card store, by its own name: `names::COUNTERSPELL` is
/// `"Counterspell"` (`vellum_card_build`'s `names_source`). A name two cards would spell as one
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
        /// The sideboard each player starts with.
        pub sideboard: &'static [(u8, &'static str)],
        /// The commander that leads the deck in a Commander game (`Format::COMMANDER`), which is
        /// no card of `list`; `None` for a deck of another format.
        pub commander: Option<&'static str>,
    }

    /// Looks up a deck by its start request key.
    #[must_use]
    pub fn named(key: &str) -> Option<NamedDeck> {
        match key {
            "wu-control" => Some(NamedDeck {
                list: WU_CONTROL,
                shared: false,
                sideboard: &[],
                commander: None,
            }),
            "dimir-hogaak" => Some(NamedDeck {
                list: DIMIR_HOGAAK,
                shared: false,
                sideboard: DIMIR_HOGAAK_SIDEBOARD,
                commander: None,
            }),
            "legacy-omni-aluren" => Some(NamedDeck {
                list: LEGACY_OMNI_ALUREN,
                shared: false,
                sideboard: LEGACY_OMNI_ALUREN_SIDEBOARD,
                commander: None,
            }),
            "legacy-jeskai-control" => Some(NamedDeck {
                list: LEGACY_JESKAI_CONTROL,
                shared: false,
                sideboard: LEGACY_JESKAI_CONTROL_SIDEBOARD,
                commander: None,
            }),
            "legacy-deadguy-ale" => Some(NamedDeck {
                list: DEADGUY_ALE,
                shared: false,
                sideboard: DEADGUY_ALE_SIDEBOARD,
                commander: None,
            }),
            "legacy-eldrazi-aggro" => Some(NamedDeck {
                list: ELDRAZI_AGGRO,
                shared: false,
                sideboard: ELDRAZI_AGGRO_SIDEBOARD,
                commander: None,
            }),
            "legacy-lands" => Some(NamedDeck {
                list: LEGACY_LANDS,
                shared: false,
                sideboard: LEGACY_LANDS_SIDEBOARD,
                commander: None,
            }),
            "legacy-badgermole-elves" => Some(NamedDeck {
                list: LEGACY_BADGERMOLE_ELVES,
                shared: false,
                sideboard: LEGACY_BADGERMOLE_ELVES_SIDEBOARD,
                commander: None,
            }),
            "legacy-doomsday" => Some(NamedDeck {
                list: LEGACY_DOOMSDAY,
                shared: false,
                sideboard: LEGACY_DOOMSDAY_SIDEBOARD,
                commander: None,
            }),
            "forgetful-fish" => Some(NamedDeck {
                list: FORGETFUL_FISH,
                shared: true,
                sideboard: &[],
                commander: None,
            }),
            "commander-adeline" => Some(NamedDeck {
                list: COMMANDER_ADELINE,
                shared: false,
                sideboard: &[],
                commander: Some(names::ADELINE_RESPLENDENT_CATHAR),
            }),
            "commander-urza" => Some(NamedDeck {
                list: COMMANDER_URZA,
                shared: false,
                sideboard: &[],
                commander: Some(names::URZA_LORD_HIGH_ARTIFICER),
            }),
            "commander-reki" => Some(NamedDeck {
                list: COMMANDER_REKI,
                shared: false,
                sideboard: &[],
                commander: Some(names::REKI_THE_HISTORY_OF_KAMIGAWA),
            }),
            "commander-griselbrand" => Some(NamedDeck {
                list: COMMANDER_GRISELBRAND,
                shared: false,
                sideboard: &[],
                commander: Some(names::GRISELBRAND),
            }),
            _ => None,
        }
    }

    /// The constructed decks that tests, the champion and count gates and the AI tools play, by
    /// the keys [`named`] knows them by. It grows as decks are added; nothing may assume its
    /// length.
    pub const TEST_DECKS: &[&str] = &[
        "dimir-hogaak",
        "legacy-omni-aluren",
        "legacy-jeskai-control",
        "legacy-deadguy-ale",
        "legacy-eldrazi-aggro",
        "legacy-lands",
        "legacy-badgermole-elves",
        "legacy-doomsday",
    ];

    /// The key of the deck of [`TEST_DECKS`] at `index`, wrapping around the list.
    fn test_key_at(index: u64) -> &'static str {
        let len = TEST_DECKS.len() as u64;
        TEST_DECKS[usize::try_from(index % len).expect("an index into TEST_DECKS")]
    }

    /// The test deck game `seed` plays: `TEST_DECKS[seed % len]`, looked up with [`named`].
    #[must_use]
    pub fn test_deck(seed: u64) -> NamedDeck {
        named(test_key_at(seed)).expect("every key of TEST_DECKS is a deck")
    }

    /// The keys of the two decks game `seed` plays: walks every ordered pair of `TEST_DECKS`
    /// (mirrors included) as `seed` increases, so consecutive seeds cover every pairing and
    /// both seat orders. With `n` decks, seed `s` pairs deck `(s / n) % n` with deck `s % n`.
    #[must_use]
    pub fn test_pairing_keys(seed: u64) -> [&'static str; 2] {
        let len = TEST_DECKS.len() as u64;
        [test_key_at(seed / len), test_key_at(seed)]
    }

    /// The two decks game `seed` plays ([`test_pairing_keys`]), looked up with [`named`].
    #[must_use]
    pub fn test_pairing(seed: u64) -> [NamedDeck; 2] {
        test_pairing_keys(seed).map(|key| named(key).expect("every key of TEST_DECKS is a deck"))
    }

    /// A deck's list as owned strings, for `StartGame::decks`.
    #[must_use]
    pub fn owned(list: &[(u8, &str)]) -> Vec<(u8, String)> {
        list.iter()
            .map(|&(count, name)| (count, name.to_owned()))
            .collect()
    }

    /// Mm17’s first-place Legacy main deck from Eternal Weekend 2026 Europe.
    pub const DIMIR_HOGAAK: &[(u8, &str)] = &[
        (4, names::DARK_MATTER_MANIPULATOR),
        (4, names::HOGAAK_ARISEN_NECROPOLIS),
        (4, names::MOONSHADOW),
        (4, names::STITCHERS_SUPPLIER),
        (3, names::MOCKINGBIRD),
        (3, names::ORCISH_BOWMASTERS),
        (1, names::BRAZEN_BORROWER),
        (4, names::BRAINSTORM),
        (4, names::DAZE),
        (4, names::FORCE_OF_WILL),
        (2, names::PONDER),
        (2, names::THOUGHTSEIZE),
        (2, names::KAITO_BANE_OF_NIGHTMARES),
        (1, names::DRYAD_ARBOR),
        (4, names::MISTY_RAINFOREST),
        (4, names::UNDERGROUND_SEA),
        (4, names::VERDANT_CATACOMBS),
        (4, names::WASTELAND),
        (1, names::SWAMP),
        (1, names::UNDERCITY_SEWERS),
    ];

    /// The sideboard for [`DIMIR_HOGAAK`].
    pub const DIMIR_HOGAAK_SIDEBOARD: &[(u8, &str)] = &[
        (1, names::ORCISH_BOWMASTERS),
        (1, names::BRAZEN_BORROWER),
        (1, names::THOUGHTSEIZE),
        (1, names::KAITO_BANE_OF_NIGHTMARES),
        (4, names::FATAL_PUSH),
        (3, names::DAUTHI_VOIDWALKER),
        (1, names::CONSIGN_TO_MEMORY),
        (1, names::FORCE_OF_NEGATION),
        (1, names::KARAKAS),
        (1, names::SNUFF_OUT),
    ];

    /// Filippo Chiappini’s Legacy main deck from Eternal Weekend 2026 Europe.
    pub const LEGACY_OMNI_ALUREN: &[(u8, &str)] = &[
        (4, names::ACERERAK_THE_ARCHLICH),
        (4, names::ATRAXA_GRAND_UNIFIER),
        (4, names::LOTUS_PETAL),
        (4, names::BRAINSTORM),
        (4, names::FORCE_OF_WILL),
        (2, names::VEIL_OF_SUMMER),
        (4, names::PONDER),
        (4, names::SHOW_AND_TELL),
        (4, names::STOCK_UP),
        (4, names::ALUREN),
        (2, names::OMNISCIENCE),
        (4, names::ANCIENT_TOMB),
        (4, names::MISTY_RAINFOREST),
        (3, names::POLLUTED_DELTA),
        (3, names::TROPICAL_ISLAND),
        (2, names::HEDGE_MAZE),
        (1, names::BAYOU),
        (1, names::BOSEIJU_WHO_ENDURES),
        (1, names::CITY_OF_TRAITORS),
        (1, names::ISLAND),
    ];

    /// The sideboard for [`LEGACY_OMNI_ALUREN`].
    pub const LEGACY_OMNI_ALUREN_SIDEBOARD: &[(u8, &str)] = &[
        (2, names::VEIL_OF_SUMMER),
        (1, names::BOSEIJU_WHO_ENDURES),
        (4, names::CARPET_OF_FLOWERS),
        (3, names::CONSIGN_TO_MEMORY),
        (1, names::DISMEMBER),
        (1, names::FORCE_OF_NEGATION),
        (1, names::FORCE_OF_VIGOR),
        (1, names::FOREST),
        (1, names::HYDROBLAST),
    ];

    /// Tiamaygames's Legacy main deck from Eternal Weekend Lucca 2026.
    pub const LEGACY_JESKAI_CONTROL: &[(u8, &str)] = &[
        (1, names::TEFERI_TIME_RAVELER),
        (2, names::PRISMATIC_ENDING),
        (2, names::WRATH_OF_THE_SKIES),
        (2, names::FLOW_STATE),
        (2, names::FORCE_OF_NEGATION),
        (2, names::FORTH_EORLINGAS),
        (4, names::BRAINSTORM),
        (4, names::FLAME_OF_ANOR),
        (4, names::FORCE_OF_WILL),
        (4, names::SWORDS_TO_PLOWSHARES),
        (4, names::PONDER),
        (1, names::MAGUS_OF_THE_MOON),
        (4, names::THUNDERTRAP_TRAINER),
        (4, names::TAMIYO_INQUISITIVE_STUDENT),
        (1, names::KARAKAS),
        (1, names::MOUNTAIN),
        (1, names::PLATEAU),
        (1, names::TUNDRA),
        (1, names::VOLCANIC_ISLAND),
        (2, names::PLAINS),
        (2, names::SCALDING_TARN),
        (3, names::FLOODED_STRAND),
        (4, names::ISLAND),
        (4, names::PRISMATIC_VISTA),
    ];

    /// The sideboard for [`LEGACY_JESKAI_CONTROL`].
    pub const LEGACY_JESKAI_CONTROL_SIDEBOARD: &[(u8, &str)] = &[
        (1, names::RED_ELEMENTAL_BLAST),
        (2, names::CONSIGN_TO_MEMORY),
        (2, names::FLUSTERSTORM),
        (2, names::PYROBLAST),
        (2, names::REST_IN_PEACE),
        (1, names::CELESTIAL_PURGE),
        (1, names::FIRE_MAGIC),
        (1, names::HYDROBLAST),
        (1, names::LAVINIA_AZORIUS_RENEGADE),
        (1, names::WRATH_OF_THE_SKIES),
        (1, names::MAGUS_OF_THE_MOON),
    ];

    /// Lemure90’s Legacy main deck (3-4) from Eternal Weekend Lucca 2026, the BW Energy deck
    /// Deadguy Ale.
    pub const DEADGUY_ALE: &[(u8, &str)] = &[
        (4, names::STAFF_OF_THE_STORYTELLER),
        (4, names::SWORDS_TO_PLOWSHARES),
        (4, names::CABAL_THERAPY),
        (4, names::THOUGHTSEIZE),
        (2, names::OVERLORD_OF_THE_BALEMURK),
        (2, names::PHELIA_EXUBERANT_SHEPHERD),
        (3, names::SOLITUDE),
        (4, names::GUIDE_OF_SOULS),
        (4, names::OCELOT_PRIDE),
        (4, names::ORCISH_BOWMASTERS),
        (4, names::AJANI_NACATL_PARIAH),
        (1, names::SWAMP),
        (1, names::SHADOWY_BACKSTREET),
        (1, names::BLOODSTAINED_MIRE),
        (2, names::ARID_MESA),
        (2, names::KARAKAS),
        (2, names::PLAINS),
        (4, names::MARSH_FLATS),
        (4, names::SCRUBLAND),
        (4, names::WASTELAND),
    ];

    /// The sideboard for [`DEADGUY_ALE`].
    pub const DEADGUY_ALE_SIDEBOARD: &[(u8, &str)] = &[
        (1, names::DAMPING_SPHERE),
        (4, names::DISRUPTOR_FLUTE),
        (4, names::LEYLINE_OF_THE_VOID),
        (3, names::DEAFENING_SILENCE),
        (3, names::WRATH_OF_THE_SKIES),
    ];

    /// Erik34’s Legacy main deck from Eternal Weekend 2026 Europe.
    pub const ELDRAZI_AGGRO: &[(u8, &str)] = &[
        (3, names::ABUNDANT_COUNTRYSIDE),
        (4, names::ANCIENT_TOMB),
        (4, names::CAVERN_OF_SOULS),
        (1, names::CITY_OF_TRAITORS),
        (4, names::ELDRAZI_TEMPLE),
        (3, names::EYE_OF_UGIN),
        (1, names::SNOW_COVERED_MOUNTAIN),
        (4, names::WASTELAND),
        (4, names::ELDRAZI_LINEBREAKER),
        (2, names::ELDRAZI_OBLIGATOR),
        (4, names::GLARING_FLESHRAKER),
        (3, names::IT_THAT_HERALDS_THE_END),
        (4, names::REALITY_SMASHER),
        (4, names::THOUGHT_KNOT_SEER),
        (3, names::WASTESCAPE_BATTLEMAGE),
        (4, names::KOZILEKS_COMMAND),
        (4, names::CHALICE_OF_THE_VOID),
        (4, names::LOTUS_PETAL),
    ];

    /// The sideboard for [`ELDRAZI_AGGRO`].
    pub const ELDRAZI_AGGRO_SIDEBOARD: &[(u8, &str)] = &[
        (2, names::DISMEMBER),
        (2, names::DISRUPTOR_FLUTE),
        (2, names::ELDRAZI_CONFLUENCE),
        (1, names::KARAKAS),
        (4, names::LEYLINE_OF_THE_VOID),
        (1, names::NULL_ROD),
        (2, names::WARPING_WAIL),
        (1, names::WASTESCAPE_BATTLEMAGE),
    ];

    /// Vadbs's Legacy Lands main deck from Eternal Weekend 2026 Europe (`MTGTop8` #920915).
    pub const LEGACY_LANDS: &[(u8, &str)] = &[
        (4, names::URZAS_SAGA),
        (4, names::WASTELAND),
        (4, names::YAVIMAYA_CRADLE_OF_GROWTH),
        (1, names::EXPEDITION_MAP),
        (1, names::PITHING_NEEDLE),
        (1, names::SKATEBOARD),
        (2, names::DISRUPTOR_FLUTE),
        (3, names::MALEVOLENT_RUMBLE),
        (4, names::MOX_DIAMOND),
        (4, names::CROP_ROTATION),
        (4, names::LIFE_FROM_THE_LOAM),
        (4, names::EXPLORATION),
        (2, names::ICETILL_EXPLORER),
        (3, names::ELVISH_RECLAIMER),
        (1, names::BOJUKA_BOG),
        (1, names::ANCIENT_TOMB),
        (1, names::FOREST),
        (1, names::GHOST_QUARTER),
        (1, names::GLACIAL_CHASM),
        (1, names::KARAKAS),
        (1, names::THE_TABERNACLE_AT_PENDRELL_VALE),
        (1, names::TALON_GATES_OF_MADARA),
        (1, names::MAZE_OF_ITH),
        (2, names::TAIGA),
        (3, names::THESPIANS_STAGE),
        (3, names::DARK_DEPTHS),
        (3, names::BOSEIJU_WHO_ENDURES),
    ];

    /// The sideboard for [`LEGACY_LANDS`].
    pub const LEGACY_LANDS_SIDEBOARD: &[(u8, &str)] = &[
        (1, names::GRAFDIGGERS_CAGE),
        (3, names::RED_ELEMENTAL_BLAST),
        (3, names::FORCE_OF_VIGOR),
        (3, names::ENDURANCE),
        (3, names::DISMEMBER),
        (2, names::DISRUPTOR_FLUTE),
    ];

    /// Roberto Maria Bia's Legacy main deck from Eternal Weekend 2026 Europe (`MTGTop8` #920873).
    pub const LEGACY_BADGERMOLE_ELVES: &[(u8, &str)] = &[
        (4, names::BADGERMOLE_CUB),
        (4, names::QUIRION_RANGER),
        (4, names::WIREWOOD_SYMBIOTE),
        (3, names::ALLOSAURUS_SHEPHERD),
        (3, names::FORMIDABLE_SPEAKER),
        (2, names::ELVISH_MYSTIC),
        (2, names::FYNDHORN_ELVES),
        (2, names::LLANOWAR_ELVES),
        (1, names::ATRAXA_GRAND_UNIFIER),
        (1, names::COLLECTOR_OUPHE),
        (1, names::CRATERHOOF_BEHEMOTH),
        (1, names::ELVISH_VISIONARY),
        (1, names::TEMUR_SABERTOOTH),
        (1, names::VIBRANCE),
        (3, names::ONCE_UPON_A_TIME),
        (4, names::GREEN_SUNS_ZENITH),
        (4, names::NATURAL_ORDER),
        (2, names::DRYAD_ARBOR),
        (4, names::GAEAS_CRADLE),
        (2, names::BAYOU),
        (2, names::BOSEIJU_WHO_ENDURES),
        (2, names::FOREST),
        (2, names::MISTY_RAINFOREST),
        (2, names::WINDSWEPT_HEATH),
        (2, names::WOODED_FOOTHILLS),
        (1, names::VERDANT_CATACOMBS),
    ];

    /// The sideboard for [`LEGACY_BADGERMOLE_ELVES`].
    pub const LEGACY_BADGERMOLE_ELVES_SIDEBOARD: &[(u8, &str)] = &[
        (4, names::LEYLINE_OF_THE_VOID),
        (3, names::SNUFF_OUT),
        (3, names::THOUGHTSEIZE),
        (2, names::FORCE_OF_VIGOR),
        (1, names::ALPHA_DEATHCLAW),
        (1, names::GRIST_THE_HUNGER_TIDE),
        (1, names::RECLAMATION_SAGE),
    ];

    /// Hans Jacob Goddik's second-place Doomsday main deck from Eternal Weekend 2026 Europe
    /// (`MTGTop8` #920864).
    pub const LEGACY_DOOMSDAY: &[(u8, &str)] = &[
        (3, names::STREET_WRAITH),
        (2, names::THASSAS_ORACLE),
        (2, names::LOTUS_PETAL),
        (1, names::LIONS_EYE_DIAMOND),
        (4, names::BRAINSTORM),
        (4, names::DARK_RITUAL),
        (4, names::FORCE_OF_WILL),
        (3, names::DAZE),
        (1, names::CONSIDER),
        (4, names::DOOMSDAY),
        (4, names::FLOW_STATE),
        (4, names::PONDER),
        (3, names::THOUGHTSEIZE),
        (2, names::EDGE_OF_AUTUMN),
        (2, names::PERSONAL_TUTOR),
        (1, names::DURESS),
        (4, names::POLLUTED_DELTA),
        (4, names::UNDERGROUND_SEA),
        (2, names::SCALDING_TARN),
        (1, names::CAVERN_OF_SOULS),
        (1, names::ISLAND),
        (1, names::MARSH_FLATS),
        (1, names::MISTY_RAINFOREST),
        (1, names::SWAMP),
        (1, names::UNDERCITY_SEWERS),
    ];

    /// The sideboard for [`LEGACY_DOOMSDAY`].
    pub const LEGACY_DOOMSDAY_SIDEBOARD: &[(u8, &str)] = &[
        (3, names::FATAL_PUSH),
        (3, names::FORCE_OF_NEGATION),
        (3, names::LEYLINE_OF_THE_VOID),
        (2, names::FLUSTERSTORM),
        (2, names::MURKTIDE_REGENT),
        (1, names::JACE_WIELDER_OF_MYSTERIES),
        (1, names::VOICE_OF_VICTORY),
    ];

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

    pub use crate::commander::{Deck, validate_commander};
    pub use crate::commander_decks::{
        COMMANDER_ADELINE, COMMANDER_GRISELBRAND, COMMANDER_REKI, COMMANDER_URZA,
    };

    /// The keys of the four Commander test-bed decks, which [`named`] knows.
    pub const COMMANDER_DECKS: &[&str] = &[
        "commander-adeline",
        "commander-urza",
        "commander-reki",
        "commander-griselbrand",
    ];
    pub use crate::families::KEYSTONE_FAMILIES;
}

#[cfg(test)]
mod tests {
    use super::decks::{
        COMMANDER_DECKS, Deck, TEST_DECKS, named, test_deck, test_pairing, validate_commander,
    };

    /// Consecutive seeds, as many as there are ordered pairs, deal every pairing of the test
    /// decks once in each seat order, mirrors included.
    #[test]
    fn consecutive_seeds_cover_every_ordered_pairing() {
        let len = TEST_DECKS.len() as u64;
        let mut seen = Vec::new();
        for seed in 0..len * len {
            let pair = test_pairing(seed);
            assert!(!seen.contains(&pair), "seed {seed} repeats a pairing");
            seen.push(pair);
        }
        for &a in TEST_DECKS {
            for &b in TEST_DECKS {
                let pair = [named(a).unwrap(), named(b).unwrap()];
                assert!(seen.contains(&pair), "{a} against {b} is never dealt");
            }
        }
        assert_eq!(test_pairing(len * len), test_pairing(0));
    }

    #[test]
    fn test_deck_takes_the_seed_modulo_the_list() {
        let len = TEST_DECKS.len() as u64;
        for seed in 0..3 * len {
            let key = TEST_DECKS[(seed % len) as usize];
            assert_eq!(test_deck(seed), named(key).unwrap(), "seed {seed}");
        }
    }

    /// Each Commander test-bed deck is legal (CR 903.5) and has 37 lands and 62 nonland cards.
    #[test]
    fn the_commander_test_decks_are_legal() {
        for &key in COMMANDER_DECKS {
            let deck = named(key).unwrap();
            let commander = deck.commander.expect(key);
            let result = validate_commander(&Deck {
                commander,
                list: deck.list,
            });
            assert_eq!(result, Ok(()), "{key}");
            assert!(!deck.shared && deck.sideboard.is_empty(), "{key}");
        }
    }
}
