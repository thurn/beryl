//! Numbers read from X and from the battlefield, and a printed mana cost, in Oracle wording.

use crate::prelude::{
    Ability, Amount, CounterKind, Filter, Found, LayerSpec, ManaCost, Modification, Objects,
    Players, Replacement, TargetKind, TargetSpec, Types, Zone, return_to_hand, search, target, you,
};
use crate::render::render_ability;

/// Chalice of the Void's first ability.
#[test]
fn x_counters_render_as_x() {
    static CHALICE: Ability = Ability::replacing(&Replacement::enters_with_counters(
        CounterKind::Charge,
        &Amount::X,
    ));
    assert_eq!(
        render_ability(&CHALICE),
        "This permanent enters with X charge counters on it."
    );
}

/// "Up to X target": Kozilek's Command's and Comet Storm's shape.
#[test]
fn up_to_x_targets_render_as_x() {
    static TARGETS: [TargetSpec; 1] = [TargetSpec::up_to_x(
        TargetKind::Permanent,
        Filter::Types(Types::CREATURE),
    )];
    static SPELL: Ability = Ability::spell()
        .targeting(&TARGETS)
        .effect(&return_to_hand(target()));
    assert_eq!(
        render_ability(&SPELL),
        "Return up to X target creatures to their owners' hands."
    );
}

/// The Construct token's ability.
#[test]
fn plus_one_for_each_renders_its_count() {
    static ARTIFACTS: Amount = Amount::Count(&Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
    });
    static CONSTRUCT: LayerSpec = LayerSpec {
        affected: Objects::This,
        condition: None,
        modifications: &[Modification::ModifyPtBy(&ARTIFACTS, &ARTIFACTS)],
    };
    assert_eq!(
        render_ability(&Ability::static_ability(&CONSTRUCT)),
        "This permanent gets +1/+1 for each artifact you control."
    );
}

/// Urza's Saga's chapter III search.
#[test]
fn a_printed_mana_cost_renders_as_its_symbols() {
    static SEARCH: Ability = Ability::spell().effect(&search(
        you(),
        Filter::All(&[
            Filter::Types(Types::ARTIFACT),
            Filter::ManaCostIs(&[ManaCost::NONE, ManaCost::generic(1)]),
        ]),
        Found::OntoBattlefield,
    ));
    assert_eq!(
        render_ability(&SEARCH),
        "Search your library for an artifact card with mana cost {0} or {1}, put it onto the \
         battlefield, then shuffle."
    );
}
