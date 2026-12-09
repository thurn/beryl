//! Boards of attacks and blocks, and the games they end.

use vellum_card_names::names::{
    ABHORRENT_OCULUS, ADELINE_RESPLENDENT_CATHAR, BEZA_THE_BOUNDING_SPRING, COUNTERSPELL,
    CURRENCY_CONVERTER, DAUTHI_VOIDWALKER, ELITE_SPELLBINDER, GEIST_OF_THE_MOORS, GRIZZLY_BEARS,
    ISLAND, JACE_THE_MIND_SCULPTOR, JACE_VRYNS_PRODIGY, JACE_WIELDER_OF_MYSTERIES,
    KAITO_BANE_OF_NIGHTMARES, MALCOLM_ALLURING_SCOUNDREL, MUTAVAULT, ORNITHOPTER,
    OVERLORD_OF_THE_MISTMOORS, PLAINS, POLLUTED_DELTA, SEACHROME_COAST, SNAPCASTER_MAGE,
    STAFF_OF_THE_STORYTELLER, STOCK_UP, SUBTLETY, SWAMP, SWIFT_RECONFIGURATION,
    TEFERI_HERO_OF_DOMINARIA, THE_WANDERING_EMPEROR, TRINKET_MAGE, TUNDRA, WETLAND_SAMBAR,
};
use vellum_engine::{DecisionKind, TurnStep};
use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};

use super::shorthand::{INSECT_TOKEN, ISLAND_, LANDS, PLAINS_, cast_with_option, choose};

/// The human's hand on the ninjutsu boards: Kaito, Bane of Nightmares, whose ninjutsu the two
/// Islands and the Swamp beside their attackers pay for.
const NINJA_HAND: &[&str] = &[KAITO_BANE_OF_NIGHTMARES];
const SWAMP_: Permanent = Permanent::new(SWAMP);

/// Boards of attacks and blocks, and the games they end.
pub(super) const COMBAT: &[Scenario] = &[
    Scenario::new("shadow-blockers")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[DAUTHI_VOIDWALKER, SWAMP])
        .battlefield(P1, &[DAUTHI_VOIDWALKER, GRIZZLY_BEARS, ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[choose(P0, DecisionKind::Attacker, DAUTHI_VOIDWALKER)]),
    // The human attacks with three creatures and the opponent blocks one, so that after
    // blockers either of the two unblocked attackers can pay the ninjutsu cost of Kaito, Bane
    // of Nightmares in hand, and the blocked one cannot.
    Scenario::new("ninjutsu")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(WETLAND_SAMBAR),
                Permanent::new(GRIZZLY_BEARS),
                Permanent::new(ORNITHOPTER),
                ISLAND_,
                ISLAND_,
                SWAMP_,
            ],
        )
        .hand(P0, NINJA_HAND)
        .library(P0, LANDS)
        .permanents(P1, &[Permanent::new(GEIST_OF_THE_MOORS), ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            choose(P0, DecisionKind::Attacker, WETLAND_SAMBAR),
            choose(P0, DecisionKind::Attacker, GRIZZLY_BEARS),
            // The last creature that may attack ends the declaration.
            choose(P0, DecisionKind::Attacker, ORNITHOPTER),
            choose(P1, DecisionKind::Blocker, GEIST_OF_THE_MOORS),
            choose(P1, DecisionKind::BlockTarget, ORNITHOPTER),
        ]),
    // The human's one attacker attacks the opponent's planeswalker, so that Kaito, Bane of
    // Nightmares' ninjutsu puts him onto the battlefield attacking that planeswalker.
    Scenario::new("ninjutsu-planeswalker")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[Permanent::new(WETLAND_SAMBAR), ISLAND_, ISLAND_, SWAMP_],
        )
        .hand(P0, NINJA_HAND)
        .library(P0, LANDS)
        .permanents(
            P1,
            &[Permanent::new(JACE_THE_MIND_SCULPTOR), ISLAND_, PLAINS_],
        )
        .library(P1, LANDS)
        .actions(&[
            choose(P0, DecisionKind::Attacker, WETLAND_SAMBAR),
            choose(P0, DecisionKind::AttackTarget, JACE_THE_MIND_SCULPTOR),
        ]),
    // Eight lands, two of them Mutavaults, enough that same-named lands pile (exception 5 in
    // `docs/ui-conventions.md`). The human makes one Mutavault a 2/2 creature until end of
    // turn, paying with an Island, so it stands in the creatures' row apart from its twin. On
    // the opponent's turn it is a land again and piles with the other Mutavault.
    Scenario::new("animated-land")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(
            P0,
            &[
                MUTAVAULT, MUTAVAULT, ISLAND, ISLAND, ISLAND, PLAINS, PLAINS, PLAINS,
            ],
        )
        .library(P0, LANDS)
        .battlefield(P1, &[ISLAND, PLAINS, MUTAVAULT])
        .library(P1, LANDS)
        .actions(&[Action::activate(P0, MUTAVAULT, 1)]),
    // The opponent attacks with Beza, the Bounding Spring into a human at 3 life with nothing
    // to block it, and the game ends on its damage. The opponent has a graveyard and an exile
    // pile, which the way back to the result must stay clear of.
    Scenario::new("game-over")
        .at(3, P0, TurnStep::PrecombatMain)
        .life(P0, 3)
        .permanents(P0, &[PLAINS_, ISLAND_])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[Permanent::new(BEZA_THE_BOUNDING_SPRING), PLAINS_, ISLAND_],
        )
        .graveyard(P1, &[STOCK_UP])
        .exile(P1, &[MALCOLM_ALLURING_SCOUNDREL])
        .library(P1, LANDS)
        .actions(&[
            // The one creature that may attack ends the declaration.
            choose(P1, DecisionKind::Attacker, BEZA_THE_BOUNDING_SPRING),
        ]),
    // Jace draws from an empty library, causing his controller to lose the game.
    Scenario::new("game-over-library")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[Permanent::new(JACE_THE_MIND_SCULPTOR), ISLAND_, PLAINS_],
        )
        .library(P0, &[])
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[Action::activate(P0, JACE_THE_MIND_SCULPTOR, 1)]),
    // Adeline, Resplendent Cathar and Overlord of the Mistmoors attack together, and each
    // has a trigger for it, which their controller orders: the longest names among the cards
    // whose triggers wait together.
    Scenario::new("order-long")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(ADELINE_RESPLENDENT_CATHAR),
                Permanent::new(OVERLORD_OF_THE_MISTMOORS),
                PLAINS_,
                PLAINS_,
            ],
        )
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            choose(P0, DecisionKind::Attacker, ADELINE_RESPLENDENT_CATHAR),
            // The last creature that may attack ends the declaration.
            choose(P0, DecisionKind::Attacker, OVERLORD_OF_THE_MISTMOORS),
        ]),
    // The opponent's Jace, Wielder of Mysteries mills their own last two cards with his +1,
    // and its draw from the empty library wins them the game instead.
    Scenario::new("game-over-jace")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[ISLAND_, PLAINS_])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[Permanent::new(JACE_WIELDER_OF_MYSTERIES), ISLAND_, PLAINS_],
        )
        .library(P1, &[ISLAND, PLAINS])
        .actions(&[
            Action::activate(P1, JACE_WIELDER_OF_MYSTERIES, 1),
            Action::answer(P1, DecisionKind::Target, Pick::Player { player: P1 }),
        ]),
    // Six permanents a side, the last face down (the human's tapped): the human's quiet turn,
    // then Trinket Mage, second in its row, blocks Beza, first in hers.
    Scenario::new("combat-blockers")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(JACE_VRYNS_PRODIGY),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                Permanent::new(CURRENCY_CONVERTER),
                Permanent::new(COUNTERSPELL).face_down().tapped(),
                PLAINS_,
                ISLAND_,
                PLAINS_,
                ISLAND_,
                Permanent::new(TUNDRA),
            ],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(BEZA_THE_BOUNDING_SPRING),
                Permanent::new(SUBTLETY),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                Permanent::new(CURRENCY_CONVERTER),
                Permanent::new(STOCK_UP).face_down(),
                PLAINS_,
                ISLAND_,
                PLAINS_,
                ISLAND_,
                Permanent::new(SEACHROME_COAST),
            ],
        )
        .library(P1, LANDS)
        .actions(&[
            Action::answer(P0, DecisionKind::Attacker, Pick::Done),
            choose(P1, DecisionKind::Attacker, BEZA_THE_BOUNDING_SPRING),
            Action::answer(P1, DecisionKind::Attacker, Pick::Done),
            choose(P0, DecisionKind::Blocker, TRINKET_MAGE),
            Action::answer(P0, DecisionKind::Blocker, Pick::Done),
        ]),
    // Overlord of the Mistmoors' Insects join Elite Spellbinder and Malcolm in an attack two
    // turns on, while Snapcaster Mage stays home.
    Scenario::new("combat-declare")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(MALCOLM_ALLURING_SCOUNDREL),
                Permanent::new(SNAPCASTER_MAGE),
                PLAINS_,
                PLAINS_,
                PLAINS_,
                PLAINS_,
                ISLAND_,
                ISLAND_,
            ],
        )
        .hand(P0, &[OVERLORD_OF_THE_MISTMOORS])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                PLAINS_,
                ISLAND_,
                ISLAND_,
            ],
        )
        .library(P1, LANDS)
        .actions(&[
            cast_with_option(P0, OVERLORD_OF_THE_MISTMOORS),
            Action::answer(P0, DecisionKind::Attacker, Pick::Done),
            // In the order the page sends them: by slot.
            choose(P0, DecisionKind::Attacker, MALCOLM_ALLURING_SCOUNDREL),
            choose(P0, DecisionKind::Attacker, ELITE_SPELLBINDER),
            choose(P0, DecisionKind::Attacker, INSECT_TOKEN),
            choose(P0, DecisionKind::Attacker, INSECT_TOKEN),
            Action::answer(P0, DecisionKind::Attacker, Pick::Done),
        ]),
    // A crowded table: Snapcaster Mage and Trinket Mage block Beza, Jace, Vryn's Prodigy
    // blocks Trinket Mage, and Subtlety flies over.
    Scenario::new("combat-double-block")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(JACE_VRYNS_PRODIGY),
                Permanent::new(ABHORRENT_OCULUS),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                Permanent::new(CURRENCY_CONVERTER),
                Permanent::new(JACE_THE_MIND_SCULPTOR),
                PLAINS_,
                ISLAND_,
                PLAINS_,
                ISLAND_,
                Permanent::new(TUNDRA),
                Permanent::new(SEACHROME_COAST),
            ],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(BEZA_THE_BOUNDING_SPRING),
                Permanent::new(SUBTLETY),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(STAFF_OF_THE_STORYTELLER),
                Permanent::new(CURRENCY_CONVERTER),
                Permanent::new(TEFERI_HERO_OF_DOMINARIA),
                PLAINS_,
                ISLAND_,
                PLAINS_,
                ISLAND_,
                Permanent::new(TUNDRA),
                Permanent::new(SEACHROME_COAST),
            ],
        )
        .library(P1, LANDS)
        .actions(&[
            choose(P1, DecisionKind::Attacker, BEZA_THE_BOUNDING_SPRING),
            Action::answer(P1, DecisionKind::AttackTarget, Pick::DefendingPlayer),
            choose(P1, DecisionKind::Attacker, SUBTLETY),
            Action::answer(P1, DecisionKind::AttackTarget, Pick::DefendingPlayer),
            choose(P1, DecisionKind::Attacker, TRINKET_MAGE),
            Action::answer(P1, DecisionKind::AttackTarget, Pick::DefendingPlayer),
            Action::answer(P1, DecisionKind::Attacker, Pick::Done),
            choose(P0, DecisionKind::Blocker, SNAPCASTER_MAGE),
            choose(P0, DecisionKind::BlockTarget, BEZA_THE_BOUNDING_SPRING),
            choose(P0, DecisionKind::Blocker, TRINKET_MAGE),
            choose(P0, DecisionKind::BlockTarget, BEZA_THE_BOUNDING_SPRING),
            choose(P0, DecisionKind::Blocker, JACE_VRYNS_PRODIGY),
            choose(P0, DecisionKind::BlockTarget, TRINKET_MAGE),
            Action::answer(P0, DecisionKind::Blocker, Pick::Done),
        ]),
    // Snapcaster Mage attacks a player who controls The Wandering Emperor, so the engine asks
    // what it attacks.
    Scenario::new("attack-past-walker")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(SNAPCASTER_MAGE), ISLAND_, PLAINS_])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[Permanent::new(THE_WANDERING_EMPEROR), ISLAND_, PLAINS_],
        )
        .library(P1, LANDS)
        .actions(&[choose(P0, DecisionKind::Attacker, SNAPCASTER_MAGE)]),
    // Adeline attacks a player who controls The Wandering Emperor: her trigger's Human, made
    // attacking, asks what it attacks.
    Scenario::new("attack-token")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[Permanent::new(ADELINE_RESPLENDENT_CATHAR), PLAINS_, PLAINS_],
        )
        .library(P0, LANDS)
        .permanents(
            P1,
            &[Permanent::new(THE_WANDERING_EMPEROR), ISLAND_, PLAINS_],
        )
        .library(P1, LANDS)
        .actions(&[choose(
            P0,
            DecisionKind::Attacker,
            ADELINE_RESPLENDENT_CATHAR,
        )]),
    // Swift Reconfiguration makes Jace, Vryn's Prodigy a Vehicle with crew 5, which three
    // creatures of power 2, 2 and 3 may crew. The fixture shows the second pick after
    // Snapcaster Mage is tapped.
    Scenario::new("crew")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(JACE_VRYNS_PRODIGY),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(ELITE_SPELLBINDER),
                PLAINS_,
            ],
        )
        .hand(P0, &[SWIFT_RECONFIGURATION])
        .library(P0, LANDS)
        .permanents(P1, &[ISLAND_, PLAINS_])
        .library(P1, LANDS)
        .actions(&[
            Action::cast(P0, SWIFT_RECONFIGURATION),
            choose(P0, DecisionKind::Target, JACE_VRYNS_PRODIGY),
            Action::activate_granted(P0, JACE_VRYNS_PRODIGY, 0),
            choose(P0, DecisionKind::ChooseObject, SNAPCASTER_MAGE),
        ]),
    // Beza attacks while the opponent activates Polluted Delta during combat, losing 1 life
    // while the Combat banner is up.
    Scenario::new("combat-life-change")
        .at(4, P1, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(ELITE_SPELLBINDER), PLAINS_])
        .library(P0, LANDS)
        .permanents(
            P1,
            &[
                Permanent::new(BEZA_THE_BOUNDING_SPRING),
                Permanent::new(POLLUTED_DELTA),
                ISLAND_,
            ],
        )
        .library(P1, LANDS)
        .actions(&[
            choose(P1, DecisionKind::Attacker, BEZA_THE_BOUNDING_SPRING),
            Action::activate(P1, POLLUTED_DELTA, 0),
            Action::answer(P1, DecisionKind::ChooseUpTo, Pick::Done),
        ]),
];
