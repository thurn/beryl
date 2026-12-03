// Generated from the card store by `just card header`: notes go below the end marker.
//! Urza's Saga
//! Enchantment Land — Urza's Saga
//!
//! (As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)
//! I — This Saga gains "{T}: Add {C}."
//! II — This Saga gains "{2}, {T}: Create a 0/0 colorless Construct artifact creature token with
//! 'This token gets +1/+1 for each artifact you control.'"
//! III — Search your library for an artifact card with mana cost {0} or {1}, put it onto the
//! battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::CONSTRUCT_ABILITY;

pub static CONSTRUCT: CardDef = Token::ConstructToken.abilities(&[CONSTRUCT_ABILITY]).card();

/// An artifact card with mana cost {0} or {1}, which is not a test of mana value: a card with no
/// mana cost, or with {X}, is not found.
const ARTIFACT_WITH_LOW_COST: Filter = Filter::All(&[
    Filter::Types(Types::ARTIFACT),
    Filter::ManaCostIs(&[ManaCost::generic(0), ManaCost::generic(1)]),
]);

pub static CARD: CardDef = Printed::UrzasSaga
    .abilities(&[
        Ability::chapter(1).effect(&modify(
            this(),
            &[Modification::grant(0)],
            Duration::Indefinite,
        )),
        Ability::chapter(2).effect(&modify(
            this(),
            &[Modification::grant(1)],
            Duration::Indefinite,
        )),
        Ability::chapter(3).effect(&sequence(&[search(
            you(),
            ARTIFACT_WITH_LOW_COST,
            Found::OntoBattlefield,
        )])),
    ])
    .grants(&[
        Ability::mana(Cost::TAP, ManaSet::one(ManaColor::Colorless)),
        Ability::activated(Cost::of(ManaCost::generic(2), &[CostPart::TAP]))
            .effect(&create_tokens(you(), &CONSTRUCT, 1)),
    ])
    .card()
    .creating(&[&CONSTRUCT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SAGA: &str = Card::UrzasSaga;
    const CONSTRUCT: &str = "Construct Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Urza's Saga gains a mana ability that pays for a spell")
            .interaction(&[Card::SpringleafDrum])
            .hand(P0, &[SAGA, Card::SpringleafDrum, Prop::Artifact])
            .actions(&[
                ME.plays(SAGA),
                ME.counters(SAGA, CounterKind::Lore, 1),
                stack(1),
                Resolve,
                // The mana is colorless: it pays for the Drum but not for a spell costing {W}.
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(Card::SpringleafDrum),
                Resolve,
                ME.tapped(SAGA, 1),
                ME.controls(Card::SpringleafDrum, 1),
            ]),
        Scenario::new("Urza's Saga gains an ability that makes a Construct counting artifacts")
            .hand(P0, &[SAGA])
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Prop::Vanilla])
            .actions(&[
                ME.plays(SAGA),
                ME.counters(SAGA, CounterKind::Lore, 1),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 2),
                Action::activate_granted(P0, SAGA, 1),
                Resolve,
                ME.tapped(Card::Mountain, 2),
                ME.controls(CONSTRUCT, 1),
                ME.token_pt(CONSTRUCT, 1, 1),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
        // After chapter II the untapped Saga has both abilities it gained. Its mana ability is
        // activated while a cost is paid, so with priority the Construct ability is the one
        // offered.
        Scenario::new("Urza's Saga offers its Construct ability after chapter II")
            .hand(P0, &[SAGA])
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Prop::Vanilla])
            .library(P0, &[Prop::Vanilla; 4])
            .actions(&[
                ME.plays(SAGA),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 2),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // After chapter II the Saga has two abilities to choose between. The Construct counts
        // itself and Mox Opal, grows as Lion's Eye Diamond enters, and shrinks back as the
        // Diamond is sacrificed: the client shows each change on the token's plaque.
        Scenario::new(
            "Urza's Saga makes a Construct that grows and shrinks as artifacts come and go",
        )
        .interaction(&[Card::MoxOpal, Card::LionsEyeDiamond])
        .hand(P0, &[SAGA, Card::MoxOpal, Card::LionsEyeDiamond])
        .battlefield(P0, &[Card::Mountain, Card::Mountain, Prop::Vanilla])
        .actions(&[
            ME.plays(SAGA),
            stack(1),
            Resolve,
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(3, TurnStep::Draw),
            ME.passes(),
            ME.counters(SAGA, CounterKind::Lore, 2),
            ME.casts(Card::MoxOpal),
            Resolve,
            Action::activate_granted(P0, SAGA, 1),
            Resolve,
            ME.token_pt(CONSTRUCT, 2, 2),
            ME.casts(Card::LionsEyeDiamond),
            Resolve,
            ME.token_pt(CONSTRUCT, 3, 3),
            ME.activates(Card::LionsEyeDiamond, 0),
            ME.chooses_color(Colors::RED),
            ME.has(Zone::Graveyard, Card::LionsEyeDiamond, 1),
            ME.token_pt(CONSTRUCT, 2, 2),
        ]),
        Scenario::new(
            "Urza's Saga fetches an artifact with mana cost zero or one, then is sacrificed",
        )
        .interaction(&[Card::ThoughtMonitor, Card::SpringleafDrum, Card::MoxOpal])
        .permanents(P0, &[Permanent::new(SAGA).counters(CounterKind::Lore, 2)])
        .library(
            P0,
            &[
                Card::ThoughtMonitor,
                Card::SpringleafDrum,
                Card::MoxOpal,
                Card::Island,
            ],
        )
        .at(5, P0, TurnStep::Draw)
        .actions(&[
            advance_to(5, TurnStep::Draw),
            ME.passes(),
            ME.counters(SAGA, CounterKind::Lore, 3),
            ME.picks_up_to(Card::MoxOpal),
            ME.controls(Card::MoxOpal, 1),
            ME.has(Zone::Graveyard, SAGA, 1),
        ]),
        Scenario::new("Urza's Saga finds nothing when no artifact costs zero or one")
            .interaction(&[Card::ThoughtMonitor])
            .permanents(P0, &[Permanent::new(SAGA).counters(CounterKind::Lore, 2)])
            .library(P0, &[Card::ThoughtMonitor, Card::Island])
            .at(5, P0, TurnStep::Draw)
            .actions(&[
                advance_to(5, TurnStep::Draw),
                ME.passes(),
                ME.controls(Card::ThoughtMonitor, 0),
                ME.has(Zone::Graveyard, SAGA, 1),
            ]),
            // Blood Moon makes the Saga a Mountain with none of its chapter abilities. A Saga with
        // no chapter abilities is not sacrificed however many lore counters it has, so the
        // three counters leave it on the battlefield.
        Scenario::new("Urza's Saga under Blood Moon is a Mountain and is not sacrificed")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[Card::BloodMoon])
            .permanents(P0, &[Permanent::new(SAGA).counters(CounterKind::Lore, 3)])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.has_subtype(SAGA, Subtype::Mountain, true),
                ME.controls(SAGA, 1),
                ME.has(Zone::Graveyard, SAGA, 0),
            ]),
        // The Needle stops the Construct ability, which is not a mana ability, and leaves the
        // mana ability alone. With two Mountains the Construct ability would be offered, as it
        // is without the Needle, so priority offers only passing and playing the Island.
        Scenario::new("Pithing Needle naming Urza's Saga stops the Construct ability")
            .interaction(&[Card::PithingNeedle])
            .hand(P0, &[SAGA, Card::PithingNeedle, Card::Island])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .library(P0, &[Prop::Vanilla; 4])
            .library(P1, &[Prop::Vanilla; 4])
            .actions(&[
                ME.plays(SAGA),
                stack(1),
                Resolve,
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(SAGA),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 2),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // The Saga's mana ability still pays for a spell: it is the only source here, and it
        // pays for the Needle's cost on the first turn and for the Drum's after chapter II.
        Scenario::new("Pithing Needle naming Urza's Saga leaves its mana ability")
            .interaction(&[Card::PithingNeedle, Card::SpringleafDrum])
            .hand(P0, &[SAGA, Card::PithingNeedle, Card::SpringleafDrum])
            .library(P0, &[Prop::Vanilla; 4])
            .library(P1, &[Prop::Vanilla; 4])
            .actions(&[
                ME.plays(SAGA),
                stack(1),
                Resolve,
                ME.casts(Card::PithingNeedle),
                ME.tapped(SAGA, 1),
                Resolve,
                ME.names(SAGA),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 2),
                ME.casts(Card::SpringleafDrum),
                ME.tapped(SAGA, 1),
                Resolve,
                ME.controls(Card::SpringleafDrum, 1),
            ]),
        // Stifle counters the chapter III ability as it waits on the stack. The Saga has its
        // third lore counter and no chapter ability left to wait for, so it is sacrificed, and
        // the library is never searched.
        Scenario::new("Stifle counters Urza's Saga chapter III and the Saga is sacrificed")
            .interaction(&[Card::Stifle, Card::MoxOpal])
            .permanents(P0, &[Permanent::new(SAGA).counters(CounterKind::Lore, 2)])
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::Stifle])
            .library(P0, &[Card::MoxOpal, Card::Island])
            .at(5, P0, TurnStep::Draw)
            .actions(&[
                advance_to(5, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 3),
                ME.casts(Card::Stifle),
                stack(0),
                ME.controls(Card::MoxOpal, 0),
                ME.has(Zone::Graveyard, SAGA, 1),
            ]),
];
}
