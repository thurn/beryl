use crate::prelude::{Ability, Amount, CounterKind, Filter, Objects, Players, Trigger, counter};
use crate::render::render_ability;

/// Chalice of the Void's second ability: a cast trigger whose spell's mana value is compared
/// with an amount read for the artifact ([`Filter::ManaValueIs`]).
#[test]
fn a_mana_value_equal_to_an_amount_renders_as_its_oracle_sentence() {
    static CHARGE: Amount = Amount::Counters(Objects::This, CounterKind::Charge);
    static CHALICE: Ability = Ability::triggered(&Trigger::casts(
        Players::EachPlayer,
        Filter::ManaValueIs(&CHARGE),
    ))
    .effect(&counter(Objects::TriggeredOn));
    assert_eq!(
        render_ability(&CHALICE),
        "Whenever a player casts a spell with mana value equal to the number of charge counters \
         on this permanent, counter that spell."
    );
}
