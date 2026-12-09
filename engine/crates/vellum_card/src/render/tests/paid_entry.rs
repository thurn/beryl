//! A permanent that enters only if its controller pays a cost, as Mox Diamond and Lotus Vale
//! say it.

use super::one_face;
use crate::Ability;
use crate::characteristics::Types;
use crate::continuous::Replacement;
use crate::cost::CostPart;
use crate::definition::{CardDef, Face};
use crate::filter::Filter;
use crate::render::render;

/// Mox Diamond's optional discard and Lotus Vale's sacrifice.
#[test]
fn a_cost_to_enter_renders_as_its_oracle_sentences() {
    static DISCARD_LAND: CostPart = CostPart::discard(Filter::Types(Types::LAND));
    static MOX: CardDef = one_face(
        "Mox Diamond",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::replacing(&Replacement::enters_unless_you_may(
                &DISCARD_LAND,
            ))])],
    );
    static UNTAPPED_LANDS: [Filter; 2] = [Filter::Types(Types::LAND), Filter::Not(&Filter::Tapped)];
    static TWO_LANDS: CostPart = CostPart::sacrifice_n(Filter::All(&UNTAPPED_LANDS), 2);
    static VALE: CardDef = one_face(
        "Lotus Vale",
        &[Face::EMPTY
            .types(Types::LAND)
            .abilities(&[Ability::replacing(&Replacement::enters_unless(&TWO_LANDS))])],
    );
    assert_eq!(
        render(&MOX),
        "If this artifact would enter, you may discard a land card instead. If you do, put \
         this artifact onto the battlefield. If you don't, put it into its owner's graveyard."
    );
    assert_eq!(
        render(&VALE),
        "If this land would enter, sacrifice two untapped lands instead. If you do, put this \
         land onto the battlefield. If you don't, put it into its owner's graveyard."
    );
}
