// Generated from the card store by `just card header`: notes go below the end marker.
//! Snow-Covered Mountain
//! Basic Snow Land — Mountain
//!
//! ({T}: Add {R}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SnowCoveredMountain
    .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Red))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOUNTAIN: &str = Card::SnowCoveredMountain;

    #[test]
    fn snow_is_a_supertype_of_the_basic_mountain() {
        assert_eq!(
            Printed::SnowCoveredMountain.supertypes,
            Supertypes::BASIC.union(Supertypes::SNOW),
        );
        assert_eq!(Printed::SnowCoveredMountain.types, Types::LAND);
    }

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("A snow Mountain pays for a red creature")
        .interaction(&[Card::GoblinPiker])
        .battlefield(P0, &[Card::Plains])
        .hand(P0, &[MOUNTAIN, Card::GoblinPiker])
        .actions(&[
            ME.plays(MOUNTAIN),
            ME.has_subtype(MOUNTAIN, Subtype::Mountain, true),
            ME.casts(Card::GoblinPiker),
            ME.tapped(MOUNTAIN, 1),
            Resolve,
            ME.controls(Card::GoblinPiker, 1),
        ])];
}
