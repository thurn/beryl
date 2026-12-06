//! Modal casts and their copies, driven through the engine's decisions.

use beryl_card::{
    Ability, Amount, CardDef, Effect, Face, Filter, Modal, Mode, Objects, Players, Purpose, SpecIx,
    TargetSpec, Types, definition::Shape,
};
use beryl_kernel::format::Format;

use crate::facade::profile::Stops;
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, GameTable, Opt, Profile, Replay, Scratch, Seat,
    Slot, State, apply,
};

use super::cast::{cast, index_of, object_index};
use super::chosen::to_hand;
use super::{LAND, begin, decide};

const TARGET: Objects = Objects::Target(SpecIx::new(0));
const CREATURE: &[TargetSpec] = &[TargetSpec::creature()];
const MODES: &[Mode] = &[
    Mode {
        effect: &Effect::ReturnToHand(TARGET),
        targets: CREATURE,
    },
    Mode {
        effect: &Effect::PutIntoGraveyard(TARGET),
        targets: &[TargetSpec::permanent(Filter::Any)],
    },
    Mode {
        effect: &Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(2),
        },
        targets: &[],
    },
];
const REPEATED_MODES: &[Mode] = &[
    MODES[0],
    MODES[1],
    MODES[2],
    Mode {
        effect: &Effect::Sequence(&[
            Effect::ReturnToHand(TARGET),
            Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(3),
            },
        ]),
        targets: CREATURE,
    },
];

const INSTANT: Face = Face {
    types: Types::INSTANT,
    ..Face::EMPTY
};

const fn instant(name: &'static str, faces: &'static [Face]) -> CardDef {
    CardDef {
        name,
        shape: Shape::Single,
        faces,
        tokens: &[],
    }
}

static ONE: CardDef = instant(
    "Test Single Mode",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            choose: 1,
            repeat: false,
            modes: MODES,
        })],
        ..INSTANT
    }],
);
static THREE: CardDef = instant(
    "Test Three Modes",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            choose: 3,
            repeat: true,
            modes: REPEATED_MODES,
        })],
        ..INSTANT
    }],
);
static BOUNCE: CardDef = instant(
    "Test Interrupting Bounce",
    &[Face {
        abilities: &[Ability::spell()
            .targeting(CREATURE)
            .effect(&Effect::ReturnToHand(TARGET))],
        ..INSTANT
    }],
);
static COPY: CardDef = instant(
    "Test Retargeting Copy",
    &[Face {
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::CopySpell {
                spells: TARGET,
                count: Amount::Fixed(1),
                except: None,
                new_targets: true,
            })],
        ..INSTANT
    }],
);
static CREATURE_A: CardDef = CardDef {
    name: "Test Creature A",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CREATURE_B: CardDef = CardDef {
    name: "Test Creature B",
    ..CREATURE_A
};
static CARDS: CardTable = CardTable::new(&[
    &ONE,
    &THREE,
    &BOUNCE,
    &COPY,
    &CREATURE_A,
    &CREATURE_B,
    &LAND,
]);
const DECK: &[(u8, &str)] = &[
    (3, ONE.name),
    (3, THREE.name),
    (3, BOUNCE.name),
    (3, COPY.name),
    (3, CREATURE_A.name),
    (3, CREATURE_B.name),
    (22, LAND.name),
];

struct Game {
    table: GameTable,
    state: State,
    seat: Seat,
}

impl Game {
    fn new() -> Self {
        let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
        let profile = Profile {
            stops: Stops::Forced,
            ..Profile::EXACT
        };
        let mut state = State::new(&table, 5, profile).unwrap();
        let seat = begin(&table, &mut state).player;
        Self { table, state, seat }
    }

    fn hand(&mut self, card: &CardDef) -> Slot {
        to_hand(&self.table, &mut self.state, self.seat, card.name)
    }

    fn permanent(&mut self, card: &CardDef) -> Slot {
        let slot = self.hand(card);
        self.state
            .move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
            .unwrap();
        slot
    }

    fn next(&mut self) -> Decision {
        decide(&self.table, &mut self.state)
    }

    fn answer(&mut self, choice: Choice) {
        apply(
            &mut self.state,
            &self.table,
            &mut Scratch::new(),
            &mut Replay,
            choice,
        );
    }

    fn option(&mut self, kind: DecisionKind, opt: Opt) {
        let decision = self.next();
        assert_eq!(decision.kind, kind);
        let choice = index_of(&decision, opt).expect("offered option");
        self.answer(choice);
    }

    fn target(&mut self, slot: Slot) {
        let decision = self.next();
        assert_eq!(decision.kind, DecisionKind::Target);
        let choice = object_index(&decision, slot)
            .or_else(|| index_of(&decision, Opt::Object(slot)))
            .expect("offered target");
        self.answer(choice);
    }

    fn cast(&mut self, slot: Slot) {
        self.option(DecisionKind::Priority, cast(slot));
    }

    fn mode(&mut self, index: u8) {
        self.option(DecisionKind::Mode, Opt::Number(index));
    }

    fn resolve(&mut self) -> Decision {
        loop {
            let decision = self.next();
            if decision.kind != DecisionKind::Priority || self.state.stack().is_empty() {
                return decision;
            }
            self.answer(index_of(&decision, Opt::Pass).expect("pass priority"));
        }
    }

    fn life(&self) -> u8 {
        self.state.player(self.seat).life().try_into().unwrap()
    }
}

#[test]
fn a_modal_spell_offers_each_legal_mode_and_uses_only_the_chosen_one() {
    let mut game = Game::new();
    let spell = game.hand(&ONE);
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    let d = game.next();
    assert_eq!(d.prompt.purpose, Purpose::Modes);
    assert_eq!(d.len(), 3);
    game.mode(0);
    game.target(creature);
    game.resolve();
    assert_eq!(game.state.object(creature).zone(), Zone::Hand);
    assert_eq!(game.life(), life);
}

#[test]
fn a_mode_without_its_required_target_is_omitted() {
    let mut game = Game::new();
    let spell = game.hand(&ONE);
    game.cast(spell);
    let d = game.next();
    assert_eq!(d.kind, DecisionKind::Mode);
    assert_eq!(d.len(), 1);
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(2)));
}

#[test]
fn a_repeatable_mode_can_be_chosen_three_times() {
    let mut game = Game::new();
    let spell = game.hand(&THREE);
    let life = game.life();
    game.cast(spell);
    for _ in 0..3 {
        game.mode(2);
    }
    game.resolve();
    assert_eq!(game.life(), life + 6);
    assert!(game.state.spell_modes(spell).is_empty());
}

#[test]
fn chosen_modes_ask_targets_and_resolve_in_printed_order() {
    let mut game = Game::new();
    let spell = game.hand(&THREE);
    let creature = game.permanent(&CREATURE_A);
    let land = game.permanent(&LAND);
    let life = game.life();
    game.cast(spell);
    for index in [2, 1, 0] {
        game.mode(index);
    }
    let first = game.next();
    assert_eq!(object_index(&first, land), None);
    game.target(creature);
    let second = game.next();
    assert!(object_index(&second, land).is_some());
    game.target(creature);
    let row = game.state.stack().last().unwrap();
    let specs: Vec<_> = row
        .targets
        .iter()
        .map(|target| target.spec().get())
        .collect();
    assert_eq!(specs, [0, 1]);
    game.resolve();
    assert_eq!(game.state.object(creature).zone(), Zone::Hand);
    assert_eq!(game.life(), life + 2);
}

#[test]
fn a_modal_spell_resolves_independent_instructions_in_a_mode_with_an_illegal_target() {
    let mut game = Game::new();
    let (spell, bounce) = (game.hand(&THREE), game.hand(&BOUNCE));
    let (first, second) = (game.permanent(&CREATURE_A), game.permanent(&CREATURE_B));
    let life = game.life();
    game.cast(spell);
    for index in [1, 2, 3] {
        game.mode(index);
    }
    game.target(second);
    game.target(first);
    game.cast(bounce);
    game.target(first);
    game.resolve();
    assert_eq!(game.state.object(first).zone(), Zone::Hand);
    assert_eq!(game.state.object(second).zone(), Zone::Graveyard);
    assert_eq!(game.life(), life + 5);
}

#[test]
fn a_modal_spell_with_all_targets_illegal_does_not_resolve() {
    let mut game = Game::new();
    let (spell, bounce) = (game.hand(&THREE), game.hand(&BOUNCE));
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    for index in [0, 0, 2] {
        game.mode(index);
    }
    game.target(creature);
    game.target(creature);
    game.cast(bounce);
    game.target(creature);
    game.resolve();
    assert_eq!(game.state.object(spell).zone(), Zone::Graveyard);
    assert_eq!(game.life(), life);
}

#[test]
fn a_copy_keeps_its_modes_and_can_choose_new_targets_for_each() {
    let mut game = Game::new();
    let (spell, copy) = (game.hand(&THREE), game.hand(&COPY));
    let (first, second) = (game.permanent(&CREATURE_A), game.permanent(&CREATURE_B));
    let life = game.life();
    game.cast(spell);
    for index in [0, 1, 2] {
        game.mode(index);
    }
    game.target(first);
    game.target(first);
    game.cast(copy);
    game.target(spell);
    let question = game.resolve();
    assert_eq!(question.kind, DecisionKind::Target);
    game.target(second);
    game.target(second);
    let decision = game.next();
    assert_eq!(decision.kind, DecisionKind::Priority);
    let copied = game.state.stack().last().unwrap().spell().unwrap().slot;
    assert_ne!(copied, spell);
    assert_eq!(
        game.state.spell_modes(copied),
        game.state.spell_modes(spell)
    );
    game.resolve();
    assert_eq!(game.state.object(first).zone(), Zone::Hand);
    assert_eq!(game.state.object(second).zone(), Zone::Hand);
    assert_eq!(game.life(), life + 4);
}
