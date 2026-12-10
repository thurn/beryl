//! Hexproof (CR 702.11b), which only an opponent's spells and abilities respect, and stun
//! counters (CR 122.1d), each of which keeps its permanent tapped through one untap.

use vellum_card::effect::build::{
    add_counters, change_rule, destroy, gain_life, if_then, modify, put_onto_battlefield, sequence,
    target, target_player,
};
use vellum_card::{
    Ability, CardDef, ColorWords, Colors, Condition, Cost, Duration, Effect, Face, Governed,
    Keywords, Modification, ObjectAbility, Objects, PlayerRules, Players, PutOnto, RuleChange,
    TargetKind, TargetSpec, Types, When,
};

use super::LAND;
use super::cast::{Game, REMOVAL, cast, index_of, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{CounterKind, TurnStep, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

/// A creature with hexproof.
static HEXED: CardDef = CardDef {
    name: "Test Hexed",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::HEXPROOF,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature with no abilities.
static PLAIN: CardDef = CardDef {
    name: "Test Plain",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature that can give itself hexproof until end of turn.
static WARDED: CardDef = CardDef {
    name: "Test Warded",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::activated(Cost::NONE).effect(&modify(
            Objects::This,
            &[Modification::AddKeywords(Keywords::HEXPROOF)],
            Duration::EndOfTurn,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];

/// A free instant: "Put two stun counters on target creature."
static STUNNER: CardDef = CardDef {
    name: "Test Stunner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&add_counters(target(), CounterKind::Stun, 2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Untap target creature."
static UNTAPPER: CardDef = CardDef {
    name: "Test Untapper",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&Effect::Untap(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static HEXPROOF_CARDS: CardTable = CardTable::new(&[&LAND, &REMOVAL, &HEXED, &PLAIN, &WARDED]);

static STUN_CARDS: CardTable = CardTable::new(&[&LAND, &PLAIN, &STUNNER, &UNTAPPER]);

fn hexproof_game() -> Game {
    Game::with(
        &HEXPROOF_CARDS,
        &[
            (14, LAND.name),
            (2, REMOVAL.name),
            (2, HEXED.name),
            (2, PLAIN.name),
            (1, WARDED.name),
        ],
        Profile::EXACT,
    )
}

fn stun_game() -> Game {
    Game::with(
        &STUN_CARDS,
        &[
            (16, LAND.name),
            (2, PLAIN.name),
            (1, STUNNER.name),
            (1, UNTAPPER.name),
        ],
        Profile::EXACT,
    )
}

/// The objects the open decision offers.
fn offered(g: &mut Game) -> Vec<Slot> {
    let d = g.current();
    (0..d.len())
        .filter_map(|i| d.candidates.object(Choice(i as u16)))
        .collect()
}

/// Casts `spell` with `at` as its target, answering every other decision with its first
/// option, and stops once the spell is on the stack and its caster has priority.
fn cast_at(g: &mut Game, spell: Slot, at: Slot) {
    g.pick(cast(spell));
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        g.choose(object_index(&d, at).unwrap_or(Choice(0)));
    }
}

/// Passes until it is `active`'s turn, in `step`, with priority and an empty stack.
pub(super) fn advance(g: &mut Game, active: Seat, step: TurnStep) {
    loop {
        let d = g.decide();
        if g.s.turn().active() == active
            && g.s.turn().step() == step
            && g.s.stack().is_empty()
            && d.kind == DecisionKind::Priority
        {
            return;
        }
        if d.kind == DecisionKind::Priority {
            g.pick(Opt::Pass);
        } else {
            g.choose(Choice(0));
        }
    }
}

#[test]
fn only_an_opponent_of_its_controller_cannot_target_a_permanent_with_hexproof() {
    let mut g = hexproof_game();
    assert!(g.t.can(Capability::Hexproof));
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let removal = g.give(g.me, REMOVAL.name, Zone::Hand);
    let theirs = g.give(g.them, HEXED.name, Zone::Battlefield);

    // Their creature with hexproof is the only creature: the spell has no legal target.
    assert!(!g.offers_cast(removal));

    let mine = g.give(g.me, HEXED.name, Zone::Battlefield);
    let plain = g.give(g.them, PLAIN.name, Zone::Battlefield);
    g.pick(cast(removal));
    let offered = offered(&mut g);
    assert!(offered.contains(&mine), "its controller can target it");
    assert!(offered.contains(&plain));
    assert!(!offered.contains(&theirs), "an opponent cannot target it");
}

#[test]
fn hexproof_gained_in_response_counters_the_spell_and_ends_with_the_turn() {
    let mut g = hexproof_game();
    for _ in 0..4 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let first = g.give(g.me, REMOVAL.name, Zone::Hand);
    let warded = g.give(g.them, WARDED.name, Zone::Battlefield);

    cast_at(&mut g, first, warded);
    let d = g.current();
    g.choose(index_of(&d, Opt::Pass).unwrap());
    g.pick(Opt::Activate {
        slot: warded,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
    assert!(g.s.keywords(&g.t, warded).contains(Keywords::HEXPROOF));
    g.pass_both();
    // The target became illegal, so the spell did nothing (see CR 608.2b).
    assert_eq!(g.s.object(first).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(warded).zone(), Zone::Battlefield);

    let second = g.give(g.me, REMOVAL.name, Zone::Hand);
    assert!(!g.offers_cast(second), "hexproof lasts until the turn ends");

    let (me, them) = (g.me, g.them);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert!(!g.s.keywords(&g.t, warded).contains(Keywords::HEXPROOF));
    advance(&mut g, me, TurnStep::PrecombatMain);
    cast_at(&mut g, second, warded);
    g.pass_both();
    assert_eq!(g.s.object(warded).zone(), Zone::Graveyard);
}

#[test]
fn two_stun_counters_keep_a_permanent_tapped_through_two_untap_steps() {
    let mut g = stun_game();
    assert!(g.t.can(Capability::Stun));
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let creature = g.give(g.them, PLAIN.name, Zone::Battlefield);
    g.s.board().set_tapped(creature, true);

    cast_at(&mut g, stunner, creature);
    g.pass_both();
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 2);

    let stuns = |g: &Game| {
        (
            g.s.object(creature).is_tapped(),
            g.s.counters_of(creature, CounterKind::Stun),
        )
    };
    let (me, them) = (g.me, g.them);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(
        stuns(&g),
        (true, 1),
        "the first untap step removes a counter"
    );
    advance(&mut g, me, TurnStep::PrecombatMain);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(stuns(&g), (true, 0), "the second removes the last");
    advance(&mut g, me, TurnStep::PrecombatMain);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(stuns(&g), (false, 0), "the third untaps it");
}

#[test]
fn an_effect_that_would_untap_a_stunned_permanent_removes_a_counter_instead() {
    let mut g = stun_game();
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let untapper = g.give(g.me, UNTAPPER.name, Zone::Hand);
    let creature = g.give(g.me, PLAIN.name, Zone::Battlefield);
    g.s.board().set_tapped(creature, true);
    cast_at(&mut g, stunner, creature);
    g.pass_both();

    cast_at(&mut g, untapper, creature);
    g.pass_both();
    assert!(g.s.object(creature).is_tapped());
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 1);
}

#[test]
fn an_untapped_permanent_keeps_its_stun_counters_when_an_effect_would_untap_it() {
    let mut g = stun_game();
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let untapper = g.give(g.me, UNTAPPER.name, Zone::Hand);
    let creature = g.give(g.me, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, stunner, creature);
    g.pass_both();

    // Only a tapped permanent would become untapped (see CR 701.26b), so nothing is replaced.
    cast_at(&mut g, untapper, creature);
    g.pass_both();
    assert!(!g.s.object(creature).is_tapped());
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 2);
}

/// A free sorcery that puts itself onto the battlefield with a stun counter, the way a
/// reanimation spell returns a creature "with a stun counter on it".
static STUNNED_ARRIVAL: CardDef = CardDef {
    name: "Test Stunned Arrival",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&put_onto_battlefield(&PutOnto {
            objects: Objects::This,
            under: None,
            tapped: false,
            linked: false,
            attacking: None,
            counters: Some((CounterKind::Stun, 1)),
        }))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ARRIVAL_CARDS: CardTable = CardTable::new(&[&LAND, &STUNNED_ARRIVAL]);

/// A permanent that arrives with a stun counter needs the stun rules as much as one that is
/// given the counter later: without the capability its untap step would ignore the counter.
#[test]
fn putting_a_permanent_onto_the_battlefield_with_a_stun_counter_enables_stun() {
    let g = Game::with(
        &ARRIVAL_CARDS,
        &[(19, LAND.name), (1, STUNNED_ARRIVAL.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::Stun));
}

static DEATHTOUCH_ARRIVAL: CardDef = CardDef {
    name: "Test Deathtouch Arrival",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&put_onto_battlefield(&PutOnto {
            objects: Objects::This,
            under: None,
            tapped: false,
            linked: false,
            attacking: None,
            counters: Some((CounterKind::Deathtouch, 1)),
        }))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static KEYWORD_ARRIVAL_CARDS: CardTable = CardTable::new(&[&LAND, &DEATHTOUCH_ARRIVAL]);

/// A permanent put onto the battlefield with a keyword counter enables keyword-counter layers
/// and the keyword's own capability through the same walk as `Effect::AddCounters`.
#[test]
fn putting_a_permanent_onto_the_battlefield_with_a_keyword_counter_enables_its_capabilities() {
    let g = Game::with(
        &KEYWORD_ARRIVAL_CARDS,
        &[(19, LAND.name), (1, DEATHTOUCH_ARRIVAL.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::KeywordCounters));
    assert!(g.t.can(Capability::LayerInputs));
    assert!(g.t.can(Capability::Deathtouch));
}

const BLUE_BLACK: Colors = Colors::BLUE.union(Colors::BLACK);

const fn instant(name: &'static str, colors: Colors) -> Face {
    Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .named(name)
        .types(Types::INSTANT)
        .colors(colors)
}

static READ_CAST_COLORS: CardDef = instant("Read cast colors", Colors::GREEN)
    .abilities(&[Ability::spell().effect(&if_then(
        Condition::CastSpellOfColor(Players::EachOpponent, BLUE_BLACK),
        &gain_life(Players::You, 3),
    ))])
    .card();

static MULTICOLORED: CardDef = instant("Multicolored spell", Colors::RED.union(Colors::BLUE))
    .abilities(&[Ability::spell().effect(&gain_life(Players::You, 1))])
    .card();

static BLUE_REMOVAL: CardDef = instant("Blue removal", Colors::BLUE)
    .abilities(&[Ability::spell()
        .targeting(ANY_CREATURE)
        .effect(&destroy(target()))])
    .card();

static RED_REMOVAL: CardDef = instant("Red removal", Colors::RED)
    .abilities(&[Ability::spell()
        .targeting(ANY_CREATURE)
        .effect(&destroy(target()))])
    .card();

static REMOVE_ABILITIES: CardDef = instant("Remove abilities", Colors::RED)
    .abilities(&[Ability::spell().targeting(ANY_CREATURE).effect(&modify(
        target(),
        &[Modification::LoseAllAbilities],
        Duration::EndOfTurn,
    ))])
    .card();

static COLOR_HEXPROOF: CardDef = CardDef {
    name: "Hexproof from blue and black",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::hexproof_from(BLUE_BLACK),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BLUE_SOURCE: CardDef = CardDef {
    name: "Blue source",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        colors: Colors::BLUE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::activated(Cost::NONE)
            .targeting(ANY_CREATURE)
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static PROTECT_AND_REMOVE: CardDef = instant("Protect and remove", Colors::GREEN)
    .abilities(
        &[Ability::spell().targeting(ANY_CREATURE).effect(&sequence(&[
            modify(
                vellum_card::effect::build::permanents_controlled_by(
                    &Players::You,
                    Filter::Types(Types::CREATURE),
                ),
                &[Modification::AddKeywords(Keywords::HEXPROOF_FROM_RED)],
                Duration::EndOfTurn,
            ),
            destroy(target()),
        ]))],
    )
    .card();

static MAKE_RED: CardDef = instant("Make source red", Colors::GREEN)
    .abilities(&[Ability::spell().targeting(ANY_CREATURE).effect(&modify(
        target(),
        &[Modification::SetColorWords(ColorWords::new(Colors::RED))],
        Duration::EndOfTurn,
    ))])
    .card();

const fn player_hexproof(rule: PlayerRules) -> RuleChange {
    RuleChange {
        players: Players::You,
        what: Governed::Player(rule),
        when: When::AsUsual,
    }
}

static PLAYER_HEXPROOF: CardDef = CardDef {
    name: "Player hexproof",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&player_hexproof(
            PlayerRules::HEXPROOF,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static GRANT_PLAYER_HEXPROOF: CardDef = instant("Grant player hexproof from colors", Colors::GREEN)
    .abilities(&[Ability::spell().effect(&change_rule(
        &player_hexproof(PlayerRules::hexproof_from(BLUE_BLACK)),
        Duration::EndOfTurn,
    ))])
    .card();

static BLUE_PLAYER_SPELL: CardDef = instant("Blue player spell", Colors::BLUE)
    .abilities(&[Ability::spell()
        .targeting(&[TargetSpec::player()])
        .effect(&gain_life(target_player(), 5))])
    .card();
static RED_PLAYER_SPELL: CardDef = instant("Red player spell", Colors::RED)
    .abilities(&[Ability::spell()
        .targeting(&[TargetSpec::player()])
        .effect(&gain_life(target_player(), 5))])
    .card();

static COLOR_CARDS: CardTable = CardTable::new(&[
    &LAND,
    &PLAIN,
    &READ_CAST_COLORS,
    &MULTICOLORED,
    &BLUE_REMOVAL,
    &RED_REMOVAL,
    &COLOR_HEXPROOF,
    &BLUE_SOURCE,
    &REMOVE_ABILITIES,
    &MAKE_RED,
    &PROTECT_AND_REMOVE,
    &PLAYER_HEXPROOF,
    &GRANT_PLAYER_HEXPROOF,
    &BLUE_PLAYER_SPELL,
    &RED_PLAYER_SPELL,
]);

fn color_game() -> Game {
    Game::with(
        &COLOR_CARDS,
        &[
            (12, LAND.name),
            (2, READ_CAST_COLORS.name),
            (1, MULTICOLORED.name),
            (1, BLUE_REMOVAL.name),
            (1, RED_REMOVAL.name),
            (1, COLOR_HEXPROOF.name),
            (1, BLUE_SOURCE.name),
            (1, REMOVE_ABILITIES.name),
            (1, MAKE_RED.name),
            (1, PROTECT_AND_REMOVE.name),
            (1, PLAYER_HEXPROOF.name),
            (1, GRANT_PLAYER_HEXPROOF.name),
            (2, BLUE_PLAYER_SPELL.name),
            (1, RED_PLAYER_SPELL.name),
            (1, PLAIN.name),
        ],
        Profile::EXACT,
    )
}

#[test]
fn cast_color_checks_the_named_players_and_only_the_current_turn() {
    let mut g = color_game();
    let (me, them) = (g.me, g.them);
    assert!(g.t.can(Capability::SpellColorsCast));
    let own = g.give(me, MULTICOLORED.name, Zone::Hand);
    let first = g.give(me, READ_CAST_COLORS.name, Zone::Hand);
    let second = g.give(me, READ_CAST_COLORS.name, Zone::Hand);
    let other = g.give(them, MULTICOLORED.name, Zone::Hand);
    let next = g.give(them, READ_CAST_COLORS.name, Zone::Hand);

    g.pick(cast(own));
    g.pass_both();
    assert_eq!(g.s.colors_cast(me), Colors::RED.union(Colors::BLUE));
    g.pick(cast(first));
    g.pass_both();
    assert_eq!(
        g.s.player(me).life(),
        21,
        "your own blue spell does not qualify"
    );

    g.pick(Opt::Pass);
    g.pick(cast(other));
    g.pass_both();
    assert_eq!(g.s.colors_cast(them), Colors::RED.union(Colors::BLUE));
    g.pick(cast(second));
    g.pass_both();
    assert_eq!(
        g.s.player(me).life(),
        24,
        "the opponent's multicolored spell qualifies"
    );

    advance(&mut g, them, TurnStep::PrecombatMain);
    g.pick(cast(next));
    g.pass_both();
    assert_eq!(
        g.s.player(them).life(),
        21,
        "the previous turn does not qualify"
    );
}

#[test]
fn colored_permanent_hexproof_checks_spells_abilities_and_layer_six() {
    let mut g = color_game();
    let (me, them) = (g.me, g.them);
    assert!(g.t.can(Capability::Hexproof));
    let shielded = g.give(them, COLOR_HEXPROOF.name, Zone::Battlefield);
    let blue = g.give(me, BLUE_REMOVAL.name, Zone::Hand);
    let red = g.give(me, RED_REMOVAL.name, Zone::Hand);
    let strip = g.give(me, REMOVE_ABILITIES.name, Zone::Hand);
    assert!(!g.offers_cast(blue));
    assert!(g.offers_cast(red));

    let mine = g.give(me, COLOR_HEXPROOF.name, Zone::Battlefield);
    let source = g.give(me, BLUE_SOURCE.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::own(0),
    });
    let offers = offered(&mut g);
    assert!(
        offers.contains(&mine),
        "a controller can target their own creature"
    );
    assert!(!offers.contains(&shielded), "the ability has a blue source");
    g.pick_object(mine);
    g.pass_both();

    cast_at(&mut g, strip, shielded);
    g.pass_both();
    assert!(g.s.keywords(&g.t, shielded).hexproof_colors().is_empty());
    cast_at(&mut g, blue, shielded);
    g.pass_both();
    assert_eq!(g.s.object(shielded).zone(), Zone::Graveyard);
}

#[test]
fn colored_hexproof_rechecks_a_departed_ability_sources_last_color() {
    let mut g = color_game();
    let (me, them) = (g.me, g.them);
    let source = g.give(me, BLUE_SOURCE.name, Zone::Battlefield);
    let target = g.give(them, PLAIN.name, Zone::Battlefield);
    let make_red = g.give(me, MAKE_RED.name, Zone::Hand);
    let protect = g.give(them, PROTECT_AND_REMOVE.name, Zone::Hand);

    cast_at(&mut g, make_red, source);
    g.pass_both();
    assert_eq!(g.s.colors(&g.t, source), Colors::RED);
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::own(0),
    });
    g.pick_object(target);
    g.pick(Opt::Pass);
    cast_at(&mut g, protect, source);
    g.pass_both();
    assert_eq!(g.s.object(source).zone(), Zone::Graveyard);
    assert_eq!(g.s.colors(&g.t, source), Colors::BLUE);
    g.pass_both();
    assert_eq!(g.s.object(target).zone(), Zone::Battlefield);
}

#[test]
fn player_hexproof_allows_own_spells_and_does_not_protect_permanents() {
    let mut g = color_game();
    let (me, them) = (g.me, g.them);
    g.give(them, PLAYER_HEXPROOF.name, Zone::Battlefield);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    let removal = g.give(me, BLUE_REMOVAL.name, Zone::Hand);
    let blue = g.give(me, BLUE_PLAYER_SPELL.name, Zone::Hand);

    g.pick(cast(blue));
    assert_eq!(
        g.s.stack().last().unwrap().targets.as_slice()[0].as_player(),
        Some(me)
    );
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
    cast_at(&mut g, removal, creature);
    g.pass_both();
    assert_eq!(g.s.object(creature).zone(), Zone::Graveyard);

    advance(&mut g, them, TurnStep::PrecombatMain);
    let own = g.give(them, BLUE_PLAYER_SPELL.name, Zone::Hand);
    g.pick(cast(own));
    g.pick(Opt::Player(them));
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 25);
}

#[test]
fn player_hexproof_from_colors_applies_to_existing_targets_until_end_of_turn() {
    let mut g = color_game();
    let (me, them) = (g.me, g.them);
    let blue = g.give(me, BLUE_PLAYER_SPELL.name, Zone::Hand);
    let red = g.give(me, RED_PLAYER_SPELL.name, Zone::Hand);
    let protect = g.give(them, GRANT_PLAYER_HEXPROOF.name, Zone::Hand);

    g.pick(cast(blue));
    g.pick(Opt::Player(them));
    let priority = g.current();
    assert_eq!(priority.player, me);
    g.choose(index_of(&priority, Opt::Pass).unwrap());
    assert_eq!(g.current().player, them);
    g.pick(cast(protect));
    g.pass_both();
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 20);

    g.pick(cast(red));
    g.pick(Opt::Player(them));
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 25);

    advance(&mut g, them, TurnStep::PrecombatMain);
    advance(&mut g, me, TurnStep::PrecombatMain);
    let next = g.give(me, BLUE_PLAYER_SPELL.name, Zone::Hand);
    g.pick(cast(next));
    g.pick(Opt::Player(them));
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 30);
}

/// "This creature enters tapped with a stun counter on it", as Tonberry says
/// ([`vellum_card::phrases::enters_tapped_with_counters`]).
static STUNNED_ENTRY: CardDef = CardDef {
    name: "Test Stunned Entry",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(1),
        abilities: &vellum_card::phrases::enters_tapped_with_counters(
            &vellum_card::Replacement::enters_with_counters(
                CounterKind::Stun,
                &vellum_card::Amount::Fixed(1),
            ),
        ),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ENTRY_CARDS: CardTable = CardTable::new(&[&LAND, &STUNNED_ENTRY]);

/// It enters tapped with its counter (CR 614.1c), keeps the game's stun rules, stays tapped
/// through its controller's next untap step while the counter comes off, and untaps in the
/// one after (CR 122.1d).
#[test]
fn a_creature_that_enters_tapped_with_a_stun_counter_untaps_on_the_second_untap_step() {
    let mut g = Game::with(
        &ENTRY_CARDS,
        &[(19, LAND.name), (1, STUNNED_ENTRY.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::Stun));
    let creature = g.give(g.me, STUNNED_ENTRY.name, Zone::Hand);
    g.pick(cast(creature));
    g.pass_both();
    let stun = |g: &Game| {
        (
            g.s.object(creature).zone(),
            g.s.object(creature).is_tapped(),
            g.s.counters_of(creature, CounterKind::Stun),
        )
    };
    assert_eq!(stun(&g), (Zone::Battlefield, true, 1));
    let (me, them) = (g.me, g.them);
    advance(&mut g, them, TurnStep::PrecombatMain);
    advance(&mut g, me, TurnStep::PrecombatMain);
    assert_eq!(
        stun(&g),
        (Zone::Battlefield, true, 0),
        "the first untap step removes it"
    );
    advance(&mut g, them, TurnStep::PrecombatMain);
    advance(&mut g, me, TurnStep::PrecombatMain);
    assert_eq!(
        stun(&g),
        (Zone::Battlefield, false, 0),
        "the second untaps it"
    );
}
