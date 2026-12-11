//! Bargain ([CR 702.166a]), casualty ([CR 702.153a]) and emerge ([CR 702.119a]): casting
//! options that sacrifice a permanent, played through the casting decisions with test cards.
//!
//! [CR 702.166a]: https://yawgatog.com/resources/magic-rules/#R702166a
//! [CR 702.153a]: https://yawgatog.com/resources/magic-rules/#R702153a
//! [CR 702.119a]: https://yawgatog.com/resources/magic-rules/#R702119a

use vellum_card::effect::build::{draw, gain_life, if_then, you};
use vellum_card::{CastingKind, CastingOption, Condition, Filter, ManaCost, Trigger, mana};

use super::cast::{BEAR, CRYPT, ELF, Game, ISLAND, TREASURE, cast, index_of, object_index};
use crate::facade::card::{
    Ability, CardDef, Castings, CostPart, Face, FaceIx, ManaColor, ManaSet, Purpose, Types,
};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Memo, Pending, StackItem, Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Payment, Profile};

/// {U} Sorcery. Bargain. Draw a card. If this spell was bargained, draw another card.
static WISH: CardDef = CardDef {
    name: "Test Bargain Wish",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::SORCERY,
        casting: &[CastingOption::Bargain],
        abilities: &[
            Ability::spell().effect(&vellum_card::effect::build::sequence(&[
                draw(you(), 1),
                if_then(Condition::Paid(CastingKind::Bargain), &draw(you(), 1)),
            ])),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Instant. Casualty 2. You gain 2 life.
static MEND: CardDef = CardDef {
    name: "Test Casualty Mend",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Casualty(2)],
        abilities: &[Ability::spell().effect(&gain_life(you(), 2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Instant. Counter target spell.
static COUNTER: CardDef = CardDef {
    name: "Test Counter",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[vellum_card::TargetSpec::spell()])
            .effect(&vellum_card::effect::build::counter(
                vellum_card::effect::build::target(),
            ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Sorcery. Kicker {1}, buyback {3}, bargain, retrace. Draw a card. A test face that
/// lists an additional cost of each kind M5's casting options add, with retrace as a way to
/// cast it from a graveyard.
static MANY: CardDef = CardDef {
    name: "Test Many Options",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::SORCERY,
        casting: &[
            CastingOption::Kicker {
                cost: ManaCost::generic(1),
                min_x: 0,
            },
            CastingOption::Buyback(ManaCost::generic(3)),
            CastingOption::Bargain,
            CastingOption::Retrace,
        ],
        abilities: &[Ability::spell().effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static SACRIFICE_ARTIFACT: [CostPart; 1] = [CostPart::sacrifice(Filter::Types(Types::ARTIFACT))];
static SACRIFICE_CREATURE: [CostPart; 1] = [CostPart::sacrifice(Filter::Types(Types::CREATURE))];

/// {6}{U} 4/4 creature. Emerge from artifact {3}{U}.
static HULK: CardDef = CardDef {
    name: "Test Artifact Emerger",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{6}{U}"),
        types: Types::CREATURE,
        power: Some(4),
        toughness: Some(4),
        casting: &[CastingOption::Emerge {
            cost: mana("{3}{U}"),
            parts: &SACRIFICE_ARTIFACT,
        }],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {4}{U} 3/3 creature. Emerge {1}{U}.
static SPAWN: CardDef = CardDef {
    name: "Test Creature Emerger",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{4}{U}"),
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        casting: &[CastingOption::Emerge {
            cost: mana("{1}{U}"),
            parts: &SACRIFICE_CREATURE,
        }],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {2} Artifact. "{T}: Add {C}." Its mana value, 2, is what Currency Converter's is.
static ROCK: CardDef = CardDef {
    name: "Test Rock",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::generic(2),
        types: Types::ARTIFACT,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {0} Artifact with no abilities, as Mishra's Bauble is to emerge.
static BAUBLE: CardDef = CardDef {
    name: "Test Bauble",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {1} Enchantment with no abilities.
static CHARM: CardDef = CardDef {
    name: "Test Charm",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::generic(1),
        types: Types::ENCHANTMENT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {1}{U} 2/1 creature. "When this creature dies, draw a card."
static MARTYR: CardDef = CardDef {
    name: "Test Martyr",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{1}{U}"),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[
    &ISLAND, &CRYPT, &TREASURE, &ELF, &BEAR, &WISH, &MEND, &HULK, &SPAWN, &ROCK, &BAUBLE, &CHARM,
    &MARTYR, &COUNTER, &MANY,
]);

const DECK: &Decklist = &[
    (16, "Test Island"),
    (2, "Test Crypt"),
    (2, "Test Treasure"),
    (2, "Test Elf"),
    (2, "Test Bear"),
    (2, "Test Bargain Wish"),
    (2, "Test Casualty Mend"),
    (2, "Test Artifact Emerger"),
    (2, "Test Creature Emerger"),
    (2, "Test Rock"),
    (2, "Test Bauble"),
    (2, "Test Charm"),
    (2, "Test Martyr"),
    (2, "Test Counter"),
    (2, "Test Many Options"),
];

const FIRST: Castings = Castings::only(0);

fn game(payment: Payment) -> Game {
    Game::with(
        &CARDS,
        DECK,
        Profile {
            payment,
            ..Profile::EXACT
        },
    )
}

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

fn hand(g: &Game) -> u32 {
    g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).count()
}

fn islands(g: &mut Game, n: usize) -> Vec<Slot> {
    (0..n)
        .map(|_| g.give(g.me, ISLAND.name, Zone::Battlefield))
        .collect()
}

/// A token copy of the card `name` on `g.me`'s battlefield.
fn token(g: &mut Game, name: &str) -> Slot {
    let card =
        *g.s.library(g.me)
            .iter()
            .find(|&&slot| g.s.definition_name(&g.t, slot) == name)
            .expect("a card to copy");
    let what = g.s.copiable(card);
    let slot = <Slot as crate::facade::ids::SlotId>::pool()
        .find(|&slot| g.s.object(slot).zone() == Zone::Nowhere)
        .expect("a free slot");
    g.s.make_token(&g.t, slot, g.me, what).unwrap();
    g.s.move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
        .unwrap();
    g.s.board().set_sick(slot, false);
    slot
}

fn chosen_to_emerge(g: &Game) -> Option<Slot> {
    let spell = g.s.stack().last()?.spell()?;
    g.s.chosen_to_emerge(spell)
}

/// The casting options offered for `slot`, in the order offered.
fn offered_costs(d: &crate::facade::Decision, slot: Slot) -> Vec<Castings> {
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Cast { slot: s, costs, .. }) if s == slot => Some(costs),
            _ => None,
        })
        .collect()
}

/// Every combination of `options` (indices into the face's casting options), plus `with`.
fn combinations(options: &[u8], with: Castings) -> Vec<Castings> {
    (0..1u8 << options.len())
        .map(|mask| {
            options
                .iter()
                .enumerate()
                .filter(|&(bit, _)| mask & (1 << bit) != 0)
                .fold(with, |costs, (_, &i)| costs.with(i))
        })
        .collect()
}

/// A face with kicker, buyback, bargain and retrace is offered from the hand once for each
/// set of its three additional costs, and from a graveyard once for each of those sets with
/// retrace, with no set offered twice and retrace never offered from the hand.
#[test]
fn several_additional_costs_offer_each_set_once() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 6);
    g.give(g.me, CHARM.name, Zone::Battlefield);
    let many = g.give(g.me, MANY.name, Zone::Hand);
    let mut offered = offered_costs(&g.decide(), many);
    let mut expected = combinations(&[0, 1, 2], Castings::NONE);
    offered.sort_by_key(|c| c.bits());
    expected.sort_by_key(|c| c.bits());
    assert_eq!(offered, expected);

    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 6);
    g.give(g.me, CHARM.name, Zone::Battlefield);
    g.give(g.me, ISLAND.name, Zone::Hand);
    let many = g.give(g.me, MANY.name, Zone::Graveyard);
    let mut offered = offered_costs(&g.decide(), many);
    let mut expected = combinations(&[0, 1, 2], Castings::only(3));
    offered.sort_by_key(|c| c.bits());
    expected.sort_by_key(|c| c.bits());
    assert_eq!(offered, expected);
}

#[test]
fn bargain_sacrifices_an_artifact_an_enchantment_or_a_token_and_draws_more() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 1);
    let crypt = g.give(g.me, CRYPT.name, Zone::Battlefield);
    let charm = g.give(g.me, CHARM.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let pawn = token(&mut g, BEAR.name);
    let wish = g.give(g.me, WISH.name, Zone::Hand);
    let before = hand(&g);

    g.pick(cast_with(wish, FIRST));
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::ChooseObject);
    assert_eq!(d.prompt.purpose, Purpose::Sacrifice);
    let offered: Vec<Slot> = (0..d.len())
        .filter_map(|i| d.candidates.object(Choice(i as u16)))
        .collect();
    for slot in [crypt, charm, pawn] {
        assert!(offered.contains(&slot), "{slot} offered");
    }
    assert!(
        !offered.contains(&bear),
        "a nontoken creature is not offered"
    );
    g.pick_object(charm);
    assert_eq!(g.s.object(charm).zone(), Zone::Graveyard);
    g.pass_both();
    assert_eq!(hand(&g), before - 1 + 2, "bargained: two cards");
}

#[test]
fn an_unbargained_spell_draws_one_card() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 1);
    let charm = g.give(g.me, CHARM.name, Zone::Battlefield);
    let wish = g.give(g.me, WISH.name, Zone::Hand);
    let before = hand(&g);
    g.pick(cast(wish));
    g.pass_both();
    assert_eq!(hand(&g), before - 1 + 1);
    assert_eq!(g.s.object(charm).zone(), Zone::Battlefield);
}

#[test]
fn bargain_is_not_offered_without_something_to_sacrifice() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 1);
    g.give(g.me, BEAR.name, Zone::Battlefield);
    let wish = g.give(g.me, WISH.name, Zone::Hand);
    let d = g.current();
    assert!(index_of(&d, cast(wish)).is_some());
    assert!(index_of(&d, cast_with(wish, FIRST)).is_none());
}

#[test]
fn casualty_takes_a_creature_with_enough_power_and_copies_a_countered_spell() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 1);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let mend = g.give(g.me, MEND.name, Zone::Hand);
    // The opponent can counter the original while casualty's trigger is on the stack.
    g.give(g.them, ISLAND.name, Zone::Battlefield);
    let counter = g.give(g.them, COUNTER.name, Zone::Hand);
    // The elf could pay for the spell, but has power 1: only the bear can be sacrificed, so
    // the choice settles itself.
    g.pick(cast_with(mend, FIRST));
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(elf).zone(), Zone::Battlefield);
    assert_eq!(g.decide().player, g.them);
    assert_eq!(g.s.stack().len(), 2, "the spell and casualty's trigger");
    assert!(matches!(g.s.stack()[1].item, StackItem::Triggered { .. }));
    // The counterspell's only target is the original spell.
    g.pick(cast(counter));
    // The trigger still copies the countered spell, and the copy resolves.
    while !g.s.stack().is_empty() {
        g.decide();
        if !g.s.stack().is_empty() {
            g.choose(Choice(0));
        }
    }
    assert_eq!(g.s.object(mend).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.me).life(), 22, "the copy resolved");
}

#[test]
fn casualty_resolves_both_spells_and_needs_power_n() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 1);
    g.give(g.me, ELF.name, Zone::Battlefield);
    let mend = g.give(g.me, MEND.name, Zone::Hand);
    let d = g.current();
    assert!(
        index_of(&d, cast_with(mend, FIRST)).is_none(),
        "power 1 < 2"
    );

    g.give(g.me, BEAR.name, Zone::Battlefield);
    g.pick(cast_with(mend, FIRST));
    for _ in 0..3 {
        g.pass_both();
    }
    assert_eq!(g.s.player(g.me).life(), 24, "the copy and the original");
}

#[test]
fn emerge_chooses_before_paying_taps_the_chosen_artifact_then_sacrifices_it() {
    let mut g = game(Payment::Manual);
    let lands = islands(&mut g, 3);
    let rock = g.give(g.me, ROCK.name, Zone::Battlefield);
    let bauble = g.give(g.me, BAUBLE.name, Zone::Battlefield);
    let hulk = g.give(g.me, HULK.name, Zone::Hand);

    g.pick(cast_with(hulk, FIRST));
    // CR 601.2b: the permanent is chosen first, before any mana is paid.
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::ChooseObject);
    assert_eq!(d.prompt.purpose, Purpose::Sacrifice);
    for slot in [rock, bauble] {
        assert!(object_index(&d, slot).is_some(), "{slot} offered");
    }
    assert!(lands.iter().all(|&land| !g.s.object(land).is_tapped()));
    g.pick_object(rock);
    assert_eq!(chosen_to_emerge(&g), Some(rock));
    assert!(
        g.s.memos(rock)
            .iter()
            .any(|m| matches!(m, Memo::EmergeWith(_))),
        "the choice is remembered on the permanent"
    );

    // CR 601.2f-g: the cost is {3}{U} less the rock's mana value 2, and the rock may tap
    // for some of it.
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::ManaPayment);
    let island = (0..d.len())
        .find_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Mana { slot, color }) if lands.contains(&slot) => {
                Some(Opt::Mana { slot, color })
            }
            _ => None,
        })
        .expect("an island offered");
    g.pick(island);
    assert_eq!(
        g.s.object(rock).zone(),
        Zone::Battlefield,
        "not yet sacrificed"
    );
    assert!(
        index_of(
            &g.decide(),
            Opt::Mana {
                slot: rock,
                color: ManaColor::Colorless
            }
        )
        .is_some()
    );
    g.pick(Opt::Mana {
        slot: rock,
        color: ManaColor::Colorless,
    });
    // CR 601.2h: sacrificed as the cost is paid, after the mana.
    assert_eq!(g.s.object(rock).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(bauble).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(hulk).zone(), Zone::Stack);
    let tapped = lands
        .iter()
        .filter(|&&land| g.s.object(land).is_tapped())
        .count();
    assert_eq!(tapped, 1, "one island and the rock paid {{1}}{{U}}");
    g.pass_both();
    assert_eq!(g.s.object(hulk).zone(), Zone::Battlefield);
}

#[test]
fn emerge_with_a_mana_value_zero_artifact_pays_the_whole_emerge_cost() {
    let mut g = game(Payment::KeepMostPayable);
    let lands = islands(&mut g, 4);
    let bauble = g.give(g.me, BAUBLE.name, Zone::Battlefield);
    let hulk = g.give(g.me, HULK.name, Zone::Hand);
    g.pick(cast_with(hulk, FIRST));
    assert_eq!(g.s.object(bauble).zone(), Zone::Graveyard);
    assert!(lands.iter().all(|&land| g.s.object(land).is_tapped()));
    assert_eq!(g.s.object(hulk).zone(), Zone::Stack);
}

#[test]
fn a_mana_artifact_of_mana_value_zero_gives_its_mana_and_no_reduction() {
    let mut g = game(Payment::KeepMostPayable);
    let lands = islands(&mut g, 2);
    let crypt = g.give(g.me, CRYPT.name, Zone::Battlefield);
    let hulk = g.give(g.me, HULK.name, Zone::Hand);
    g.pick(cast_with(hulk, FIRST));
    assert_eq!(g.s.object(crypt).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(hulk).zone(), Zone::Stack);
    let tapped = lands
        .iter()
        .filter(|&&land| g.s.object(land).is_tapped())
        .count();
    assert_eq!(
        tapped, 2,
        "{{3}}{{U}}: the crypt's {{C}}{{C}} and two islands"
    );
}

#[test]
fn a_permanent_whose_mana_ability_sacrifices_it_is_not_spent_on_its_own_emerge() {
    let mut g = game(Payment::KeepMostPayable);
    islands(&mut g, 3);
    g.give(g.me, TREASURE.name, Zone::Battlefield);
    let hulk = g.give(g.me, HULK.name, Zone::Hand);
    assert!(
        index_of(&g.current(), cast_with(hulk, FIRST)).is_none(),
        "three islands can't pay {{3}}{{U}} without the treasure's mana"
    );

    let mut g = game(Payment::KeepMostPayable);
    let lands = islands(&mut g, 4);
    let treasure = g.give(g.me, TREASURE.name, Zone::Battlefield);
    let hulk = g.give(g.me, HULK.name, Zone::Hand);
    g.pick(cast_with(hulk, FIRST));
    assert_eq!(g.s.object(treasure).zone(), Zone::Graveyard);
    assert!(lands.iter().all(|&land| g.s.object(land).is_tapped()));
    assert_eq!(
        g.s.player(g.me).mana().amounts(),
        [0; 6],
        "no treasure mana"
    );
    assert_eq!(g.s.object(hulk).zone(), Zone::Stack);
}

#[test]
fn a_reduction_larger_than_the_generic_part_leaves_the_colored_part() {
    let mut g = game(Payment::KeepMostPayable);
    let lands = islands(&mut g, 1);
    let martyr = g.give(g.me, MARTYR.name, Zone::Battlefield);
    let spawn = g.give(g.me, SPAWN.name, Zone::Hand);
    let before = hand(&g);
    // {1}{U} less the martyr's mana value 2 is {U}.
    g.pick(cast_with(spawn, FIRST));
    assert_eq!(g.s.object(martyr).zone(), Zone::Graveyard);
    assert!(g.s.object(lands[0]).is_tapped());
    // The sacrificed creature's dies trigger happens.
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
    assert_eq!(g.s.object(spawn).zone(), Zone::Battlefield);
    assert_eq!(hand(&g), before - 1 + 1);
}

/// The agent's seat pays by plan (`Payment::KeepMostPayable`) and never taps mana ahead at
/// priority. The emerge cast is affordable only with the chosen elf's own mana, and the
/// ordinary payment finds it: the elf taps for {W} and is then sacrificed.
#[test]
fn the_agents_ordinary_payment_taps_the_creature_it_then_sacrifices() {
    let mut g = game(Payment::KeepMostPayable);
    let lands = islands(&mut g, 1);
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let spawn = g.give(g.me, SPAWN.name, Zone::Hand);
    let d = g.current();
    assert!(
        (0..d.len()).all(|i| !matches!(
            d.candidates.option(Choice(i as u16)),
            Some(Opt::Mana { .. })
        )),
        "the agent is not offered mana taps at priority"
    );
    g.pick(cast_with(spawn, FIRST));
    assert_eq!(g.s.object(elf).zone(), Zone::Graveyard);
    assert!(g.s.object(lands[0]).is_tapped());
    assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);
    assert!(matches!(g.s.pending(), Pending::None));
    assert_eq!(g.s.object(spawn).zone(), Zone::Stack);
}
