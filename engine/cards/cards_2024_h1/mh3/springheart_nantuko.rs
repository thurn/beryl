// Generated from the card store by `just card header`: notes go below the end marker.
//! Springheart Nantuko {1}{G}
//! Enchantment Creature — Insect Monk, 1/1
//!
//! Bestow {1}{G}
//! Enchanted creature gets +1/+1.
//! Landfall — Whenever a land you control enters, you may pay {1}{G} if this permanent is attached
//! to a creature you control. If you do, create a token that's a copy of that creature. If you
//! didn't create a token this way, create a 1/1 green Insect creature token.
// End of the generated card header.

use crate::prelude::*;

pub static INSECT: CardDef = Token::InsectToken.card();

/// "This permanent is attached to a creature you control".
const ATTACHED_TO_YOURS: Condition =
    Condition::Is(Objects::AttachedTo, Filter::All(&[creature(), yours()]));

/// "Create a token that's a copy of that creature", after paying.
const COPY: Effect = create_copy(you(), Objects::AttachedTo);
/// "If you do, create a token that's a copy of that creature".
const PAY_AND_COPY: Effect = sequence(&[
    may_pay(you(), mana("{1}{G}")),
    if_then(Condition::Did, &COPY),
]);
/// "If you didn't create a token this way, create a 1/1 green Insect creature token."
const MAKE_INSECT: Effect = create_tokens(you(), &INSECT, 1);

const LANDFALL: Effect = sequence(&[
    if_then(ATTACHED_TO_YOURS, &PAY_AND_COPY),
    if_then(Condition::Not(&Condition::Did), &MAKE_INSECT),
]);

const NANTUKO: Face = Printed::SpringheartNantuko
    .casting(&[CastingOption::Bestow(mana("{1}{G}"))])
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        }),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::A(Filter::All(&[land(), yours()])),
        ))
        .landfall()
        .effect(&LANDFALL),
    ]);

pub static CARD: CardDef =
    card(Card::SpringheartNantuko, &[NANTUKO, NANTUKO.bestowed()]).creating(&[&INSECT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::INSECT_TOKEN;

    const NANTUKO: &str = Card::SpringheartNantuko;
    const BEARS: &str = Card::GrizzlyBears;

    /// P0 casts Springheart Nantuko for its bestow cost.
    const BESTOWED: Action = Action::Cast {
        player: P0,
        card: NANTUKO,
        face: FaceIx::BESTOWED,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("bestowed Springheart Nantuko copies the enchanted creature on landfall")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    BEARS,
                ],
            )
            .hand(P0, &[NANTUKO, Card::Forest])
            .actions(&[
                BESTOWED,
                Resolve,
                ME.pt(BEARS, 3, 3),
                ME.plays(Card::Forest),
                Resolve,
                ME.yes(),
                ME.controls(BEARS, 2),
            ]),
        Scenario::new("declining the payment makes an Insect")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    BEARS,
                ],
            )
            .hand(P0, &[NANTUKO, Card::Forest])
            .actions(&[
                BESTOWED,
                Resolve,
                ME.plays(Card::Forest),
                Resolve,
                ME.no(),
                ME.controls(BEARS, 1),
                ME.token_pt(INSECT_TOKEN, 1, 1),
            ]),
        Scenario::new("Springheart Nantuko cast as a creature makes Insects")
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[NANTUKO, Card::Forest])
            .actions(&[
                ME.casts(NANTUKO),
                Resolve,
                ME.plays(Card::Forest),
                Resolve,
                ME.token_pt(INSECT_TOKEN, 1, 1),
            ]),
        Scenario::new("Springheart Nantuko stays when the enchanted creature dies")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    BEARS,
                ],
            )
            .hand(P0, &[NANTUKO])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                BESTOWED,
                Resolve,
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(BEARS),
                ME.creature(NANTUKO, true),
                ME.pt(NANTUKO, 1, 1),
            ]),
        Scenario::new("Springheart Nantuko whose target left resolves as a creature")
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    BEARS,
                ],
            )
            .hand(P0, &[NANTUKO])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                BESTOWED,
                THEM.casts(Prop::Removal),
                THEM.targets(BEARS),
                Resolve,
                ME.creature(NANTUKO, true),
            ]),
    ];
}
