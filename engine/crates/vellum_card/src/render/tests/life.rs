use crate::prelude::{Ability, Amount, Condition, Effect, Players, gain_life, if_then, you};
use crate::render::render_ability;

/// The second sentence of Kaito, Bane of Nightmares's "0: Surveil 2. Then draw a card for each
/// opponent who lost life this turn."
#[test]
fn a_draw_for_each_opponent_who_lost_life_renders_as_its_oracle_sentence() {
    static DRAW: Effect = Effect::Draw {
        player: you(),
        count: Amount::PlayersWho(
            Players::EachOpponent,
            &Condition::LostLifeThisTurn(Players::You),
        ),
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&DRAW)),
        "Draw a card for each opponent who lost life this turn."
    );
}

/// Bloodchief Ascension's and spectacle's question, asked of a player: "if you lost life this
/// turn".
#[test]
fn a_condition_on_lost_life_renders_as_its_oracle_clause() {
    static GAIN: Effect = if_then(Condition::LostLifeThisTurn(you()), &gain_life(you(), 2));
    assert_eq!(
        render_ability(&Ability::spell().effect(&GAIN)),
        "If you lost life this turn, you gain 2 life."
    );
}

/// Converge's count in an effect's amount: "You gain life equal to the number of colors of mana
/// spent to cast this spell", worded as Radiant Flames and Painful Truths word it.
#[test]
fn the_colors_of_mana_spent_render_as_converge_words_them() {
    static GAIN: Effect = Effect::GainLife {
        player: you(),
        amount: Amount::ColorsSpent,
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&GAIN)),
        "You gain life equal to the number of colors of mana spent to cast this spell."
    );
}

/// The static and resolving forms of "can't gain life": Leyline of Punishment's "Players can't
/// gain life.", Erebos, God of the Dead's "Your opponents can't gain life.", Skullcrack's
/// "Players can't gain life this turn." and "Target player can't gain life for the rest of the
/// game."
#[test]
fn cant_gain_life_renders_as_its_oracle_sentences() {
    use crate::SpecIx;
    use crate::prelude::{Duration, Governed, PlayerRules, RuleChange, When, cant_gain_life};
    static EVERYONE: RuleChange = RuleChange {
        players: Players::EachPlayer,
        what: Governed::Player(PlayerRules::CANT_GAIN_LIFE),
        when: When::AsUsual,
    };
    static OPPONENTS: RuleChange = RuleChange {
        players: Players::EachOpponent,
        ..EVERYONE
    };
    static THIS_TURN: Effect = cant_gain_life(Players::EachPlayer, Duration::EndOfTurn);
    static FOREVER: Effect = cant_gain_life(Players::Target(SpecIx::new(0)), Duration::Indefinite);
    static PLAYER: crate::prelude::TargetSpec = crate::prelude::TargetSpec::player();
    assert_eq!(
        render_ability(&Ability::rule_change(&EVERYONE)),
        "Players can't gain life."
    );
    assert_eq!(
        render_ability(&Ability::rule_change(&OPPONENTS)),
        "Your opponents can't gain life."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&THIS_TURN)),
        "Players can't gain life this turn."
    );
    let text = render_ability(&Ability::spell().target(&PLAYER).effect(&FOREVER));
    assert_eq!(
        text,
        "Target player can't gain life for the rest of the game."
    );
}

/// Screaming Nemesis's second sentence: "If a player is dealt damage this way, they can't gain
/// life for the rest of the game."
#[test]
fn a_rule_change_on_a_player_dealt_damage_renders_as_its_oracle_sentence() {
    use crate::SpecIx;
    use crate::prelude::{Duration, cant_gain_life, deal_damage_to_any_target};
    static DAMAGE: Effect = Effect::Sequence(&[
        deal_damage_to_any_target(3),
        if_then(
            Condition::Did,
            &cant_gain_life(Players::Target(SpecIx::new(0)), Duration::Indefinite),
        ),
    ]);
    static ANY: crate::prelude::TargetSpec = crate::prelude::TargetSpec::any_target();
    let text = render_ability(&Ability::spell().target(&ANY).effect(&DAMAGE));
    assert_eq!(
        text,
        "This spell deals 3 damage to any target. If a player is dealt damage this way, they can't gain life for the rest of the game."
    );
}
