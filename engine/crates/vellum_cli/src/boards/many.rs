//! Boards whose prompt offers twenty or more choices.

use vellum_card_names::names::{
    AANGS_ICEBERG, ABHORRENT_OCULUS, BRUNA_THE_FADING_LIGHT, CAVES_OF_CHAOS_ADVENTURER,
    COUNTERSPELL, CURRENCY_CONVERTER, DAMN, DEMONIC_TUTOR, DOOMSDAY, ELITE_SPELLBINDER,
    FLOODFARM_VERGE, FOREST, GET_LOST, GISELA_THE_BROKEN_BLADE, ISLAND, JACE_THE_MIND_SCULPTOR,
    JACE_VRYNS_PRODIGY, LIFE_AND_LIMB, MALCOLM_ALLURING_SCOUNDREL, MANA_CRYPT, MANA_DRAIN,
    MANA_TITHE, MIND_TWIST, MOUNTAIN, OUST, PAINTERS_SERVANT, PLAINS, SNAPCASTER_MAGE, SWAMP,
    THUNDERTRAP_TRAINER, TRINKET_MAGE, WORLDGORGER_DRAGON,
};
use vellum_engine::TurnStep;
use vellum_scenario::{Action, P0, P1, Permanent, Scenario};

use super::shorthand::{ISLAND_, LANDS, PLAINS_};

/// Boards whose prompt offers twenty or more choices.
pub(super) const MANY: &[Scenario] = &[
    // Demonic Tutor's search of a library of thirty different cards: the chooser must offer all
    // thirty, and on a phone each must stay a target of its own or collapse into a browser.
    Scenario::new("choice-many-search")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[SWAMP, SWAMP])
        .hand(P0, &[DEMONIC_TUTOR])
        .library(
            P0,
            &[
                AANGS_ICEBERG,
                ABHORRENT_OCULUS,
                BRUNA_THE_FADING_LIGHT,
                CAVES_OF_CHAOS_ADVENTURER,
                COUNTERSPELL,
                CURRENCY_CONVERTER,
                DAMN,
                DOOMSDAY,
                ELITE_SPELLBINDER,
                FLOODFARM_VERGE,
                FOREST,
                GET_LOST,
                GISELA_THE_BROKEN_BLADE,
                ISLAND,
                JACE_THE_MIND_SCULPTOR,
                JACE_VRYNS_PRODIGY,
                LIFE_AND_LIMB,
                MALCOLM_ALLURING_SCOUNDREL,
                MANA_CRYPT,
                MANA_DRAIN,
                MANA_TITHE,
                MIND_TWIST,
                MOUNTAIN,
                OUST,
                PAINTERS_SERVANT,
                PLAINS,
                SNAPCASTER_MAGE,
                THUNDERTRAP_TRAINER,
                TRINKET_MAGE,
                WORLDGORGER_DRAGON,
            ],
        )
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, DEMONIC_TUTOR)]),
    // Oust with twelve creatures on each side, so twenty-four legal targets.
    Scenario::new("choice-many-target")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(THUNDERTRAP_TRAINER),
                Permanent::new(THUNDERTRAP_TRAINER),
                Permanent::new(JACE_VRYNS_PRODIGY),
                Permanent::new(MALCOLM_ALLURING_SCOUNDREL),
                PLAINS_,
                ISLAND_,
            ],
        )
        .hand(P0, &[OUST])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(THUNDERTRAP_TRAINER),
                Permanent::new(THUNDERTRAP_TRAINER),
                Permanent::new(WORLDGORGER_DRAGON),
                Permanent::new(GISELA_THE_BROKEN_BLADE),
            ],
        )
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, OUST)]),
];
