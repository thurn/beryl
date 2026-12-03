//! Every card name as a constant, so that a misspelled card is a compile error, and the
//! decklists, which are only names.
//!
//! Code that names cards, such as the search's heuristics, depends on this crate rather than
//! on `beryl_cards`, the registry over every card file. Cargo recompiles every crate that
//! depends on a changed crate, so a crate that depended on `beryl_cards` for its names
//! recompiled after an edit to any card file. This crate's only input is the card store.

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

    /// The keystone cards (`docs/engine-architecture.md`, "The keystone cards") by family,
    /// each a name and the keystones and partners played together in it. The names match the
    /// present-cost benchmarks where those exist. Random and agent games deal fuzz decks
    /// from one family's cards and the basic lands (`beryl_cards::decks::fuzz_deck_from`), so that
    /// the cards of a family meet each other far more often than in decks drawn from every card.
    pub const KEYSTONE_FAMILIES: &[(&str, &[&str])] = &[
        (
            "exile-casts",
            &[
                names::RAGAVAN_NIMBLE_PILFERER,
                names::QUANTUM_RIDDLER,
                names::BRAZEN_BORROWER,
                names::SOWING_MYCOSPAWN,
                names::FIRE_ICE,
                names::THALIA_GUARDIAN_OF_THRABEN,
                names::HUMILITY,
                names::FLICKERWISP,
                names::NOTION_THIEF,
                names::CONCENTRATE,
                names::TEFERI_TIME_RAVELER,
                names::COUNTERSPELL,
                names::STRIP_MINE,
                names::PAINTERS_SERVANT,
                names::BRAINSTORM,
            ],
        ),
        (
            "evoke",
            &[
                names::FURY,
                names::GRIEF,
                names::SOLITUDE,
                names::DAZE,
                names::TROLL_OF_KHAZAD_DUM,
                names::SUBTLETY,
                names::FORCE_OF_WILL,
                names::LONELY_SANDBAR,
                names::FLICKERWISP,
                names::STIFLE,
                names::PHANTASMAL_IMAGE,
                names::CHORD_OF_CALLING,
                names::JACE_THE_MIND_SCULPTOR,
                names::THALIA_GUARDIAN_OF_THRABEN,
                names::TRINISPHERE,
                names::PALACE_GUARD,
            ],
        ),
        (
            "graveyard-picks",
            &[
                names::REANIMATE,
                names::DEATHRITE_SHAMAN,
                names::ENTOMB,
                names::PSYCHIC_FROG,
                names::URO_TITAN_OF_NATURES_WRATH,
                names::ANIMATE_DEAD,
                names::ABHORRENT_OCULUS,
                names::GLASSPOOL_MIMIC,
                names::CONTAINMENT_PRIEST,
                names::REST_IN_PEACE,
                names::TORMODS_CRYPT,
                names::STIFLE,
                names::TARMOGOYF,
                names::UNDERWORLD_BREACH,
            ],
        ),
        (
            "hand-attack",
            &[
                names::THOUGHTSEIZE,
                names::MIND_TWIST,
                names::ELITE_SPELLBINDER,
                names::MEGRIM,
            ],
        ),
        (
            "mana-choices",
            &[
                names::CHROME_MOX,
                names::DARK_RITUAL,
                names::MANAMORPHOSE,
                names::CHROMATIC_STAR,
                names::MANA_DRAIN,
                names::LIONS_EYE_DIAMOND,
                names::FIRE_ICE,
                names::PAINTERS_SERVANT,
                names::CLEVER_IMPERSONATOR,
                names::KRARK_CLAN_IRONWORKS,
                names::TRINISPHERE,
                names::MANA_TITHE,
                names::FLICKERWISP,
            ],
        ),
        (
            "library-moves",
            &[
                names::PONDER,
                names::VAMPIRIC_TUTOR,
                names::MISHRAS_BAUBLE,
                names::POLLUTED_DELTA,
                names::DEMONIC_TUTOR,
                names::SYLVAN_SCRYING,
                names::NOTION_THIEF,
                names::PREDICT,
                names::BLOOD_MOON,
                names::LIGHTNING_BOLT,
                names::STIFLE,
                names::PITHING_NEEDLE,
                names::JACE_THE_MIND_SCULPTOR,
            ],
        ),
        (
            "surveil",
            &[
                names::UNDERCITY_SEWERS,
                names::HEDGE_MAZE,
                names::DRAGONS_RAGE_CHANNELER,
                names::TARMOGOYF,
                names::REST_IN_PEACE,
                names::PROPAGANDA,
                names::TORMODS_CRYPT,
                names::FIRE_ICE,
            ],
        ),
        (
            "priced-mana",
            &[
                names::KRARK_CLAN_IRONWORKS,
                names::AZORIUS_SIGNET,
                names::MYSTIC_GATE,
                names::CABAL_COFFERS,
                names::PHYREXIAN_ALTAR,
                names::SPRINGLEAF_DRUM,
                names::MYR_RETRIEVER,
                names::URBORG_TOMB_OF_YAWGMOTH,
                names::SHRAPNEL_BLAST,
                names::MANA_CRYPT,
                names::GOLD_MYR,
                names::TRINISPHERE,
                names::BLOOD_MOON,
                names::PITHING_NEEDLE,
                names::STIFLE,
                names::BLOOD_ARTIST,
            ],
        ),
        (
            "doubling",
            &[
                names::DOUBLING_SEASON,
                names::PARALLEL_LIVES,
                names::HARDENED_SCALES,
                names::KALONIAN_HYDRA,
                names::JACE_THE_MIND_SCULPTOR,
                names::TEFERI_HERO_OF_DOMINARIA,
                names::THE_ELDEST_REBORN,
                names::DARK_DEPTHS,
                names::VAMPIRE_HEXMAGE,
                names::STUDENT_OF_WARFARE,
                names::SCUTE_SWARM,
                names::MONASTERY_MENTOR,
                names::THESPIANS_STAGE,
            ],
        ),
        (
            "swarm",
            &[
                names::SCUTE_SWARM,
                names::MONASTERY_MENTOR,
                names::MONASTERY_SWIFTSPEAR,
                names::YOUNG_PYROMANCER,
                names::SOUL_WARDEN,
                names::BLOOD_ARTIST,
                names::TWISTED_IMAGE,
                names::DIMINISH,
                names::LIGHTNING_BOLT,
                names::BRAINSTORM,
                names::PHANTASMAL_IMAGE,
                names::SNAPCASTER_MAGE,
                names::FORK,
            ],
        ),
        (
            "convoke",
            &[
                names::CHORD_OF_CALLING,
                names::STOKE_THE_FLAMES,
                names::VENERATED_LOXODON,
                names::REVERSE_ENGINEER,
                names::THALIA_GUARDIAN_OF_THRABEN,
                names::TRINISPHERE,
                names::HELM_OF_AWAKENING,
                names::MANA_TITHE,
                names::NO_MORE_LIES,
                names::GOLD_MYR,
                names::PAINTERS_SERVANT,
                names::FORK,
                names::FLICKERWISP,
                names::MONASTERY_SWIFTSPEAR,
                names::ADELINE_RESPLENDENT_CATHAR,
                names::BRUNA_THE_FADING_LIGHT,
                names::SNAPCASTER_MAGE,
                names::MANA_CRYPT,
                names::MANA_DRAIN,
            ],
        ),
        (
            "lent-abilities",
            &[
                names::AGATHAS_SOUL_CAULDRON,
                names::NECROTIC_OOZE,
                names::MOTHER_OF_RUNES,
                names::GRISELBRAND,
                names::GOLD_MYR,
                names::STUDENT_OF_WARFARE,
                names::DRUDGE_SKELETONS,
                names::REST_IN_PEACE,
                names::HUMILITY,
                names::PITHING_NEEDLE,
                names::PHANTASMAL_IMAGE,
                names::VAMPIRE_HEXMAGE,
                names::FLICKERWISP,
                names::BOJUKA_BOG,
            ],
        ),
        (
            "grants",
            &[
                names::GEMHIDE_SLIVER,
                names::MUSCLE_SLIVER,
                names::NECROTIC_SLIVER,
                names::HARMONIC_SLIVER,
                names::HIBERNATION_SLIVER,
                names::ACIDIC_SLIVER,
                names::CRYPTOLITH_RITE,
                names::CHROMATIC_LANTERN,
                names::HUMILITY,
                names::OKO_THIEF_OF_CROWNS,
                names::BLOOD_MOON,
                names::PITHING_NEEDLE,
                names::STIFLE,
                names::PHANTASMAL_IMAGE,
                names::DRESS_DOWN,
                names::MOTHER_OF_RUNES,
            ],
        ),
        (
            "designations",
            &[
                names::WIZARD_CLASS,
                names::CASE_OF_THE_CRIMSON_PULSE,
                names::STUDENT_OF_WARFARE,
                names::VAMPIRE_HEXMAGE,
                names::DIMINISH,
            ],
        ),
        (
            "combat",
            &[
                names::PALACE_GUARD,
                names::FENCING_ACE,
                names::BENALISH_HERO,
                names::BENALISH_INFANTRY,
                names::MASTER_OF_THE_HUNT,
            ],
        ),
        (
            "combat-requirements",
            &[
                names::LURE,
                names::PROPAGANDA,
                names::TAUNTING_ELF,
                names::EMERGENT_GROWTH,
                names::SILENT_ARBITER,
                names::MOGG_FLUNKIES,
                names::BLOODROCK_CYCLOPS,
                names::ALLEY_STRANGLER,
                names::PALACE_GUARD,
                names::JACE_THE_MIND_SCULPTOR,
                names::GOLD_MYR,
                names::VIGILANCE,
                names::MOTHER_OF_RUNES,
                names::HUMILITY,
            ],
        ),
        (
            "split",
            &[
                names::FIRE_ICE,
                names::WEAR_TEAR,
                names::LIQUIMETAL_COATING,
                names::BLOOD_MOON,
                names::FORK,
                names::FORCE_OF_WILL,
                names::SPELL_SNARE,
            ],
        ),
        (
            "face-down",
            &[
                names::EXALTED_ANGEL,
                names::GATHAN_RAIDERS,
                names::ILLUSIONARY_MASK,
            ],
        ),
        (
            "turn-in-place",
            &[
                names::DELVER_OF_SECRETS,
                names::ERAYO_SORATAMI_ASCENDANT,
                names::LIGHTNING_BOLT,
                names::HOLY_STRENGTH,
                names::PHANTASMAL_IMAGE,
            ],
        ),
        (
            "casting",
            &[
                names::BLOODBRAID_ELF,
                names::KNOWLEDGE_POOL,
                names::POSSIBILITY_STORM,
                names::BONECRUSHER_GIANT,
                names::PANGLACIAL_WURM,
                names::TRINKET_MAGE,
                names::ADVENTUROUS_EATER_HAVE_A_BITE,
                names::LIGHTNING_BOLT,
                names::COUNTERSPELL,
                names::VALAKUT_AWAKENING,
                names::SYLVAN_SCRYING,
                names::ARCANE_PROXY,
            ],
        ),
        (
            "meld",
            &[
                names::GISELA_THE_BROKEN_BLADE,
                names::BRUNA_THE_FADING_LIGHT,
                names::FLICKERWISP,
                names::PHANTASMAL_IMAGE,
                names::GET_LOST,
                names::JACE_THE_MIND_SCULPTOR,
            ],
        ),
        (
            "outside-the-game",
            &[names::BURNING_WISH, names::LURRUS_OF_THE_DREAM_DEN],
        ),
        ("subgames", &[names::SHAHRAZAD]),
        (
            "attachments",
            &[names::SWIFT_RECONFIGURATION, names::LEONIN_SCIMITAR],
        ),
        (
            "layers",
            &[
                names::BLOOD_MOON,
                names::URBORG_TOMB_OF_YAWGMOTH,
                names::DRYAD_ARBOR,
                names::GLORIOUS_ANTHEM,
                names::HUMILITY,
                names::TARMOGOYF,
                names::DRESS_DOWN,
                names::OPALESCENCE,
                names::OKO_THIEF_OF_CROWNS,
                names::LEONIN_SCIMITAR,
            ],
        ),
        (
            "replacement",
            &[
                names::CHAINS_OF_MEPHISTOPHELES,
                names::NOTION_THIEF,
                names::GRISELBRAND,
                names::LIFE_FROM_THE_LOAM,
                names::REST_IN_PEACE,
                names::TARMOGOYF,
                names::CONTAINMENT_PRIEST,
                names::FLICKERWISP,
                names::MOTHER_OF_RUNES,
                names::CIRCLE_OF_PROTECTION_RED,
                names::FURNACE_OF_RATH,
                names::LIGHTNING_BOLT,
            ],
        ),
        (
            "zones-and-text",
            &[
                names::PAINTERS_SERVANT,
                names::FORCE_OF_WILL,
                names::CIRCLE_OF_PROTECTION_RED,
                names::MIND_BEND,
                names::DANDAN,
                names::CRYSTAL_SPRAY,
                names::LORD_OF_ATLANTIS,
                names::UNDERWORLD_BREACH,
                names::LIONS_EYE_DIAMOND,
                names::BRAIN_FREEZE,
            ],
        ),
        (
            "copies",
            &[
                names::PHANTASMAL_IMAGE,
                names::QUICKSILVER_GARGANTUAN,
                names::THESPIANS_STAGE,
                names::DARK_DEPTHS,
                names::FORK,
                names::TENDRILS_OF_AGONY,
                names::BRAINGEYSER,
            ],
        ),
        (
            "costs",
            &[
                names::TRINISPHERE,
                names::SHRAPNEL_BLAST,
                names::THALIA_GUARDIAN_OF_THRABEN,
                names::FORCE_OF_WILL,
                names::GURMAG_ANGLER,
                names::PITHING_NEEDLE,
                names::MISTER_IMMORTAL,
                names::CAVERN_OF_SOULS,
                names::UNMAKE,
            ],
        ),
        (
            "identity",
            &[
                names::STIFLE,
                names::ANIMATE_DEAD,
                names::WORLDGORGER_DRAGON,
                names::GEMRAZER,
                names::TEFERIS_PROTECTION,
            ],
        ),
        (
            "turn",
            &[
                names::TIME_STOP,
                names::SUNDIAL_OF_THE_INFINITE,
                names::PARADOX_HAZE,
                names::STASIS,
                names::TIME_VAULT,
                names::FINAL_FORTUNE,
                names::KARN_LIBERATED,
                names::RELENTLESS_ASSAULT,
                names::WHITE_KNIGHT,
                names::SERRA_ANGEL,
            ],
        ),
        ("sagas", &[names::THE_ELDEST_REBORN]),
        (
            "mana-changes",
            &[
                names::HIGH_TIDE,
                names::MANA_FLARE,
                names::WILD_GROWTH,
                names::MANA_REFLECTION,
                names::REFLECTING_POOL,
                names::TUNDRA,
                names::MAGICAL_HACK,
                names::BLOOD_MOON,
                names::TIME_SPIRAL,
                names::URBORG_TOMB_OF_YAWGMOTH,
                names::STIFLE,
                names::MANA_CRYPT,
                names::HUMILITY,
            ],
        ),
        (
            "decisions",
            &[names::SHOW_AND_TELL, names::GRISELBRAND, names::MINDSLAVER],
        ),
        (
            "reveals",
            &[
                names::ATRAXA_GRAND_UNIFIER,
                names::MALEVOLENT_RUMBLE,
                names::STOCK_UP,
                names::GOLD_MYR,
                names::WORLDGORGER_DRAGON,
                names::COORDINATED_ASSAULT,
                names::DARKSTEEL_MYR,
                names::REST_IN_PEACE,
                names::TUNDRA,
            ],
        ),
        (
            "modes",
            &[
                names::MYSTIC_CONFLUENCE,
                names::SHEOLDREDS_EDICT,
                names::LIGHTNING_BOLT,
                names::FORK,
                names::YOUNG_PYROMANCER,
                names::PHANTASMAL_IMAGE,
            ],
        ),
        (
            "player-states",
            &[
                names::THE_ONE_RING,
                names::GUIDE_OF_SOULS,
                names::TEFERIS_PROTECTION,
                names::CLEVER_IMPERSONATOR,
                names::LIGHTNING_BOLT,
                names::NIGHTS_WHISPER,
                names::STIFLE,
                names::VAMPIRE_HEXMAGE,
                names::DOUBLING_SEASON,
                names::HARDENED_SCALES,
                names::MOTHER_OF_RUNES,
                names::SAVANNAH_LIONS,
                names::SUNTAIL_HAWK,
            ],
        ),
        (
            "amass",
            &[
                names::ORCISH_BOWMASTERS,
                names::NOTION_THIEF,
                names::BRAINSTORM,
                names::JACE_VRYNS_PRODIGY,
                names::DOUBLING_SEASON,
                names::HUMILITY,
            ],
        ),
        (
            "sagas-and-classes",
            &[
                names::FABLE_OF_THE_MIRROR_BREAKER,
                names::STORMCHASERS_TALENT,
                names::OVERLORD_OF_THE_BALEMURK,
                names::CONTAINMENT_PRIEST,
                names::DOUBLING_SEASON,
                names::VAMPIRE_HEXMAGE,
                names::MONASTERY_MENTOR,
                names::CONTROL_MAGIC,
                names::OPALESCENCE,
                names::COUNTERSPELL,
                names::OUST,
            ],
        ),
        (
            "equipment-and-vehicles",
            &[
                names::LIGHTNING_GREAVES,
                names::SKULLCLAMP,
                names::SMUGGLERS_COPTER,
                names::OUST,
                names::YOUNG_PYROMANCER,
                names::BLOOD_ARTIST,
                names::HUMILITY,
                names::SOUL_WARDEN,
                names::FLICKERWISP,
                names::ENCHANTED_EVENING,
                names::WEAR_TEAR,
            ],
        ),
        (
            "colorless",
            &[
                names::ELDRAZI_TEMPLE,
                names::UGINS_LABYRINTH,
                names::UGIN_EYE_OF_THE_STORMS,
                names::GLARING_FLESHRAKER,
                names::KOZILEKS_COMMAND,
                names::CAVERN_OF_SOULS,
                names::SOWING_MYCOSPAWN,
                names::THE_ONE_RING,
            ],
        ),
        (
            "fast-mana",
            &[
                names::ANCIENT_TOMB,
                names::CITY_OF_TRAITORS,
                names::CHALICE_OF_THE_VOID,
                names::SIMIAN_SPIRIT_GUIDE,
                names::TRINISPHERE,
                names::BLOOD_MOON,
                names::CHROME_MOX,
                names::FURY,
            ],
        ),
        (
            "piles",
            &[
                names::DOOMSDAY,
                names::THASSAS_ORACLE,
                names::AD_NAUSEAM,
                names::PACT_OF_NEGATION,
                names::BRAINSTORM,
                names::LIONS_EYE_DIAMOND,
                names::DARK_RITUAL,
                names::FORCE_OF_WILL,
            ],
        ),
        (
            "opening-hand",
            &[
                names::LEYLINE_OF_THE_VOID,
                names::GEMSTONE_CAVERNS,
                names::DEVOURER_OF_DESTINY,
                names::REST_IN_PEACE,
                names::CHROME_MOX,
                names::REANIMATE,
            ],
        ),
        (
            "player-designations",
            &[
                names::PALACE_JAILER,
                names::CAVES_OF_CHAOS_ADVENTURER,
                names::FLICKERWISP,
                names::RAGAVAN_NIMBLE_PILFERER,
                names::MOTHER_OF_RUNES,
            ],
        ),
        (
            "put-into-play",
            &[
                names::SNEAK_ATTACK,
                names::EMRAKUL_THE_AEONS_TORN,
                names::OMNISCIENCE,
                names::STONEFORGE_MYSTIC,
                names::BATTERSKULL,
                names::SHOW_AND_TELL,
                names::GRISELBRAND,
                names::SKULLCLAMP,
                names::TIME_WARP,
            ],
        ),
    ];
}
