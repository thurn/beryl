// Generated from the card store by `just card header`: notes go below the end marker.
//! Emrakul, the Aeons Torn {15}
//! Legendary Creature — Eldrazi, 15/15
//!
//! This spell can't be countered.
//! When you cast this spell, take an extra turn after this one.
//! Flying, protection from spells that are one or more colors, annihilator 6
//! When Emrakul is put into a graveyard from anywhere, its owner shuffles their graveyard into
//! their library.
// End of the generated card header.

use crate::prelude::*;

/// "This spell can't be countered."
static CANT_BE_COUNTERED: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::Counter(Objects::This),
    when: When::Never,
};

/// "This creature has protection from spells that are one or more colors."
static PROTECTION: LayerSpec = LayerSpec {
    affected: this(),
    condition: None,
    modifications: &[Modification::AddProtection(Protection::From(
        SourceClass::ColoredSpells,
    ))],
};

/// Its owner, whoever that is, shuffles their graveyard into their library, wherever the card
/// came from.
static OWNER: Players = owner_of(Objects::This);

pub static CARD: CardDef = Printed::EmrakulTheAeonsTorn
    .keywords(Keywords::FLYING)
    .abilities(&[
        Ability::rule_change(&CANT_BE_COUNTERED),
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .effect(&extra_turn(you())),
        Ability::static_ability(&PROTECTION),
        Ability::annihilator(6),
        Ability::triggered(&Trigger::put_into_graveyard(Players::EachPlayer, None))
            .in_graveyard()
            .effect(&shuffle_into(OWNER, graveyard_of(&OWNER))),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EMRAKUL: &str = Card::EmrakulTheAeonsTorn;

    /// P0 controls an Emrakul that can attack.
    const ATTACKER: Scenario = Scenario::setup().permanents(P0, &[Permanent::new(EMRAKUL)]);

    pub const SCENARIOS: &[Scenario] = &[
        // The cast trigger resolves first and the extra turn is P0's own (P0 draws at the start
        // of turn 2). Emrakul can't be countered: P1's Counterspell resolves and does nothing.
        Scenario::new("Emrakul can't be countered and its cast gives an extra turn")
            .battlefield(P0, &[Card::Plains; 15])
            .hand(P0, &[EMRAKUL])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(EMRAKUL),
                THEM.casts(Prop::Instant),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Instant, 1),
                Resolve,
                ME.controls(EMRAKUL, 1),
                advance_to(2, TurnStep::PrecombatMain),
                ME.has_cards(Zone::Hand, 1),
            ]),
        // Annihilator 6 against eight permanents leaves two.
        ATTACKER
            .battlefield(P1, &[Card::Plains; 8])
            .titled("Annihilator 6 against eight permanents leaves two")
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(EMRAKUL),
                Resolve,
                THEM.controls(Card::Plains, 2),
            ]),
        // Against four permanents, annihilator takes all of them.
        ATTACKER
            .battlefield(P1, &[Card::Plains; 4])
            .titled("Annihilator 6 against four permanents leaves none")
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(EMRAKUL),
                Resolve,
                THEM.controls(Card::Plains, 0),
            ]),
        // The defender chooses which six of seven different permanents to sacrifice: the
        // permanents are not interchangeable, so the choice is asked, and one is left.
        ATTACKER
            .battlefield(
                P1,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Swamp,
                    Card::Mountain,
                    Card::Forest,
                    Prop::Flier,
                    Prop::Vanilla,
                ],
            )
            .titled("Annihilator 6 lets the defender choose six of seven different permanents")
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(EMRAKUL),
                Resolve,
                THEM.picks(Card::Plains),
                THEM.picks(Card::Island),
                THEM.picks(Card::Swamp),
                THEM.picks(Card::Mountain),
                THEM.picks(Card::Forest),
                THEM.picks(Prop::Flier),
                THEM.controls(Prop::Vanilla, 1),
                THEM.controls(Card::Plains, 0),
            ]),
        // The defending player's own Emrakul is sacrificed to annihilator. Its owner shuffles
        // their graveyard, the Plains and the Flier in it too, into their library.
        ATTACKER
            .battlefield(P1, &[EMRAKUL, Card::Plains, Card::Plains])
            .titled("Emrakul sacrificed from the battlefield shuffles its owner's graveyard away")
            .graveyard(P1, &[Prop::Flier])
            .library(P1, &[Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(EMRAKUL),
                Resolve,
                Resolve,
                THEM.has_cards(Zone::Graveyard, 0),
                THEM.has_cards(Zone::Library, 5),
            ]),
        // Milled, Emrakul shuffles its owner's graveyard into the library: the Flier, the
        // Plains milled with it, Emrakul itself and Mental Note, which has finished resolving
        // and drawn the Island by then.
        Scenario::new("Emrakul milled shuffles the graveyard into the library")
            .interaction(&[Card::MentalNote])
            .library(P0, &[EMRAKUL, Card::Plains, Card::Island])
            .graveyard(P0, &[Prop::Flier])
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::MentalNote])
            .actions(&[
                ME.casts(Card::MentalNote),
                Resolve,
                Resolve,
                ME.has_cards(Zone::Graveyard, 0),
                ME.has_cards(Zone::Library, 4),
                ME.has_cards(Zone::Hand, 1),
            ]),
        // Show and Tell puts Emrakul onto the battlefield without casting it, so its cast
        // trigger never happens: the next turn is the opponent's, who draws.
        Scenario::new("Show and Tell with Emrakul gives no extra turn")
            .interaction(&[Card::ShowAndTell])
            .hand(P0, &[Card::ShowAndTell, EMRAKUL])
            .battlefield(P0, &[Card::Island; 3])
            .actions(&[
                ME.casts(Card::ShowAndTell),
                ME.picks_up_to(EMRAKUL),
                ME.controls(EMRAKUL, 1),
                advance_to(2, TurnStep::PrecombatMain),
                ME.has_cards(Zone::Hand, 0),
                THEM.has_cards(Zone::Hand, 1),
            ]),
        // Rest in Peace exiles Emrakul instead of putting it into the graveyard, so its
        // graveyard trigger does not happen and the library keeps no shuffled-in cards.
        Scenario::new("Emrakul milled under Rest in Peace is exiled and does not trigger")
            .interaction(&[Card::MentalNote, Card::RestInPeace])
            .library(P0, &[EMRAKUL, Card::Plains, Card::Island])
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::RestInPeace])
            .hand(P0, &[Card::MentalNote])
            .actions(&[
                ME.casts(Card::MentalNote),
                Resolve,
                ME.has(Zone::Exile, EMRAKUL, 1),
                ME.has_cards(Zone::Graveyard, 0),
                ME.has_cards(Zone::Library, 0),
                ME.has_cards(Zone::Hand, 1),
            ]),
        // Force of Will targets Emrakul and resolves, but "counter target spell" does nothing
        // to a spell that can't be countered.
        Scenario::new("Force of Will targeting Emrakul resolves and does not counter it")
            .interaction(&[Card::ForceOfWill])
            .battlefield(P0, &[Card::Plains; 15])
            .hand(P0, &[EMRAKUL])
            .battlefield(P1, &[Card::Island; 5])
            .hand(P1, &[Card::ForceOfWill])
            .actions(&[
                ME.casts(EMRAKUL),
                THEM.casts(Card::ForceOfWill),
                Resolve,
                THEM.has(Zone::Graveyard, Card::ForceOfWill, 1),
                Resolve,
                ME.controls(EMRAKUL, 1),
            ]),
        // Protection from spells that are one or more colors: P0's white sorcery, which targets
        // a creature, can only be aimed at P1's other creature, and Emrakul stays.
        Scenario::new("A colored spell can't target Emrakul")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Sorcery])
            .battlefield(P1, &[EMRAKUL, Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Sorcery),
                Resolve,
                THEM.controls(EMRAKUL, 1),
                THEM.has(Zone::Library, Prop::Vanilla, 1),
            ]),
        // A colorless spell isn't a colored spell, so it may target Emrakul.
        Scenario::new("A colorless spell can target Emrakul")
            .interaction(&[Card::SpatialContortion, Card::AncientTomb])
            .battlefield(P0, &[Card::AncientTomb])
            .hand(P0, &[Card::SpatialContortion])
            .battlefield(P1, &[EMRAKUL])
            .actions(&[
                ME.casts(Card::SpatialContortion),
                Resolve,
                THEM.pt(EMRAKUL, 18, 12),
            ]),
        // The protection is from spells only: a colored permanent's triggered ability may
        // target Emrakul.
        Scenario::new("A colored permanent's triggered ability can target Emrakul")
            .interaction(&[Card::OrcishBowmasters])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .hand(P0, &[Card::OrcishBowmasters])
            .battlefield(P1, &[EMRAKUL])
            .actions(&[
                ME.casts(Card::OrcishBowmasters),
                Resolve,
                ME.targets(EMRAKUL),
                Resolve,
                THEM.controls(EMRAKUL, 1),
            ]),
        // A colored permanent's activated ability may target Emrakul too.
        Scenario::new("A colored permanent's activated ability can target Emrakul")
            .interaction(&[Card::MotherOfRunes])
            .battlefield(P0, &[Card::MotherOfRunes, EMRAKUL])
            .actions(&[
                ME.activates(Card::MotherOfRunes, 0),
                ME.targets(EMRAKUL),
                ME.chooses_color(Colors::RED),
                ME.tapped(Card::MotherOfRunes, 1),
            ]),
    ];
}
