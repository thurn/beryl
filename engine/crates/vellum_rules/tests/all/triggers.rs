//! A trigger is an event, a subject and players (`vellum_card::Trigger`): the products no
//! printed card of the pool says, each matched by the code that matches the pool's.

mod combat;

use vellum_card::effect::build::{gain_life, if_then, you};
use vellum_card::{CastingKind, CastingOption, Condition, FaceIx, ManaColor, ManaCost, card};

use super::begin;
use super::events::{put, resolve_all};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, Castings, Face, LayerSpec, Modification, Objects, Players, Subject, Subtype,
    Subtypes, Trigger, TriggerEvent, Types,
};
use crate::facade::filter::Filter;
use crate::facade::fixed::Fixed;
use crate::facade::game::Game as RunningGame;
use crate::facade::ids::Seat;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Entry, Event, Reason};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, GameTable, Opt, Profile, Scratch, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// A permanent with one triggered ability: "[trigger], you gain 1 life."
macro_rules! listener {
    ($name:ident, $text:literal, $trigger:expr) => {
        static $name: CardDef = CardDef {
            name: $text,
            shape: vellum_card::definition::Shape::Single,
            faces: &[Face {
                types: Types::ARTIFACT,
                abilities: &[Ability::triggered(&$trigger).effect(&gain_life(you(), 1))],
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: &[],
        };
    };
}

static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static BEAR: CardDef = CardDef {
    name: "Test Bear",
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
static KNIGHT: CardDef = CardDef {
    name: "Test Knight",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Knight])),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static ARTIFACT: CardDef = CardDef {
    name: "Test Artifact",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
// "Whenever an opponent casts a spell".
listener!(
    HECKLER,
    "Test Heckler",
    Trigger::casts(Players::EachOpponent, Filter::Any)
);
// "Whenever you cast a noncreature spell".
listener!(
    PURIST,
    "Test Purist",
    Trigger::casts(Players::You, Filter::Not(&Filter::Types(Types::CREATURE)))
);
// "At the beginning of each of your main phases".
listener!(
    METRONOME,
    "Test Metronome",
    Trigger::main_phase(Players::You)
);
// "Whenever a player draws a card".
listener!(ARCHIVE, "Test Archive", Trigger::draws(Players::EachPlayer));
listener!(
    EXTRA_DRAWS,
    "Test Extra Draws",
    Trigger::draws(Players::EachPlayer).except_first_in_draw_step()
);
// "Whenever you attack with one or more Knights".
listener!(
    MARSHAL,
    "Test Marshal",
    Trigger::of(
        TriggerEvent::PlayerAttacks,
        Subject::A(Filter::Subtype(Subtype::Knight)),
    )
    .whose(Players::You)
);

/// A creature that triggers when its controller attacks with another creature.
static CAPTAIN: CardDef = CardDef {
    name: "Test Captain",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::triggered(
            &Trigger::of(
                TriggerEvent::PlayerAttacks,
                Subject::Another(Filter::Types(Types::CREATURE)),
            )
            .whose(Players::You),
        )
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

// "When this leaves the battlefield".
listener!(
    KEEPSAKE,
    "Test Keepsake",
    Trigger::of(TriggerEvent::Leaves, Subject::This)
);
/// "Whenever a creature dies, you gain 1 life", on a creature, which sees itself die too.
static MOURNER: CardDef = CardDef {
    name: "Test Mourner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::of(
            TriggerEvent::Dies,
            Subject::A(Filter::Types(Types::CREATURE)),
        ))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &BEAR,
    &KNIGHT,
    &HECKLER,
    &PURIST,
    &ARTIFACT,
    &METRONOME,
    &ARCHIVE,
    &MARSHAL,
    &KEEPSAKE,
    &MOURNER,
    &CAPTAIN,
    &EXTRA_DRAWS,
]);

const DECK: &Decklist = &[
    (2, "Test Bear"),
    (2, "Test Knight"),
    (1, "Test Heckler"),
    (1, "Test Purist"),
    (1, "Test Artifact"),
    (1, "Test Metronome"),
    (1, "Test Archive"),
    (1, "Test Marshal"),
    (1, "Test Captain"),
    (1, "Test Keepsake"),
    (2, "Test Mourner"),
    (1, "Test Extra Draws"),
    (27, "Test Land"),
];

/// A game in the starting player's first main phase, each player with a land in hand so
/// that every main phase of theirs is a decision.
fn game() -> (GameTable, State, Seat) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    for player in Seat::BOTH {
        let land = crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Library)))
            .find(|&slot| s.definition_name(&t, slot) == "Test Land")
            .unwrap();
        s.move_object(&mut event::Sink::off(), land, Zone::Hand, Place::Top)
            .unwrap();
    }
    let p = s.turn().starting_player();
    (t, s, p)
}

/// `player` casting `name`, as the event of it.
fn cast(t: &GameTable, s: &State, player: Seat, name: &str) -> Event {
    Event::Cast {
        spell: s.object_ref(super::events::find(s, t, player, name)),
        controller: player,
        targets: Fixed::default(),
        x: 0,
        costs: Castings::default(),
        flashback: false,
        from: Zone::Hand,
        replicates: 0,
    }
}

#[test]
fn a_cast_trigger_is_for_the_players_it_names() {
    let (t, mut s, p) = game();
    let q = p.opponent();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, p, "Test Heckler");
    let mine = cast(&t, &s, p, "Test Bear");
    event::settle(&mut s, &t, &mut x.events, mine).unwrap();
    assert!(s.triggers().is_empty(), "not its controller's spell");
    let theirs = cast(&t, &s, q, "Test Bear");
    event::settle(&mut s, &t, &mut x.events, theirs).unwrap();
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].info.player(), q, "the player who cast it");
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(p).life(), 21);
}

#[test]
fn a_cast_trigger_reads_its_subject_of_the_spell() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, p, "Test Purist");
    let creature = cast(&t, &s, p, "Test Bear");
    event::settle(&mut s, &t, &mut x.events, creature).unwrap();
    assert!(s.triggers().is_empty(), "a creature spell");
    let artifact = cast(&t, &s, p, "Test Artifact");
    event::settle(&mut s, &t, &mut x.events, artifact).unwrap();
    assert_eq!(s.triggers().len(), 1);
    let theirs = cast(&t, &s, p.opponent(), "Test Artifact");
    event::settle(&mut s, &t, &mut x.events, theirs).unwrap();
    assert_eq!(s.triggers().len(), 1, "not an opponent's");
}

const KICKED: Condition = Condition::Paid(CastingKind::Kicker);
const UNKICKED: Condition = Condition::Not(&KICKED);
const KICKABLE: Face = Face::EMPTY
    .types(Types::SORCERY)
    .cost(ManaCost::generic(1))
    .casting(&[CastingOption::Kicker {
        cost: ManaCost::generic(1),
        min_x: 0,
    }]);
const ON_CAST: Ability = Ability::triggered(&Trigger::CAST).on_the_stack();
static KICKER: CardDef = card(
    "Test Kicker",
    &[KICKABLE.abilities(&[ON_CAST.only_if(&KICKED).effect(&gain_life(you(), 1))])],
);
static NO_KICKER: CardDef = card(
    "Test No Kicker",
    &[KICKABLE.abilities(&[ON_CAST.effect(&if_then(UNKICKED, &gain_life(you(), 1)))])],
);
static KICKER_CARDS: CardTable = CardTable::new(&[&LAND, &KICKER, &NO_KICKER]);
const KICKER_DECK: &Decklist = &[(16, LAND.name), (1, KICKER.name), (1, NO_KICKER.name)];

#[test]
fn a_cast_trigger_checks_kicker_even_after_the_spell_is_countered() {
    for (card, costs, countered, triggers, life) in [
        (&KICKER, Castings::only(0), true, 1, 21),
        (&KICKER, Castings::only(0), false, 1, 21),
        (&KICKER, Castings::NONE, false, 0, 20),
        (&NO_KICKER, Castings::NONE, true, 1, 21),
    ] {
        let mut g = super::cast::Game::with(&KICKER_CARDS, KICKER_DECK, Profile::EXACT);
        let source = g.give(g.me, card.name, Zone::Hand);
        let added = g.s.add_mana(g.me, None, ManaColor::White, 2).unwrap();
        g.x.events.push(added);
        g.pick(Opt::Cast {
            slot: source,
            face: FaceIx::FRONT,
            costs,
        });
        assert_eq!(g.s.stack().len(), 1 + triggers);
        if countered {
            let spell = g.s.spell(g.s.object_ref(source)).unwrap();
            let mut game = RunningGame::new(&mut g.s, &g.t, &mut g.x.events);
            assert!(
                crate::facade::actions::counter::counter(&mut game, spell, Zone::Graveyard)
                    .unwrap()
            );
        }
        g.pass_both();
        assert_eq!(g.s.player(g.me).life(), life);
    }
}

const SECOND_KICKED: Condition = Condition::Paid(CastingKind::SecondKicker);
static DUAL_KICKER: CardDef = card(
    "Test Dual Kicker",
    &[Face::EMPTY
        .types(Types::CREATURE)
        .cost(ManaCost::generic(1))
        .power_toughness(2, 2)
        .casting(&[
            CastingOption::Kicker {
                cost: ManaCost::new(0, [0, 0, 0, 0, 1, 0]),
                min_x: 0,
            },
            CastingOption::Kicker {
                cost: ManaCost::new(1, [0, 1, 0, 0, 0, 0]),
                min_x: 0,
            },
        ])
        .abilities(&[
            ON_CAST.only_if(&KICKED).effect(&gain_life(you(), 1)),
            ON_CAST
                .only_if(&SECOND_KICKED)
                .effect(&gain_life(you(), 10)),
        ])],
);
static DUAL_KICKER_CARDS: CardTable = CardTable::new(&[&LAND, &DUAL_KICKER]);
const DUAL_KICKER_DECK: &Decklist = &[(16, LAND.name), (1, DUAL_KICKER.name)];

#[test]
fn dual_kicker_cast_triggers_distinguish_both_kickers_even_when_countered() {
    for (costs, countered, expected_triggers, expected_life) in [
        (Castings::NONE, false, 0, 20),
        (Castings::only(0), false, 1, 21),
        (Castings::only(1), false, 1, 30),
        (Castings::only(0).with(1), false, 2, 31),
        (Castings::only(0).with(1), true, 2, 31),
    ] {
        let mut g = super::cast::Game::with(&DUAL_KICKER_CARDS, DUAL_KICKER_DECK, Profile::EXACT);
        let source = g.give(g.me, DUAL_KICKER.name, Zone::Hand);
        for (color, n) in [(ManaColor::Green, 2), (ManaColor::Blue, 2)] {
            let added = g.s.add_mana(g.me, None, color, n).unwrap();
            g.x.events.push(added);
        }
        g.pick(Opt::Cast {
            slot: source,
            face: FaceIx::FRONT,
            costs,
        });
        while g.current().kind == crate::facade::DecisionKind::PaymentPlan {
            g.choose(crate::facade::Choice(0));
        }
        if expected_triggers == 2 {
            let d = g.current();
            assert_eq!(d.kind, crate::facade::DecisionKind::TriggerOrder);
            g.choose(crate::facade::Choice(0));
        }
        assert_eq!(g.s.stack().len(), 1 + expected_triggers);
        if countered {
            let spell = g.s.spell(g.s.object_ref(source)).unwrap();
            let mut game = RunningGame::new(&mut g.s, &g.t, &mut g.x.events);
            assert!(
                crate::facade::actions::counter::counter(&mut game, spell, Zone::Graveyard)
                    .unwrap()
            );
        }
        while !g.s.stack().is_empty() {
            g.pass_both();
        }
        assert_eq!(g.s.player(g.me).life(), expected_life);
    }
}

/// Both main-phase events match an ordinary trigger for its controller.
#[test]
fn a_main_phase_trigger_matches_its_controllers_main_phase_events() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, p, "Test Metronome");
    for step in [TurnStep::PrecombatMain, TurnStep::PostcombatMain] {
        for active in [p.opponent(), p] {
            let event = Event::StepBegins {
                turn: s.turn().number(),
                step,
                active,
            };
            event::settle(&mut s, &t, &mut x.events, event).unwrap();
            assert_eq!(s.triggers().len(), usize::from(active == p));
            resolve_all(&t, &mut s, &mut x);
        }
    }
    assert_eq!(s.player(p).life(), 22);
}

#[test]
fn a_draw_trigger_fires_once_for_each_card_whoever_draws() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, p, "Test Archive");
    for (player, cards) in [(p, 1), (p.opponent(), 2)] {
        event::settle(&mut s, &t, &mut x.events, Event::Draw { player, cards }).unwrap();
    }
    let drew: Vec<Seat> = s.triggers().iter().map(|tr| tr.info.player()).collect();
    assert_eq!(drew, [p, p.opponent(), p.opponent()]);
}

#[test]
fn a_draw_batch_can_include_the_exempt_first_draw() {
    let mut g = super::cast::Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, EXTRA_DRAWS.name, Zone::Battlefield);
    g.at(g.them, TurnStep::Draw);
    let mut game = RunningGame::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::zones::drawing::draw(&mut game, g.them, 3).unwrap();
    // An extra draw in the same step and a draw by the nonactive player both count.
    crate::facade::zones::drawing::draw(&mut game, g.them, 1).unwrap();
    crate::facade::zones::drawing::draw(&mut game, g.me, 1).unwrap();
    let drew: Vec<Seat> = g.s.triggers().iter().map(|tr| tr.info.player()).collect();
    assert_eq!(drew, [g.them, g.them, g.them, g.me]);
}

#[test]
fn an_attack_trigger_counts_the_attackers_its_subject_accepts() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, p, "Test Marshal");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let knights = [
        put(&t, &mut s, &mut x, p, "Test Knight"),
        put(&t, &mut s, &mut x, p, "Test Knight"),
    ];
    let attack = |attackers: Bitboard<_>| Event::Attack {
        player: p,
        attackers,
    };
    event::settle(&mut s, &t, &mut x.events, attack(Bitboard::single(bear))).unwrap();
    assert!(s.triggers().is_empty(), "no Knight attacks");
    let all: Bitboard<_> = knights.into_iter().chain([bear]).collect();
    event::settle(&mut s, &t, &mut x.events, attack(all)).unwrap();
    assert_eq!(s.triggers().len(), 1, "once, however many");
    assert_eq!(s.triggers()[0].info.amount, 2, "the Knights, not the Bear");
}

#[test]
fn an_attack_trigger_that_counts_other_attackers_excludes_its_source() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    let captain = put(&t, &mut s, &mut x, p, "Test Captain");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let attack = |attackers| Event::Attack {
        player: p,
        attackers,
    };
    let attacking_alone = attack(Bitboard::single(captain));
    event::settle(&mut s, &t, &mut x.events, attacking_alone).unwrap();
    assert!(s.triggers().is_empty());

    let attacking_together = attack([captain, bear].into_iter().collect());
    event::settle(&mut s, &t, &mut x.events, attacking_together).unwrap();
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].info.amount, 1);
}

/// Moves the permanents in `slots` to `to` together, as one event.
fn move_together(t: &GameTable, s: &mut State, x: &mut Scratch, slots: &[Slot], to: Zone) {
    let batch: Bitboard<Slot> = slots.iter().copied().collect();
    event::move_batch(
        s,
        t,
        &mut x.events,
        batch,
        to,
        Reason::Effect,
        Entry::default(),
    )
    .unwrap();
}

#[test]
fn creatures_that_die_together_each_see_the_others_die() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    let mourners = [
        put(&t, &mut s, &mut x, p, "Test Mourner"),
        put(&t, &mut s, &mut x, p, "Test Mourner"),
    ];
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let dying = [mourners[0], mourners[1], bear];
    let refs = dying.map(|slot| s.object_ref(slot));
    move_together(&t, &mut s, &mut x, &dying, Zone::Graveyard);
    assert_eq!(s.triggers().len(), 6, "each Mourner sees all three die");
    for r in refs {
        let row = s.last_known(r).expect("last-known information of each");
        assert!(row.derived.types.contains(Types::CREATURE) && !row.token);
        let seen = s.triggers().iter().filter(|tr| tr.info.object == Some(r));
        assert_eq!(seen.count(), 2, "both Mourners saw it");
    }
    let life = s.player(p).life();
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(p).life(), life + 6);
    assert!(
        s.last_known_rows().is_empty(),
        "forgotten once nothing names a row"
    );
}

#[test]
fn a_creature_that_is_exiled_does_not_die() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    let mourner = put(&t, &mut s, &mut x, p, "Test Mourner");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    move_together(&t, &mut s, &mut x, &[bear], Zone::Exile);
    assert!(s.triggers().is_empty() && s.last_known_rows().is_empty());
    move_together(&t, &mut s, &mut x, &[mourner], Zone::Hand);
    assert!(s.triggers().is_empty(), "nor does one returned to a hand");
}

#[test]
fn a_leaves_trigger_fires_for_every_zone() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    for to in [Zone::Exile, Zone::Hand] {
        let keepsake = put(&t, &mut s, &mut x, p, "Test Keepsake");
        let left = s.object_ref(keepsake);
        move_together(&t, &mut s, &mut x, &[keepsake], to);
        assert_eq!(s.triggers().len(), 1, "to {to:?}");
        assert_eq!(s.triggers()[0].info.object, Some(left));
        assert!(
            s.last_known(left)
                .is_some_and(|row| row.derived.types == Types::ARTIFACT)
        );
        resolve_all(&t, &mut s, &mut x);
        assert!(s.last_known_rows().is_empty());
        if to == Zone::Exile {
            // Back to the hand, for the next zone.
            s.move_object(&mut event::Sink::off(), keepsake, Zone::Hand, Place::Top)
                .unwrap();
        }
    }
}

/// "Creatures have 'Whenever this creature attacks, you gain 1 life.'"
static WARCRY: CardDef = CardDef {
    name: "Test Warcry",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::grant(0)],
        })],
        grants: &[Ability::triggered(&Trigger::ATTACKS).effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Creatures lose all abilities."
static HUSH: CardDef = CardDef {
    name: "Test Hush",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::LoseAllAbilities],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Creatures have 'When this creature dies, you gain 1 life.'"
static WAKE: CardDef = CardDef {
    name: "Test Wake",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        grants: &[Ability::triggered(&Trigger::DIES).effect(&gain_life(you(), 1))],
        ..WARCRY.faces[0]
    }],
    tokens: &[],
};
static GRANTING: CardTable = CardTable::new(&[&LAND, &BEAR, &WARCRY, &HUSH, &WAKE]);
const GRANTING_DECK: &Decklist = &[
    (2, "Test Bear"),
    (2, "Test Warcry"),
    (1, "Test Hush"),
    (20, "Test Land"),
];

/// A game of [`GRANTING_DECK`] at its first turn, and the starting player.
fn granting_game() -> (GameTable, State, Seat) {
    let t = GameTable::new(Format::CONSTRUCTED, &GRANTING, [GRANTING_DECK; 2]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().starting_player();
    (t, s, p)
}

/// `bear` attacking alone, as `p` declares it, matched against the triggers: how many trigger.
fn attacks(t: &GameTable, s: &mut State, x: &mut Scratch, p: Seat, bear: Slot) -> usize {
    let attack = Event::Attack {
        player: p,
        attackers: Bitboard::single(bear),
    };
    event::settle(s, t, &mut x.events, attack).unwrap();
    s.triggers().len()
}

/// Each row of the table of grants that grants a creature a triggered ability is one instance
/// of it (CR 113.2c), so two Warcries make the creature's attack trigger twice. The creature is
/// each trigger's source and the granted ability resolves from the granting card's grants.
#[test]
fn a_granted_attack_trigger_fires_once_for_each_row() {
    let (t, mut s, p) = granting_game();
    let mut x = Scratch::new();
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    put(&t, &mut s, &mut x, p, "Test Warcry");
    put(&t, &mut s, &mut x, p, "Test Warcry");
    assert_eq!(attacks(&t, &mut s, &mut x, p, bear), 2);
    for tr in s.triggers() {
        assert_eq!(tr.of.source.map(|r| r.slot), Some(bear));
        assert_eq!(tr.of.controller.seat(), p);
    }
    let life = s.player(p).life();
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(p).life(), life + 2);
}

/// An effect that removes all abilities removes a granted trigger whose grant came before it,
/// and not one whose grant came after it (see CR 613.7).
#[test]
fn losing_all_abilities_removes_a_granted_trigger_only_from_before() {
    for (first, second, triggers) in [
        ("Test Warcry", "Test Hush", 0),
        ("Test Hush", "Test Warcry", 1),
    ] {
        let (t, mut s, p) = granting_game();
        let mut x = Scratch::new();
        let bear = put(&t, &mut s, &mut x, p, "Test Bear");
        put(&t, &mut s, &mut x, p, first);
        put(&t, &mut s, &mut x, p, second);
        assert_eq!(
            attacks(&t, &mut s, &mut x, p, bear),
            triggers,
            "{first}, then {second}"
        );
    }
}

/// A granted "dies" trigger would have to be matched against the permanent as it last
/// existed, which the table of grants does not keep, so no table is built with one.
#[test]
fn a_granted_dies_trigger_is_refused() {
    let deck: &Decklist = &[(1, "Test Wake"), (20, "Test Land")];
    let refused = GameTable::new(Format::CONSTRUCTED, &GRANTING, [deck; 2]).err();
    assert_eq!(
        refused,
        Some(vellum_kernel::table::TableError::Granted { card: "Test Wake" })
    );
}
