// Generated from the card store by `just card header`: notes go below the end marker.
//! Veil of Summer {G}
//! Instant
//!
//! Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be
//! countered this turn. You and permanents you control gain hexproof from blue and from black until
//! end of turn. (You and they can't be the targets of blue or black spells or abilities your
//! opponents control.)
// End of the generated card header.

use crate::prelude::*;

const BLUE_OR_BLACK: Colors = Colors::BLUE.union(Colors::BLACK);

pub static CARD: CardDef = Printed::VeilOfSummer
    .abilities(&[Ability::spell().effect(&sequence(&[
        if_then(
            Condition::CastSpellOfColor(Players::EachOpponent, BLUE_OR_BLACK),
            &draw(you(), 1),
        ),
        change_rule(
            &RuleChange {
                players: you(),
                what: Governed::Counter(Objects::All {
                    zone: Zone::Stack,
                    filter: Filter::Any,
                }),
                when: When::Never,
            },
            Duration::EndOfTurn,
        ),
        change_rule(
            &RuleChange {
                players: you(),
                what: Governed::Player(PlayerRules::hexproof_from(BLUE_OR_BLACK)),
                when: When::AsUsual,
            },
            Duration::EndOfTurn,
        ),
        modify(
            permanents(Filter::Whose(&you())),
            &[Modification::AddKeywords(Keywords::hexproof_from(
                BLUE_OR_BLACK,
            ))],
            Duration::EndOfTurn,
        ),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VEIL: &str = Card::VeilOfSummer;
    const SETUP: Scenario = Scenario::setup()
        .battlefield(P0, &[Card::Forest])
        .hand(P0, &[VEIL])
        .library(P0, &[Card::Swamp, Card::Mountain]);

    pub const SCENARIOS: &[Scenario] = &[
        SETUP
            .titled("Veil of Summer draws after a black spell and protects the targeted player")
            .at(2, P1, TurnStep::PrecombatMain)
            .interaction(&[Card::Thoughtseize])
            .battlefield(P1, &[Card::Swamp])
            .hand(P1, &[Card::Thoughtseize])
            .actions(&[
                THEM.casts(Card::Thoughtseize),
                THEM.targets_player(ME),
                ME.casts(VEIL),
                Resolve,
                THEM.life(20),
                ME.has(Zone::Hand, Card::Swamp, 1),
                THEM.library_top(&[Card::Island]),
            ]),
        SETUP
            .titled("Veil of Summer draws only one card after two blue spells")
            .interaction(&[Card::Unsummon])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P1,
                &[Card::Island, Card::Island, Prop::Vanilla, Prop::Flier],
            )
            .hand(P1, &[Card::Unsummon, Card::Unsummon])
            .actions(&[
                THEM.casts(Card::Unsummon),
                THEM.targets(Prop::Vanilla),
                Resolve,
                THEM.casts(Card::Unsummon),
                ME.casts(VEIL),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                ME.has(Zone::Hand, Card::Swamp, 1),
                ME.library_top(&[Card::Mountain]),
            ]),
        SETUP
            .titled("Veil of Summer draws no card when no opponent has cast a spell")
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                ME.library_top(&[Card::Swamp, Card::Mountain]),
            ]),
        SETUP
            .titled("Veil of Summer draws no card after a red spell and leaves red targets legal")
            .interaction(&[Card::LightningBolt])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest, Prop::GreenCreature])
            .battlefield(P1, &[Card::Mountain, Card::Mountain])
            .hand(P1, &[Card::LightningBolt, Card::LightningBolt])
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets_player(ME),
                THEM.passes(),
                ME.casts(VEIL),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                Resolve,
                ME.life(17),
                THEM.casts(Card::LightningBolt),
                THEM.targets(Prop::GreenCreature),
                Resolve,
                ME.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
        SETUP
            .titled("Veil of Summer leaves green and white targets legal and draws no card")
            .interaction(&[Card::GiantGrowth, Card::SwordsToPlowshares])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest, Prop::GreenCreature])
            .battlefield(P1, &[Card::Forest, Card::Plains])
            .hand(P1, &[Card::GiantGrowth, Card::SwordsToPlowshares])
            .actions(&[
                THEM.casts(Card::GiantGrowth),
                THEM.passes(),
                ME.casts(VEIL),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                Resolve,
                ME.pt(Prop::GreenCreature, 5, 5),
                THEM.casts(Card::SwordsToPlowshares),
                Resolve,
                ME.has(Zone::Exile, Prop::GreenCreature, 1),
                ME.life(25),
            ]),
        SETUP
            .titled("Veil of Summer can be countered before it resolves")
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(VEIL),
                THEM.casts(Prop::Instant),
                ME.has(Zone::Graveyard, VEIL, 1),
                ME.library_top(&[Card::Swamp, Card::Mountain]),
                stack(0),
            ]),
        SETUP
            .titled("Veil of Summer protects a spell already targeted by Force of Will")
            .interaction(&[Card::ForceOfWill])
            .battlefield(P0, &[Card::Forest, Card::Island, Card::Island])
            .hand(P0, &[VEIL, Prop::Vanilla])
            .hand(P1, &[Card::ForceOfWill, Prop::UntargetedSpell])
            .actions(&[
                ME.casts(Prop::Vanilla),
                ME.passes(),
                Action::Cast {
                    player: P1,
                    card: Card::ForceOfWill,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.casts(VEIL),
                Resolve,
                ME.has(Zone::Hand, Card::Swamp, 1),
                Resolve,
                stack(1),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        SETUP
            .titled("Veil of Summer saves a spell and Mana Drain still adds mana")
            .interaction(&[Card::ManaDrain])
            .battlefield(P0, &[Card::Forest, Card::Island, Card::Island])
            .hand(P0, &[VEIL, Prop::Vanilla])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::ManaDrain])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.casts(Prop::Vanilla),
                THEM.casts(Card::ManaDrain),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.mana(ManaColor::Colorless, 2),
            ]),
        SETUP
            .titled("Veil of Summer leaves opposing spells open to counters")
            .battlefield(P0, &[Card::Forest, Card::Island, Card::Island])
            .hand(P0, &[VEIL, Prop::Instant])
            .battlefield(P1, &[Card::Swamp; 3])
            .hand(P1, &[Prop::FlashCreature])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.passes(),
                THEM.casts(Prop::FlashCreature),
                ME.casts(Prop::Instant),
                THEM.has(Zone::Graveyard, Prop::FlashCreature, 1),
            ]),
        SETUP
            .titled("Veil of Summer saves a permanent targeted by a black spell")
            .interaction(&[Card::Dismember])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest, Prop::Vanilla])
            .battlefield(P1, &[Card::Swamp; 3])
            .hand(P1, &[Card::Dismember])
            .actions(&[
                THEM.casts(Card::Dismember),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.casts(VEIL),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        SETUP
            .titled("Veil of Summer leaves the opponent open to black targeting")
            .interaction(&[Card::Thoughtseize])
            .battlefield(P0, &[Card::Forest, Card::Swamp])
            .hand(P0, &[VEIL, Card::Thoughtseize])
            .hand(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.casts(Card::Thoughtseize),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        SETUP
            .titled("Veil of Summer leaves opposing permanents open to blue targeting")
            .interaction(&[Card::Unsummon])
            .battlefield(P0, &[Card::Forest, Card::Island])
            .hand(P0, &[VEIL, Card::Unsummon])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.casts(Card::Unsummon),
                Resolve,
                THEM.has(Zone::Hand, Prop::Flier, 1),
            ]),
        SETUP
            .titled("Veil of Summer's permanent hexproof expires before the next upkeep")
            .interaction(&[Card::Unsummon])
            .permanents(P0, &[Permanent::new(Prop::Vanilla).tapped()])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Unsummon])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                advance_to(2, TurnStep::Upkeep),
                THEM.casts(Card::Unsummon),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
        SETUP
            .titled("Veil of Summer blocks opposing blue targets and allows your own")
            .interaction(&[Card::Unsummon])
            .battlefield(P0, &[Card::Forest, Card::Island, Prop::Vanilla])
            .hand(P0, &[VEIL, Card::Unsummon])
            .battlefield(P1, &[Card::Island, Prop::Flier])
            .hand(P1, &[Card::Unsummon])
            .actions(&[
                ME.casts(VEIL),
                Resolve,
                ME.passes(),
                THEM.casts(Card::Unsummon),
                Resolve,
                THEM.has(Zone::Hand, Prop::Flier, 1),
                ME.controls(Prop::Vanilla, 1),
                ME.casts(Card::Unsummon),
                Resolve,
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
    ];
}
