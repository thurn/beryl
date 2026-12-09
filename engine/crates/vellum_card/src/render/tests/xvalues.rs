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

/// A search prompt names its filter with the announced X, as Arena's reads "Search for a green
/// creature card with mana value 3 or less." after Green Sun's Zenith is cast for 3
/// (`Qrd11-wXZrk 20:44.5`); the card's own text keeps the letter.
#[test]
fn a_prompt_names_x_as_its_announced_value() {
    use crate::prelude::Colors;
    use crate::render::{render_card_filter, render_card_filter_with_x};
    static ALL: [Filter; 3] = [
        Filter::Types(Types::CREATURE),
        Filter::Colors(Colors::GREEN),
        Filter::ManaValueAtMostX,
    ];
    let filter = Filter::All(&ALL);
    let words = crate::Words::NONE;
    assert_eq!(
        render_card_filter(filter, &words),
        "a green creature card with mana value X or less"
    );
    assert_eq!(
        render_card_filter_with_x(filter, &words, Some(3)),
        "a green creature card with mana value 3 or less"
    );
}

/// "Up to that many target": Seasoned Cryomancer's reflexive ability, and its target prompt,
/// which names the number the ability carries in figures as Arena's "Target up to 2
/// creatures." does.
#[test]
fn up_to_that_many_targets_render_as_that_many() {
    static TARGETS: [TargetSpec; 1] = [TargetSpec::up_to_carried(
        TargetKind::Permanent,
        Filter::Types(Types::CREATURE),
    )];
    static SPELL: Ability = Ability::spell()
        .targeting(&TARGETS)
        .effect(&return_to_hand(target()));
    assert_eq!(
        render_ability(&SPELL),
        "Return up to that many target creatures to their owners' hands."
    );
    let prompt =
        |n| crate::render::render_divided_recipients(TARGETS[0], n, &crate::Words::NONE, false);
    assert_eq!(prompt(2), "up to 2 creatures");
    assert_eq!(prompt(1), "up to one creature");
}
