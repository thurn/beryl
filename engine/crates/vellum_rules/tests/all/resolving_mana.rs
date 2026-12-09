//! Choosing mana as a spell resolves, before the rest of its instructions.

use vellum_card::prelude::{
    Ability, Amount, CardDef, Face, ManaColor, Players, Replacement, Types,
    add_mana_in_any_combination, card, draw, gain_life, sequence, you,
};

use crate::facade::card::Purpose;
use crate::facade::engine::view;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, Choice, Opt, Profile};

use super::LAND;
use super::cast::{Game, cast};

static SPELL: CardDef = card(
    "Test Color Spell",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&sequence(&[
            add_mana_in_any_combination(you(), Amount::Fixed(2)),
            draw(you(), 1),
        ]))])],
);

static DRAW_REPLACEMENT: CardDef = card(
    "Test Color Spell Draw Replacement",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::replacing(&Replacement::draws(Players::You)).effect(&gain_life(you(), 2))
        ])],
);

static CARDS: CardTable = CardTable::new(&[&SPELL, &DRAW_REPLACEMENT, &LAND]);
const DECK: &[(u8, &str)] = &[(1, SPELL.name), (1, DRAW_REPLACEMENT.name), (20, LAND.name)];

#[test]
fn colored_mana_choices_can_mix_or_repeat_before_the_draw() {
    for (second, white, blue) in [(ManaColor::Blue, 1, 1), (ManaColor::White, 2, 0)] {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        let spell = game.give(game.me, SPELL.name, Zone::Hand);
        let drawn = game.on_top(game.me, LAND.name);
        game.pick(cast(spell));
        game.pass_both();

        for (remaining, color) in [(2, ManaColor::White), (1, second)] {
            let decision = game.current();
            assert_eq!(decision.prompt.purpose, Purpose::ManaColor);
            assert_eq!(decision.prompt.count, 2);
            assert_eq!(decision.prompt.most, remaining);
            assert_eq!(decision.len(), 5);
            for (number, _) in ManaColor::ALL[..5].iter().enumerate() {
                assert_eq!(
                    decision.candidates.option(Choice(number as u16)),
                    Some(Opt::Number(number as u8)),
                );
            }
            let shown = view(&game.s, &game.t, &mut game.x);
            assert_eq!(shown.object(drawn).zone(), Zone::Library);
            assert_eq!(shown.player(game.me).mana()[ManaColor::White], 0);
            game.pick(Opt::Number(color.index() as u8));
        }

        assert_eq!(game.s.object(drawn).zone(), Zone::Hand);
        assert_eq!(game.s.player(game.me).mana()[ManaColor::White], white);
        assert_eq!(game.s.player(game.me).mana()[ManaColor::Blue], blue);
    }
}

#[test]
fn the_draw_replacement_runs_after_both_mana_choices() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    game.give(game.me, DRAW_REPLACEMENT.name, Zone::Battlefield);
    let spell = game.give(game.me, SPELL.name, Zone::Hand);
    let life_before = game.s.player(game.me).life();
    game.pick(cast(spell));
    game.pass_both();
    game.pick(Opt::Number(ManaColor::Red.index() as u8));
    assert_eq!(game.s.player(game.me).life(), life_before);
    game.pick(Opt::Number(ManaColor::Green.index() as u8));

    assert_eq!(game.s.player(game.me).life(), life_before + 2);
    assert!(game.s.zone(ZoneKey::Of(game.me, Zone::Hand)).is_empty());
    assert_eq!(game.s.player(game.me).mana()[ManaColor::Red], 1);
    assert_eq!(game.s.player(game.me).mana()[ManaColor::Green], 1);
}
