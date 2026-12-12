//! Hand-written scenarios of the rules library's entries, in a tree that mirrors the library's modules. Rules code names no card and
//! the oracles play real ones, so an entry's scenario lives here: it uses basic lands, the
//! designated props ([`crate::props`]) and one card that has the effect.

use vellum_scenario::Scenario;

use crate::{names, props};

pub mod ability_costs;
pub mod actions;
pub mod block_triggers;
pub mod casting;
pub mod choices;
pub mod coins;
pub mod combat;
pub mod continuous;
pub mod costs;
pub mod counters;
pub mod crimes;
pub mod damage;
pub mod delayed_triggers;
pub mod devotion;
pub mod dungeons;
mod eldrazi_aggro;
mod elves;
pub mod emblems;
pub mod keywords;
#[expect(
    clippy::module_inception,
    reason = "the rules library's module for a library, CR 401"
)]
pub mod library;
pub mod life;
pub mod linked;
pub mod mana;
pub mod multiplayer;
pub mod paid;
pub mod replacement;
pub mod retarget;
pub mod roles;
pub mod shared;
pub mod tokens;
pub mod triggers;
pub mod turn;
pub mod zones;

/// Every entry's scenarios: the library module, the card that has the effect, and the
/// scenarios, which the oracles play as that card's.
pub static SCENARIOS: &[(&str, &str, &[Scenario])] = &[
    (
        "eldrazi_aggro",
        names::CHALICE_OF_THE_VOID,
        eldrazi_aggro::CHALICE_DISCOUNTS,
    ),
    (
        "eldrazi_aggro",
        names::THOUGHT_KNOT_SEER,
        eldrazi_aggro::SEER_DISMEMBER,
    ),
    (
        "eldrazi_aggro",
        names::NULL_ROD,
        eldrazi_aggro::ROD_FLUTE_CHALICE,
    ),
    (
        "eldrazi_aggro",
        names::IT_THAT_HERALDS_THE_END,
        eldrazi_aggro::HERALD_TOKENS,
    ),
    (
        "eldrazi_aggro",
        names::ELDRAZI_OBLIGATOR,
        eldrazi_aggro::OBLIGATOR_PAYMENT,
    ),
    ("library", names::UNDERCITY_SEWERS, library::SURVEIL),
    ("library", names::CURATE, library::SURVEIL_AND_DRAW),
    (
        "actions::counter",
        names::MANA_TITHE,
        actions::counter::UNLESS_PAID,
    ),
    (
        "actions::counter",
        names::NO_MORE_LIES,
        actions::counter::SCENARIOS,
    ),
    (
        "actions::counter",
        names::COUNTERSPELL,
        actions::counter::GRAVEYARD,
    ),
    (
        "actions::counter",
        names::COUNTERSPELL,
        actions::counter::SELF_TARGET,
    ),
    (
        "actions::counter",
        names::COUNTERSPELL,
        actions::counter::SAME_NAME,
    ),
    (
        "actions::blight",
        names::BOGSLITHERS_EMBRACE,
        actions::blight::SCENARIOS,
    ),
    (
        "actions::bolster",
        names::SANDSTEPPE_SCAVENGER,
        actions::bolster::SCENARIOS,
    ),
    (
        "actions::connive",
        names::LEDGER_SHREDDER,
        actions::connive::SCENARIOS,
    ),
    (
        "actions::earthbend",
        names::EARTHBENDING_LESSON,
        actions::earthbend::SCENARIOS,
    ),
    (
        "actions::explore",
        names::GET_LOST,
        actions::explore::SCENARIOS,
    ),
    (
        "actions::fateseal",
        names::JACE_THE_MIND_SCULPTOR,
        actions::fateseal::TOP_OR_BOTTOM,
    ),
    (
        "actions::fateseal",
        names::JACE_THE_MIND_SCULPTOR,
        actions::fateseal::SCENARIOS,
    ),
    (
        "actions::sacrifice",
        names::CATACLYSM,
        actions::sacrifice::KEEP_BY_TYPE,
    ),
    (
        "actions::search",
        names::TRINKET_MAGE,
        actions::search::FIND_AND_REVEAL,
    ),
    (
        "actions::search",
        names::WINDS_OF_ABANDON,
        actions::search::SCENARIOS,
    ),
    (
        "actions::search",
        names::LILIANAS_SHADE,
        actions::search::TRIGGERED_SEARCH,
    ),
    (
        "actions::shuffle",
        names::TIMETWISTER,
        actions::shuffle::SCENARIOS,
    ),
    (
        "actions::fight",
        names::PREY_UPON,
        actions::fight::SCENARIOS,
    ),
    (
        "actions::tap",
        names::TEFERI_HERO_OF_DOMINARIA,
        actions::tap::SCENARIOS,
    ),
    (
        "actions::manifest",
        names::RANSOM_NOTE,
        actions::manifest::SCENARIOS,
    ),
    (
        "actions::manifest_dread",
        names::ABHORRENT_OCULUS,
        actions::manifest_dread::SCENARIOS,
    ),
    (
        "actions::monstrosity",
        names::ARBOR_COLOSSUS,
        actions::monstrosity::SCENARIOS,
    ),
    (
        "actions::transform",
        names::JACE_VRYNS_PRODIGY,
        actions::transform::SCENARIOS,
    ),
    (
        "casting",
        names::MALCOLM_ALLURING_SCOUNDREL,
        casting::SCENARIOS,
    ),
    ("casting", names::JACE_VRYNS_PRODIGY, casting::PERMITTED),
    (
        "casting",
        crate::props::VANILLA.card,
        casting::SORCERY_TIMING,
    ),
    (
        "casting",
        names::TEFERI_TIME_RAVELER,
        casting::LOYALTY_TIMING,
    ),
    ("casting", names::GET_LOST, casting::LEGAL_TARGETS),
    ("casting", names::THIEVING_SKYDIVER, casting::KICKER_X),
    (
        "casting",
        names::THORNSCAPE_BATTLEMAGE,
        casting::DUAL_KICKER,
    ),
    ("casting", names::THUNDERTRAP_TRAINER, casting::OFFSPRING),
    (
        "casting",
        names::OVERLORD_OF_THE_MISTMOORS,
        casting::IMPENDING,
    ),
    ("casting", names::STRIP_MINE, casting::SACRIFICED_SOURCE),
    (
        "casting",
        crate::props::ARTIFACT.card,
        casting::TRIGGER_TARGETS,
    ),
    ("casting", names::TENDRILS_OF_AGONY, casting::STORM),
    ("casting", names::SOUL_TRANSFER, casting::CONDITIONAL_MODES),
    ("casting", names::THUNDER_MAGIC, casting::TIERED),
    ("casting", names::MOCKINGBIRD, casting::MANA_SPENT),
    (
        "casting",
        names::LAVINIA_AZORIUS_RENEGADE,
        casting::CAST_MANA_VALUE_LIMIT,
    ),
    ("casting", names::ONCE_UPON_A_TIME, casting::FIRST_SPELL),
    (
        "casting",
        names::SNUFF_OUT,
        casting::CONDITIONAL_ALTERNATIVE,
    ),
    ("casting", names::SHATTERING_SPREE, casting::REPLICATE),
    ("choices", names::ELITE_SPELLBINDER, choices::SCENARIOS),
    (
        "choices",
        names::WRATH_OF_THE_SKIES,
        choices::PAY_ANY_COUNTERS,
    ),
    ("coins", names::MANA_CRYPT, coins::SCENARIOS),
    ("coins", names::ARCANE_INVESTIGATOR, coins::ROLL_D20_TABLE),
    (
        "block_triggers",
        names::GLOOM_SOWER,
        block_triggers::BLOCKED_BY_EACH,
    ),
    (
        "block_triggers",
        names::DEEPROOT_WARRIOR,
        block_triggers::BLOCKED_ONCE,
    ),
    ("combat", props::VANILLA.card, combat::DECLARATIONS),
    ("combat", names::WHITE_KNIGHT, combat::FIRST_STRIKE),
    ("combat", names::FENCING_ACE, combat::DOUBLE_STRIKE),
    ("combat", names::GET_LOST, combat::REMOVED_BLOCKER),
    ("combat", names::GET_LOST, combat::REMOVED_PLANESWALKER),
    (
        "combat",
        names::INVASION_OF_ZENDIKAR,
        combat::ATTACK_AND_DEFEAT_SIEGE,
    ),
    ("combat", names::BLOODGHAST, combat::CANNOT_BLOCK),
    ("combat", names::LURE, combat::MUST_BLOCK),
    ("combat", names::ALLEY_STRANGLER, combat::MENACE),
    ("combat", names::DAUTHI_MARAUDER, combat::SHADOW),
    ("combat", names::BLOODROCK_CYCLOPS, combat::MUST_ATTACK),
    ("combat", names::PROPAGANDA, combat::ATTACK_COST),
    (
        "continuous",
        names::TEFERI_TIME_RAVELER,
        continuous::SCENARIOS,
    ),
    (
        "continuous",
        names::GAEAS_HERALD,
        continuous::COUNTER_PROTECTION,
    ),
    (
        "continuous",
        names::OPALESCENCE,
        continuous::ANIMATED_ENCHANTMENTS,
    ),
    (
        "continuous",
        names::BLOOD_MOON,
        continuous::SETTING_LAND_TYPES,
    ),
    (
        "continuous",
        names::DARK_MATTER_MANIPULATOR,
        continuous::GRAVEYARD_GROUPS,
    ),
    ("continuous", names::DRYAD_ARBOR, continuous::LAND_CREATURE),
    ("continuous", names::GLORIOUS_ANTHEM, continuous::ANTHEM),
    (
        "continuous",
        names::CURSED_TOTEM,
        continuous::ACTIVATION_LOCK,
    ),
    (
        "continuous",
        names::VIGILANCE,
        continuous::ABILITIES_IN_TIMESTAMP_ORDER,
    ),
    ("costs", names::THIRST_FOR_DISCOVERY, costs::SCENARIOS),
    (
        "ability_costs",
        names::POWER_ARTIFACT,
        ability_costs::SCENARIOS,
    ),
    ("paid", names::MIREN_THE_MOANING_WELL, paid::SCENARIOS),
    (
        "costs",
        names::THRILL_OF_POSSIBILITY,
        costs::DISCARD_TO_CAST,
    ),
    ("costs", names::VILLAGE_RITES, costs::SACRIFICE_TO_CAST),
    (
        "ability_costs",
        names::SPARAS_HEADQUARTERS,
        ability_costs::CYCLING,
    ),
    ("costs", names::TITHING_BLADE, costs::CRAFT),
    (
        "costs",
        names::OTAWARA_SOARING_CITY,
        costs::CHANNEL_REDUCTION,
    ),
    ("costs", names::QUIRION_RANGER, costs::ONCE_EACH_TURN),
    ("costs", names::CHORD_OF_CALLING, costs::CONVOKE),
    (
        "costs",
        names::IT_THAT_HERALDS_THE_END,
        costs::X_MANA_VALUE_DISCOUNT,
    ),
    ("costs", names::VENERATED_LOXODON, costs::CONVOKED),
    (
        "costs",
        names::HOGAAK_ARISEN_NECROPOLIS,
        costs::DELVE_AND_CONVOKE,
    ),
    ("costs", names::CRYSTAL_ROD, costs::MAY_PAY),
    ("costs", names::DISRUPTOR_FLUTE, costs::NAMED_SPELL_COSTS),
    ("costs", names::DAMPING_SPHERE, costs::SPELL_TAX),
    ("costs", names::DEAFENING_SILENCE, costs::SPELL_CAP),
    ("dungeons", names::ACERERAK_THE_ARCHLICH, dungeons::VENTURE),
    (
        "dungeons",
        names::CAVES_OF_CHAOS_ADVENTURER,
        dungeons::CAVES,
    ),
    (
        "dungeons",
        names::DUNGEON_OF_THE_MAD_MAGE,
        dungeons::MAD_MAGE,
    ),
    ("dungeons", names::LOST_MINE_OF_PHANDELVER, dungeons::MINE),
    ("dungeons", names::TOMB_OF_ANNIHILATION, dungeons::TOMB),
    ("counters", names::SHARKTOCRAB, counters::COUNTERS_PUT),
    ("damage", names::MANA_CRYPT, damage::SCENARIOS),
    ("damage", names::LIGHTNING_BOLT, damage::ANY_TARGET),
    ("damage", names::MAZE_OF_ITH, damage::COMBAT_PREVENTION),
    ("damage", names::FIRE_ICE, damage::DIVIDED),
    ("damage", names::BOROS_RECKONER, damage::DEALT_DAMAGE),
    ("damage", names::SWOOPING_PROTECTOR, damage::SHIELD_COUNTER),
    ("damage", names::SWOOPING_PROTECTOR, damage::SHIELD_RULINGS),
    ("crimes", names::BLOOD_HUSTLER, crimes::CRIMES),
    ("crimes", names::WITHERBLOOM_APPRENTICE, crimes::COPIES),
    ("damage", names::HYPNOTIC_SPECTER, damage::DAMAGE_TO_PLAYER),
    (
        "damage",
        names::WARREN_SCOURGE_ELF,
        damage::SUBTYPE_PROTECTION,
    ),
    (
        "replacement",
        names::DARKSTEEL_COLOSSUS,
        replacement::SELF_SHUFFLE,
    ),
    ("life", names::RAMPAGING_FEROCIDON, life::CANT_GAIN_LIFE),
    ("life", names::AJANIS_PRIDEMATE, life::GAINS_LIFE),
    ("life", names::EXQUISITE_BLOOD, life::LOSES_LIFE),
    (
        "devotion",
        names::PURPHOROS_GOD_OF_THE_FORGE,
        devotion::BELOW_DEVOTION,
    ),
    (
        "delayed_triggers",
        names::TEFERI_HERO_OF_DOMINARIA,
        delayed_triggers::SCENARIOS,
    ),
    (
        "delayed_triggers",
        names::MANA_DRAIN,
        delayed_triggers::NEXT_MAIN_PHASE,
    ),
    (
        "delayed_triggers",
        names::FLICKERWISP,
        delayed_triggers::RETURN_TO_OWNER,
    ),
    (
        "emblems",
        names::TEFERI_HERO_OF_DOMINARIA,
        emblems::SCENARIOS,
    ),
    ("emblems", names::ENRAGED_HUORN, emblems::RING_TEMPTS_TWICE),
    ("library", names::OUST, library::SECOND_FROM_TOP),
    (
        "library",
        names::JACE_THE_MIND_SCULPTOR,
        library::PUT_BACK_IN_ORDER,
    ),
    ("library", names::STOCK_UP, library::DIG),
    (
        "library",
        names::COUNTRYSIDE_CRUSHER,
        library::REVEAL_LANDS_AND_REPEAT,
    ),
    ("library", names::JACE_THE_MIND_SCULPTOR, library::PUT_BACK),
    ("library", names::SUBTLETY, library::TOP_OR_BOTTOM),
    ("library", names::AUGUR_OF_AUTUMN, library::LIBRARY_TOP),
    (
        "keywords::banding",
        names::BENALISH_HERO,
        keywords::banding::HERO_SCENARIOS,
    ),
    (
        "keywords::banding",
        names::BENALISH_INFANTRY,
        keywords::banding::INFANTRY_SCENARIOS,
    ),
    (
        "keywords::deathtouch",
        names::TYPHOID_RATS,
        keywords::deathtouch::SCENARIOS,
    ),
    (
        "keywords::defender",
        keywords::defender::PLANT,
        keywords::defender::SCENARIOS,
    ),
    (
        "keywords::encore",
        names::TROVE_TRACKER,
        keywords::encore::SCENARIOS,
    ),
    (
        "keywords::gift",
        names::SCRAPSHOOTER,
        keywords::gift::SCENARIOS,
    ),
    (
        "keywords::devoid",
        keywords::devoid::VESTIGE,
        keywords::devoid::SCENARIOS,
    ),
    (
        "keywords::damage_counters",
        keywords::damage_counters::ELF,
        keywords::damage_counters::INFECT_SCENARIOS,
    ),
    (
        "keywords::damage_counters",
        keywords::damage_counters::RAM_GANG,
        keywords::damage_counters::WITHER_SCENARIOS,
    ),
    (
        "keywords::evasion",
        keywords::evasion::FLYER,
        keywords::evasion::SCENARIOS,
    ),
    (
        "keywords::evasion",
        keywords::evasion::FEAR,
        keywords::evasion::FEAR_SCENARIOS,
    ),
    (
        "keywords::evasion",
        keywords::evasion::INTIMIDATE,
        keywords::evasion::INTIMIDATE_SCENARIOS,
    ),
    (
        "keywords::evasion",
        keywords::evasion::SKULK,
        keywords::evasion::SKULK_SCENARIOS,
    ),
    (
        "keywords::evasion",
        keywords::evasion::HORSEMANSHIP,
        keywords::evasion::HORSEMANSHIP_SCENARIOS,
    ),
    (
        "keywords::exalted",
        keywords::exalted::HIERARCH,
        keywords::exalted::SCENARIOS,
    ),
    (
        "keywords::flanking",
        keywords::flanking::CAVALRY,
        keywords::flanking::SCENARIOS,
    ),
    (
        "keywords::split_second",
        names::KROSAN_GRIP,
        keywords::split_second::SCENARIOS,
    ),
    (
        "keywords::hideaway",
        keywords::hideaway::SHELLDOCK,
        keywords::hideaway::SCENARIOS,
    ),
    (
        "keywords::flashback",
        names::SNAPCASTER_MAGE,
        keywords::flashback::INSTANT_RESPONSE,
    ),
    (
        "keywords::flashback",
        names::SNAPCASTER_MAGE,
        keywords::flashback::SCENARIOS,
    ),
    (
        "keywords::hexproof",
        keywords::hexproof::KNIGHT,
        keywords::hexproof::SCENARIOS,
    ),
    (
        "keywords::ward",
        keywords::ward::KAPPA,
        keywords::ward::SCENARIOS,
    ),
    ("retarget", retarget::MISDIRECTION, retarget::SCENARIOS),
    (
        "keywords::indestructible",
        keywords::indestructible::INDESTRUCTIBLE,
        keywords::indestructible::SCENARIOS,
    ),
    (
        "keywords::landwalk",
        keywords::landwalk::LANDWALKER,
        keywords::landwalk::SCENARIOS,
    ),
    (
        "keywords::lifelink",
        keywords::lifelink::LIFELINKER,
        keywords::lifelink::SCENARIOS,
    ),
    (
        "keywords::ascend",
        names::SECRETS_OF_THE_GOLDEN_CITY,
        keywords::ascend::SCENARIOS,
    ),
    (
        "keywords::boast",
        names::DUSKWIELDER,
        keywords::boast::SCENARIOS,
    ),
    (
        "keywords::reconfigure",
        keywords::reconfigure::SASH,
        keywords::reconfigure::SCENARIOS,
    ),
    (
        "keywords::undying",
        keywords::undying::MESSENGER,
        keywords::undying::SCENARIOS,
    ),
    (
        "keywords::ascend",
        names::SNUBHORN_SENTRY,
        keywords::ascend::PERMANENT_SCENARIOS,
    ),
    (
        "keywords::shroud",
        names::HUMBLE_BUDOKA,
        keywords::shroud::SCENARIOS,
    ),
    (
        "keywords::trample",
        keywords::trample::TRAMPLER,
        keywords::trample::SCENARIOS,
    ),
    (
        "keywords::fabricate",
        keywords::fabricate::APPRENTICE,
        keywords::fabricate::SCENARIOS,
    ),
    (
        "keywords::evolve",
        keywords::evolve::EXPERIMENT,
        keywords::evolve::SCENARIOS,
    ),
    (
        "keywords::soulbond",
        keywords::soulbond::SILVERHEART,
        keywords::soulbond::SCENARIOS,
    ),
    (
        "keywords::vanishing",
        keywords::vanishing::MARAUDERS,
        keywords::vanishing::SCENARIOS,
    ),
    (
        "keywords::flashback",
        names::SNAPCASTER_MAGE,
        keywords::flashback::RETURN_TO_HAND,
    ),
    ("linked", names::CURRENCY_CONVERTER, linked::SCENARIOS),
    ("mana", names::MANA_DRAIN, mana::SCENARIOS),
    ("mana", names::DEATHRITE_SHAMAN, mana::ONE_COLOR_MANA),
    ("mana", names::MANA_CRYPT, mana::FLOATING_MANA),
    ("mana", crate::props::VANILLA.card, mana::EQUIVALENT_SOURCES),
    ("mana", names::AZORIUS_SIGNET, mana::PRICED_MANA),
    ("mana", names::KRARK_CLAN_IRONWORKS, mana::OUTLET_MANA),
    ("mana", names::HIGH_TIDE, mana::HIGH_TIDE),
    ("mana", names::MANA_FLARE, mana::MANA_FLARE),
    ("mana", names::WILD_GROWTH, mana::WILD_GROWTH),
    ("mana", names::DAMPING_SPHERE, mana::LAND_MANA_REPLACEMENT),
    ("mana", names::MANA_REFLECTION, mana::MANA_REFLECTION),
    ("mana", names::REFLECTING_POOL, mana::REFLECTING_POOL),
    ("mana", names::GEMHIDE_SLIVER, mana::GRANTED_MANA),
    (
        "replacement",
        names::GRAFDIGGERS_CAGE,
        replacement::PROHIBITED_ENTRY,
    ),
    (
        "replacement",
        names::CLEVER_IMPERSONATOR,
        replacement::COPIES_TRANSFORMED_PERMANENT,
    ),
    (
        "replacement",
        names::DARK_DEPTHS,
        replacement::ENTERS_WITH_COUNTERS,
    ),
    (
        "replacement",
        names::DOUBLING_SEASON,
        replacement::DOUBLED_COUNTERS,
    ),
    (
        "replacement",
        names::HARDENED_SCALES,
        replacement::PLUS_ONE_COUNTER,
    ),
    (
        "tokens",
        names::ADELINE_RESPLENDENT_CATHAR,
        tokens::ATTACKING,
    ),
    ("roles", names::MONSTROUS_RAGE, roles::SCENARIOS),
    ("roles", names::MONSTROUS_RAGE, roles::DOUBLED),
    ("tokens", names::DALKOVAN_PACKBEASTS, tokens::MOBILIZE),
    ("tokens", names::FRACTURED_IDENTITY, tokens::COPIES),
    ("tokens", names::PARALLEL_LIVES, tokens::DOUBLED),
    ("triggers", names::THIEVING_SKYDIVER, triggers::X_FROM_SPELL),
    (
        "triggers",
        names::OVERLORD_OF_THE_MISTMOORS,
        triggers::CONTROLLERS_END_STEP,
    ),
    ("triggers", names::DRESS_DOWN, triggers::OPPONENTS_STEP),
    ("triggers", names::FALLOWSAGE, triggers::BECOMES_TAPPED),
    ("triggers", names::SHARK_TYPHOON, triggers::CYCLED),
    ("triggers", names::FLESHTAKER, triggers::SACRIFICES),
    ("triggers", names::HARMONIC_SLIVER, triggers::GRANTED_ENTERS),
    (
        "triggers",
        names::SIDISI_BROOD_TYRANT,
        triggers::ONE_OR_MORE_MILLED,
    ),
    (
        "triggers",
        names::AGATHAS_SOUL_CAULDRON,
        triggers::REFLEXIVE,
    ),
    (
        "triggers",
        names::SEASONED_CRYOMANCER,
        triggers::REFLEXIVE_COUNT,
    ),
    (
        "triggers",
        names::WALKING_SARCOPHAGUS,
        triggers::SPEED_RISES_ONCE_A_TURN,
    ),
    ("turn", names::MINDSLAVER, turn::CONTROLLED_TURN),
    ("turn", names::ISLAND, turn::FIRST_DRAW),
    ("turn", names::ISLAND, turn::LAND_PLAY),
    ("turn", names::PLAINS, turn::CLEANUP),
    ("turn", names::FROST_BREATH, turn::SKIPPED_UNTAP),
    ("turn", names::OUTLAND_LIBERATOR, turn::DAY_BECOMES_NIGHT),
    (
        "zones",
        names::CURRENCY_CONVERTER,
        zones::PUT_INTO_GRAVEYARD,
    ),
    ("zones", names::SPARAS_HEADQUARTERS, zones::HAND_ACTIVATION),
    ("zones", names::BLOODGHAST, zones::RETURN_FROM_GRAVEYARD),
    ("zones", names::BLOODGHAST, zones::GRAVEYARD_RETURN),
    ("zones", names::ELITE_SPELLBINDER, zones::LOOK_AT),
    ("zones", names::BLOATED_CONTAMINATOR, zones::PROLIFERATE),
    (
        "zones",
        names::SINK_INTO_STUPOR,
        zones::DECLINE_LIFE_TO_ENTER_UNTAPPED,
    ),
    (
        "zones",
        names::SINK_INTO_STUPOR,
        zones::PAY_LIFE_TO_ENTER_UNTAPPED,
    ),
    ("zones", names::SPARAS_HEADQUARTERS, zones::ENTERS_TAPPED),
    ("zones", names::SILKWEAVER_ELITE, zones::REVOLT),
    (
        "zones",
        names::CRUCIBLE_OF_WORLDS,
        zones::PLAY_LAND_FROM_GRAVEYARD,
    ),
    (
        "elves",
        names::GRIST_THE_HUNGER_TIDE,
        elves::ZENITH_FINDS_GRIST,
    ),
    ("elves", names::BADGERMOLE_CUB, elves::CUB_FETCH_LOOP),
    ("elves", names::GAEAS_CRADLE, elves::CRADLE_BURST),
    ("elves", names::WIREWOOD_SYMBIOTE, elves::SYMBIOTE_UNTAPS),
    (
        "elves",
        names::ALLOSAURUS_SHEPHERD,
        elves::SHEPHERD_PROTECTS,
    ),
    ("elves", names::VIBRANCE, elves::VIBRANCE_MODES),
    (
        "elves",
        names::COLLECTOR_OUPHE,
        elves::OUPHE_SHUTS_ARTIFACT_MANA,
    ),
    ("elves", names::TEMUR_SABERTOOTH, elves::SABERTOOTH_BOUNCES),
    ("shared", names::ISLAND, shared::DRAW),
    ("shared", names::MENTAL_NOTE, shared::MILL),
    ("shared", names::OUST, shared::RETURN_TO_TOP),
    ("shared", names::TIMETWISTER, shared::SHUFFLE),
    ("shared", names::TIMETWISTER, shared::SIMULTANEOUS_DRAW),
    ("shared", names::ISLAND, shared::FREE_MULLIGAN),
    ("shared", names::ISLAND, shared::DECKING),
    ("shared", names::SNAPCASTER_MAGE, shared::FLASHBACK),
    ("shared", names::ISLAND, shared::ISLAND),
    ("multiplayer", names::CONTROL_MAGIC, multiplayer::LEAVE),
    (
        "multiplayer",
        names::GRIZZLY_BEARS,
        multiplayer::ATTACK_TWO_PLAYERS,
    ),
    (
        "multiplayer",
        names::COMMAND_TOWER,
        multiplayer::COMMANDER_TAX,
    ),
    (
        "multiplayer",
        names::ARCANE_SIGNET,
        multiplayer::BOUNCED_COMMANDER,
    ),
    (
        "multiplayer",
        names::REKI_THE_HISTORY_OF_KAMIGAWA,
        multiplayer::DEAD_COMMANDER,
    ),
    (
        "multiplayer",
        names::GRISELBRAND,
        multiplayer::COMMANDER_DAMAGE,
    ),
];

/// The scenarios by the card that has the effect, as a card's own are listed
/// ([`crate::SCENARIOS`]).
pub fn by_card() -> impl Iterator<Item = (&'static str, &'static [Scenario])> {
    SCENARIOS
        .iter()
        .map(|&(_, card, scenarios)| (card, scenarios))
}
