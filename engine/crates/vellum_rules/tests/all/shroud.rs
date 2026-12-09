//! Shroud gained after a target was chosen (CR 702.18a, CR 608.2b).

use vellum_card::effect::build::modify;
use vellum_card::{
    Ability, CardDef, Cost, Duration, Face, Keywords, Modification, ObjectAbility, Objects, Types,
};

use super::LAND;
use super::cast::{Game, REMOVAL, cast};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Opt, Profile};

static SHELL: CardDef = CardDef {
    name: "Test Shell",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::activated(Cost::NONE).effect(&modify(
            Objects::This,
            &[Modification::AddKeywords(Keywords::SHROUD)],
            Duration::EndOfTurn,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &REMOVAL, &SHELL]);

#[test]
fn gaining_shroud_in_response_makes_a_target_illegal_on_resolution() {
    let mut g = Game::with(
        &CARDS,
        &[(18, LAND.name), (1, REMOVAL.name), (1, SHELL.name)],
        Profile::EXACT,
    );
    let removal = g.give(g.me, REMOVAL.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let shell = g.give(g.them, SHELL.name, Zone::Battlefield);

    g.pick(cast(removal));
    assert_eq!(
        g.s.stack()[0].targets.as_slice()[0]
            .as_object()
            .unwrap()
            .slot,
        shell
    );
    g.choose(Choice(0));
    g.pick(Opt::Activate {
        slot: shell,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
    assert!(g.s.keywords(&g.t, shell).contains(Keywords::SHROUD));
    g.pass_both();

    assert_eq!(g.s.object(removal).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(shell).zone(), Zone::Battlefield);
}
