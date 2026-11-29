// Generated from the card store by `just card header`: notes go below the end marker.
//! Reflecting Pool
//! Land
//!
//! {T}: Add one mana of any type that a land you control could produce.
// End of the generated card header.

use crate::prelude::*;

static LAND_YOU_CONTROL_PARTS: &[Filter] =
    &[Filter::Types(Types::LAND), Filter::Whose(&Players::You)];
static LAND_YOU_CONTROL: Filter = Filter::All(LAND_YOU_CONTROL_PARTS);
static TERMS: [Term; 1] = [Term::could_produce(&LAND_YOU_CONTROL)];

pub static CARD: CardDef = Printed::ReflectingPool
    .abilities(&[Ability::mana_of(Cost::TAP, &TERMS)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // Only lands its controller controls count (CR 106.7 reads "a land you control"):
        // an opponent's Forest and Mountain give the Pool nothing, so tapping it adds no mana.
        Scenario::new("Reflecting Pool makes nothing of an opponent's lands of other types")
            .battlefield(P0, &[Card::ReflectingPool])
            .battlefield(P1, &[Card::Forest, Card::Mountain])
            .actions(&[
                ME.activates(Card::ReflectingPool, 0),
                ME.tapped(Card::ReflectingPool, 1),
                ME.mana(ManaColor::Green, 0),
                ME.mana(ManaColor::Red, 0),
                ME.mana(ManaColor::Blue, 0),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        // Blood Moon makes the Pool a Mountain that has lost its ability, so it taps for {R}
        // by its land type. Alone it would make nothing, so the Equipment's {1} shows that it
        // is a Mountain and not a Pool.
        Scenario::new("Reflecting Pool under Blood Moon is a Mountain")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[Card::BloodMoon, Card::ReflectingPool])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.has_subtype(Card::ReflectingPool, Subtype::Mountain, true),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
                ME.tapped(Card::ReflectingPool, 1),
            ]),
        // The Pool makes unrestricted mana: Cavern of Souls' own {W} may pay only for a creature of the chosen type,
        // and the Pool's {W} pays for the white Artifact, which the Cavern could not pay for.
        Scenario::new("Reflecting Pool makes unrestricted mana of a type Cavern of Souls makes")
            .interaction(&[Card::CavernOfSouls])
            .battlefield(P0, &[Card::ReflectingPool])
            .hand(P0, &[Card::CavernOfSouls, Prop::Artifact])
            .actions(&[
                ME.plays(Card::CavernOfSouls),
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.tapped(Card::ReflectingPool, 1),
                ME.tapped(Card::CavernOfSouls, 0),
            ]),
        // Floodfarm Verge's {U} can't be activated without a Plains or an Island, but the
        // Pool reads the effect and not the restriction: {W} from the Verge and {U} from the
        // Pool pay for the {1}{U} Vanilla.
        Scenario::new("Reflecting Pool ignores the restriction on a land's mana ability")
            .interaction(&[Card::FloodfarmVerge])
            .battlefield(P0, &[Card::ReflectingPool, Card::FloodfarmVerge])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.tapped(Card::ReflectingPool, 1),
                ME.tapped(Card::FloodfarmVerge, 1),
            ]),
    ];
}
