//! Extra land plays and triggers on playing a land, as Exploration, Azusa, Lost but Seeking,
//! City of Traitors, Burgeoning and Horn of Greed say them.

use crate::continuous::Duration;
use crate::prelude::{
    Ability, Effect, Filter, Governed, Objects, Players, RuleChange, When, Zone, draw, gain_life,
    sacrifice, that_player, you,
};
use crate::render::render_ability;
use crate::trigger::{Subject, Trigger, TriggerEvent};

/// Exploration's and Azusa, Lost but Seeking's static abilities.
#[test]
fn extra_land_plays_render_as_their_oracle_sentences() {
    static ONE: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::ExtraLandPlays(1),
        when: When::AsUsual,
    };
    static TWO: RuleChange = RuleChange {
        what: Governed::ExtraLandPlays(2),
        ..ONE
    };
    assert_eq!(
        render_ability(&Ability::rule_change(&ONE)),
        "You may play an additional land on each of your turns."
    );
    assert_eq!(
        render_ability(&Ability::rule_change(&TWO)),
        "You may play two additional lands on each of your turns."
    );
}

/// Crucible of Worlds' static ability and temporary graveyard land-play permissions.
#[test]
fn play_lands_from_graveyard_renders_as_oracle_sentences() {
    static PLAY_FROM_GY: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::PlayLandsFrom(Zone::Graveyard),
        when: When::AsUsual,
    };
    static UNTIL_EOT: Effect = Effect::ChangeRule {
        rule: &PLAY_FROM_GY,
        duration: Duration::EndOfTurn,
    };
    assert_eq!(
        render_ability(&Ability::rule_change(&PLAY_FROM_GY)),
        "You may play lands from your graveyard."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&UNTIL_EOT)),
        "Until end of turn, you may play lands from your graveyard."
    );
}

/// City of Traitors', Burgeoning's and Horn of Greed's triggers.
#[test]
fn land_play_triggers_render_as_their_oracle_sentences() {
    static ANOTHER: Trigger =
        Trigger::of(TriggerEvent::PlaysLand, Subject::Another(Filter::Any)).whose(Players::You);
    static OPPONENT: Trigger =
        Trigger::of(TriggerEvent::PlaysLand, Subject::A(Filter::Any)).whose(Players::EachOpponent);
    static ANYONE: Trigger = Trigger::of(TriggerEvent::PlaysLand, Subject::A(Filter::Any));
    static SACRIFICE: Effect = sacrifice(Objects::This);
    static GAIN: Effect = gain_life(you(), 1);
    static DRAW: Effect = draw(that_player(), 1);
    assert_eq!(
        render_ability(&Ability::triggered(&ANOTHER).effect(&SACRIFICE)),
        "When you play another land, sacrifice this permanent."
    );
    assert_eq!(
        render_ability(&Ability::triggered(&OPPONENT).effect(&GAIN)),
        "Whenever an opponent plays a land, you gain 1 life."
    );
    assert_eq!(
        render_ability(&Ability::triggered(&ANYONE).effect(&DRAW)),
        "Whenever a player plays a land, that player draws a card."
    );
}

/// Talon Gates of Madara names the hand before the battlefield.
#[test]
fn putting_the_source_onto_the_battlefield_from_hand_renders_as_the_card_says() {
    use crate::prelude::{Cost, ManaCost, PutOnto, put_onto_battlefield};

    const ONTO: PutOnto = PutOnto {
        objects: Objects::This,
        under: None,
        tapped: false,
        linked: false,
        attacking: None,
        counters: None,
    };
    const PUT: Effect = put_onto_battlefield(&ONTO);
    const ABILITY: Ability = Ability::activated(Cost::mana(ManaCost::generic(4)))
        .in_hand()
        .effect(&PUT);
    assert_eq!(
        render_ability(&ABILITY),
        "{4}: Put this card from your hand onto the battlefield."
    );
}
