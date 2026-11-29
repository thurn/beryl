// Generated from the card store by `just card header`: notes go below the end marker.
//! High Tide {U}
//! Instant
//!
//! Until end of turn, whenever a player taps an Island for mana, that player adds an additional
//! {U}.
// End of the generated card header.

use crate::prelude::*;

static EXTRA_BLUE: ManaChange = ManaChange::Adds {
    tapped: Tapped::A(Filter::Subtype(Subtype::Island)),
    added: Added::Of(ManaSet::one(ManaColor::Blue)),
};

static EFFECT: Effect = change_mana(&EXTRA_BLUE, Duration::EndOfTurn);

pub static CARD: CardDef = Printed::HighTide
    .abilities(&[Ability::spell().effect(&EFFECT)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HIGH_TIDE: &str = Card::HighTide;
    const HACK: &str = Card::MagicalHack;
    const ISLAND: TextWord = TextWord::LandType(Subtype::Island);
    const SWAMP: TextWord = TextWord::LandType(Subtype::Swamp);

    pub const SCENARIOS: &[Scenario] = &[
        // Magical Hack changes "Island" to "Swamp" on the High Tide spell before it resolves, so
        // Swamps add the additional {U} and Islands add none. The Swamp alone pays {1}{U}
        // ({B} and {U}) and the third Island stays untapped.
        Scenario::new(
            "High Tide with \"Island\" changed to \"Swamp\" doubles Swamps and not Islands",
        )
        .interaction(&[Card::MagicalHack])
        .battlefield(P0, &[Card::Island, Card::Island, Card::Island, Card::Swamp])
        .hand(P0, &[HIGH_TIDE, HACK, Prop::Vanilla])
        .actions(&[
            ME.casts(HIGH_TIDE),
            ME.casts(HACK),
            ME.targets(HIGH_TIDE),
            Resolve,
            ME.chooses_word(ISLAND),
            ME.chooses_word(SWAMP),
            Resolve,
            ME.casts(Prop::Vanilla),
            Resolve,
            ME.controls(Prop::Vanilla, 1),
            ME.tapped(Card::Swamp, 1),
            ME.tapped(Card::Island, 2),
            ME.mana(ManaColor::Blue, 0),
            ME.mana(ManaColor::Black, 0),
        ]),
        // The effect starts when High Tide resolves ([CR 106.12]): Islands tapped for mana to
        // cast a spell that is still on the stack added nothing extra, so no mana floats then,
        // and an Island tapped afterwards adds the additional {U}.
        //
        // [CR 106.12]: https://yawgatog.com/resources/magic-rules/#R10612
        Scenario::new(
            "High Tide cast in response adds nothing for Islands tapped before it resolved",
        )
        .battlefield(P0, &[Card::Island; 4])
        .hand(P0, &[HIGH_TIDE, Prop::Vanilla, Prop::Equipment])
        .actions(&[
            ME.casts(Prop::Vanilla),
            ME.casts(HIGH_TIDE),
            stack(2),
            ME.mana(ManaColor::Blue, 0),
            Resolve,
            ME.mana(ManaColor::Blue, 0),
            Resolve,
            ME.controls(Prop::Vanilla, 1),
            ME.casts(Prop::Equipment),
            ME.mana(ManaColor::Blue, 1),
            Resolve,
            ME.controls(Prop::Equipment, 1),
            ME.tapped(Card::Island, 4),
        ]),
        // Blood Moon makes a nonbasic land a Mountain with no other land type, so it is not an
        // Island and High Tide adds nothing for it: only {R} is made, and it pays the {1}.
        Scenario::new("High Tide adds nothing for a nonbasic land under Blood Moon")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[Card::BloodMoon, Card::Island, Prop::NonbasicLand])
            .hand(P0, &[HIGH_TIDE, Prop::Equipment])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
                ME.tapped(Prop::NonbasicLand, 1),
                ME.mana(ManaColor::Blue, 0),
                ME.mana(ManaColor::Red, 0),
            ]),
        // Time Spiral untaps the lands, and High Tide, which lasts until end of turn, still
        // applies: an Island tapped again makes {U}{U}, so one Equipment is paid and the other
        // is cast from the {U} left over. Three Islands make the {4}{U}{U} of Time Spiral.
        Scenario::new("High Tide makes untapped Islands add two each again after Time Spiral")
            .interaction(&[Card::TimeSpiral])
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[HIGH_TIDE, Card::TimeSpiral])
            .library(P0, &[Prop::Equipment; 16])
            .library(P1, &[Prop::Equipment; 10])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.casts(Card::TimeSpiral),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.picks_up_to(Card::Island),
                ME.picks_up_to(Card::Island),
                ME.picks_up_to(Card::Island),
                ME.tapped(Card::Island, 0),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.mana(ManaColor::Blue, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 2),
                ME.tapped(Card::Island, 1),
                ME.mana(ManaColor::Blue, 0),
            ]),
        // A mana change is not an ability on the stack ([CR 605.3b]), so with the Equipment as
        // the only object on the stack Stifle has no target: only passing is offered, though
        // {U} is floating to pay for it.
        //
        // [CR 605.3b]: https://yawgatog.com/resources/magic-rules/#R6053b
        Scenario::new("Stifle has no target while a land is tapped under High Tide")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::Island; 3])
            .hand(P0, &[HIGH_TIDE, Prop::Equipment, Card::Stifle])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.casts(Prop::Equipment),
                stack(1),
                ME.mana(ManaColor::Blue, 1),
                ME.deciding(DecisionKind::Priority, 1),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        // The {U} left over from one spell pays for a second in the same step.
        Scenario::new("High Tide's extra {U} pays for a second spell in the same step")
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[HIGH_TIDE, Prop::Equipment, Prop::Equipment])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.casts(Prop::Equipment),
                Resolve,
                ME.mana(ManaColor::Blue, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.mana(ManaColor::Blue, 0),
                ME.controls(Prop::Equipment, 2),
                ME.tapped(Card::Island, 2),
            ]),
        // Unspent mana empties as the step ends ([CR 500.5]), so the {U} left over is gone in
        // the next step and the second Equipment cannot be cast with the Island that is left.
        //
        // [CR 500.5]: https://yawgatog.com/resources/magic-rules/#R5005
        Scenario::new("High Tide's extra {U} is gone in the next step")
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[HIGH_TIDE, Prop::Equipment])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.casts(Prop::Equipment),
                Resolve,
                ME.mana(ManaColor::Blue, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.mana(ManaColor::Blue, 0),
            ]),
        // The effect applies to an Island that entered after High Tide resolved: the Island
        // played here makes {U}{U}, so the Equipment leaves {U} floating.
        Scenario::new("High Tide adds {U} for an Island that entered after it resolved")
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[HIGH_TIDE, Prop::Equipment, Card::Island])
            .actions(&[
                ME.casts(HIGH_TIDE),
                Resolve,
                ME.plays(Card::Island),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
                ME.mana(ManaColor::Blue, 1),
            ]),
    ];
}
