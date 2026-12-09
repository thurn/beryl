//! Effects that read the same object's characteristics in different zones.

use vellum_card::prelude::*;
use vellum_card::{ObjectAbility, Subject, card};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Sink;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, Opt, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const INSECT: Filter = Filter::Subtype(Subtype::Insect);
const MILL_ONE: Effect = mill(you(), 1);
const ADD_LOYALTY: Effect = add_counters(this(), CounterKind::Loyalty, 1);
const LOYALTY_PROCESS: Effect = repeat_while_then(
    you(),
    &MILL_ONE,
    &Condition::Is(those(), INSECT),
    &ADD_LOYALTY,
);

static WALKER: CardDef = card(
    "Test Walker",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::PLANESWALKER)
        .supertypes(Supertypes::LEGENDARY)
        .loyalty(3)
        .abilities(&[
            Ability::static_ability(&LayerSpec {
                affected: this(),
                condition: Some(Condition::Not(&Condition::OnBattlefield(this()))),
                modifications: &[
                    Modification::AddTypes(Types::CREATURE),
                    Modification::AddSubtype(Subtype::Insect),
                    Modification::SetBasePt(&Amount::Fixed(1), &Amount::Fixed(1)),
                    Modification::AddColors(Colors::GREEN),
                ],
            }),
            Ability::loyalty(1).effect(&LOYALTY_PROCESS),
        ])],
);

static SEARCH: CardDef = card(
    "Test Creature Search",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&search(you(), CREATURE, Found::OntoBattlefield))])],
);

static CREATURE_COUNTER: CardDef = card(
    "Test Creature Counter",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::one(TargetKind::Spell, CREATURE))
            .effect(&counter(target()))])],
);

static NONCREATURE_COUNTER: CardDef = card(
    "Test Noncreature Counter",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::one(TargetKind::Spell, Filter::Not(&CREATURE)))
            .effect(&counter(target()))])],
);

static WATCHER: CardDef = card(
    "Test Creature Watcher",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            Subject::A(CREATURE),
        ))
        .effect(&gain_life(you(), 1))])],
);

static COLORER: CardDef = card(
    "Test Colorer",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::Everywhere(Filter::Any),
            condition: None,
            modifications: &[Modification::AddColors(Colors::BLUE)],
        })])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &WALKER,
    &SEARCH,
    &CREATURE_COUNTER,
    &NONCREATURE_COUNTER,
    &WATCHER,
    &COLORER,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (3, WALKER.name),
    (1, SEARCH.name),
    (1, CREATURE_COUNTER.name),
    (1, NONCREATURE_COUNTER.name),
    (1, WATCHER.name),
    (1, COLORER.name),
];

fn move_to(g: &mut Game, slot: Slot, zone: Zone) {
    g.s.move_object(&mut Sink::off(), slot, zone, Place::Top)
        .unwrap();
}

#[test]
fn an_off_battlefield_creature_is_found_but_enters_as_a_planeswalker() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.give(me, WATCHER.name, Zone::Battlefield);
    let search = g.give(me, SEARCH.name, Zone::Hand);
    // Keep one copy in the library so the search has one exact matching slot.
    g.give(me, WALKER.name, Zone::Exile);
    g.give(me, WALKER.name, Zone::Exile);
    let walker = g.on_top(me, WALKER.name);

    g.pick(cast(search));
    g.pass_both();
    g.pick(Opt::Object(walker));

    assert_eq!(g.s.object(walker).zone(), Zone::Battlefield);
    assert_eq!(g.s.types(&g.t, walker), Types::PLANESWALKER);
    assert!(!g.s.has_subtype(&g.t, walker, Subtype::Insect));
    assert!(
        g.s.stack().is_empty(),
        "the creature watcher did not trigger"
    );
}

#[test]
fn a_planeswalker_creature_spell_has_only_the_creature_counter_as_a_legal_response() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let walker = g.give(me, WALKER.name, Zone::Hand);
    let creature_counter = g.give(them, CREATURE_COUNTER.name, Zone::Hand);
    let noncreature_counter = g.give(them, NONCREATURE_COUNTER.name, Zone::Hand);

    g.pick(cast(walker));
    let priority = g.decide();
    if priority.player == me {
        g.choose(crate::facade::Choice(0));
    }
    assert_eq!(g.current().player, them);
    assert!(g.offers_cast(creature_counter));
    assert!(!g.offers_cast(noncreature_counter));
    assert_eq!(
        (g.s.power(&g.t, walker), g.s.toughness(&g.t, walker)),
        (1, 1)
    );
    g.pick(cast(creature_counter));
    if g.current().kind == crate::facade::DecisionKind::Target {
        g.pick_object(walker);
    }
    g.pass_both();
    assert_eq!(g.s.object(walker).zone(), Zone::Graveyard);
    assert_eq!(
        g.s.card_types_in_graveyards(&g.t),
        3,
        "a creature, planeswalker and instant"
    );
}

#[test]
fn a_cards_own_type_color_and_base_power_apply_alongside_a_global_color_effect() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let walker = g.give(me, WALKER.name, Zone::Hand);
    for global in [false, true] {
        if global {
            g.give(me, COLORER.name, Zone::Battlefield);
            g.current();
        }
        for zone in [Zone::Hand, Zone::Exile, Zone::Graveyard, Zone::Library] {
            move_to(&mut g, walker, zone);
            let colors = if global {
                Colors::GREEN.union(Colors::BLUE)
            } else {
                Colors::GREEN
            };
            assert_eq!(g.s.colors(&g.t, walker), colors);
            assert_eq!(
                g.s.types(&g.t, walker),
                Types::CREATURE.union(Types::PLANESWALKER)
            );
            assert_eq!(g.s.supertypes(&g.t, walker), Supertypes::LEGENDARY);
            assert!(g.s.has_subtype(&g.t, walker, Subtype::Insect));
            assert_eq!(
                (g.s.power(&g.t, walker), g.s.toughness(&g.t, walker)),
                (1, 1)
            );
        }
    }
}

fn repeat_setup(empty_after_insects: bool) -> (Game, Slot, [Slot; 2], Option<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me: Seat = g.me;
    let walker = g.give(me, WALKER.name, Zone::Battlefield);
    let last = (!empty_after_insects).then(|| g.on_top(me, LAND.name));
    // Move the first copy out of the library temporarily so on_top finds a different copy.
    let first = g.give(me, WALKER.name, Zone::Hand);
    let second = g.on_top(me, WALKER.name);
    move_to(&mut g, first, Zone::Library);
    if empty_after_insects {
        for slot in g.s.library(me).to_vec() {
            if slot != first && slot != second {
                move_to(&mut g, slot, Zone::Exile);
            }
        }
    }
    g.pick(Opt::Activate {
        slot: walker,
        ability: ObjectAbility::own(1),
    });
    (g, walker, [first, second], last)
}

#[test]
fn each_milled_insect_adds_loyalty_before_the_next_pass() {
    let (mut g, walker, insects, non_insect) = repeat_setup(false);
    let before = g.s.library(g.me).len();
    g.pass_both();
    assert_eq!(g.s.counters_of(walker, CounterKind::Loyalty), 6);
    assert_eq!(g.s.library(g.me).len(), before - 3);
    for milled in [insects[0], insects[1], non_insect.unwrap()] {
        assert_eq!(g.s.object(milled).zone(), Zone::Graveyard);
    }
}

#[test]
fn repeats_without_the_source_and_stops_at_an_empty_library() {
    let (mut g, walker, insects, _) = repeat_setup(true);
    move_to(&mut g, walker, Zone::Exile);
    g.pass_both();
    assert!(g.s.library(g.me).is_empty());
    for insect in insects {
        assert_eq!(g.s.object(insect).zone(), Zone::Graveyard);
    }
    assert_eq!(g.s.counters_of(walker, CounterKind::Loyalty), 0);
    assert!(g.s.stack().is_empty());
}
