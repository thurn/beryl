//! Modal casts and their copies, driven through the engine's decisions.

use vellum_card::effect::build::{land, permanents, yours};
use vellum_card::{
    Ability, Amount, CardDef, Comparison, Condition, Effect, ExtraModes, Face, Filter, ManaCost,
    Modal, Mode, Objects, Players, Purpose, RuleChange, SpecIx, Subtype, SubtypeWords, Subtypes,
    TargetSpec, Types, definition::Shape,
};
use vellum_kernel::format::Format;

use crate::facade::profile::Stops;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Zone, ZoneKey};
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
    Mode::new(&Effect::ReturnToHand(TARGET), CREATURE),
    Mode::new(
        &Effect::PutIntoGraveyard(TARGET),
        &[TargetSpec::permanent(Filter::Any)],
    ),
    Mode::new(
        &Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(2),
        },
        &[],
    ),
];
const REPEATED_MODES: &[Mode] = &[
    MODES[0],
    MODES[1],
    MODES[2],
    Mode::new(
        &Effect::Sequence(&[
            Effect::ReturnToHand(TARGET),
            Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(3),
            },
        ]),
        CREATURE,
    ),
];

const INSTANT: Face = Face {
    types: Types::INSTANT,
    has_mana_cost: true,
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
            tiered: false,
            choose: 1,
            repeat: false,
            modes: MODES,
            extra: None,
            spree: false,
        })],
        ..INSTANT
    }],
);
static THREE: CardDef = instant(
    "Test Three Modes",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 3,
            repeat: true,
            modes: REPEATED_MODES,
            extra: None,
            spree: false,
        })],
        ..INSTANT
    }],
);
const TIERED_MODES: &[Mode] = &[
    MODES[0].costed(ManaCost::NONE, Some("Return")),
    MODES[2].costed(ManaCost::generic(2), Some("Heal")),
    MODES[1].costed(ManaCost::generic(4), Some("Destroy")),
];
const TIERED_MODAL: Modal = Modal::tiered(TIERED_MODES);
static TIERED: CardDef = instant(
    "Test Tiered Instant",
    &[Face {
        cost: vellum_card::mana("{W}"),
        abilities: &[Ability::modal(&TIERED_MODAL)],
        ..INSTANT
    }],
);
const PAIR_MODES: &[Mode] = &[
    MODES[2].costed(ManaCost::generic(1), None),
    MODES[2].costed(ManaCost::generic(3), None),
];
static COSTED_PAIR: CardDef = instant(
    "Test Two Costed Modes",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 2,
            repeat: false,
            modes: PAIR_MODES,
            extra: None,
            spree: false,
        })],
        ..INSTANT
    }],
);
static FREE_CASTS: CardDef = instant(
    "Test Free Casting",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&RuleChange::cast_without_paying(
            Players::You,
            Filter::Any,
            Some(Zone::Hand),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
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
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CREATURE_B: CardDef = CardDef {
    name: "Test Creature B",
    ..CREATURE_A
};
const TWO_MODES: &[Mode] = &[MODES[0], MODES[2]];
const CONTROLS_WIZARD: Condition = Condition::Compare(
    Amount::Count(&permanents(Filter::All(&[
        yours(),
        Filter::Subtype(Subtype::Wizard),
    ]))),
    Comparison::AtLeast,
    Amount::Fixed(1),
);
const CONTROLS_LAND: Condition = Condition::Compare(
    Amount::Count(&permanents(Filter::All(&[yours(), land()]))),
    Comparison::AtLeast,
    Amount::Fixed(1),
);
static OPTIONAL_EXTRA: CardDef = instant(
    "Test Optional Extra Modes",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: MODES,
            extra: Some(&ExtraModes {
                condition: CONTROLS_WIZARD,
                max: 2,
                optional: true,
            }),
            spree: false,
        })],
        ..INSTANT
    }],
);
static MANDATORY_EXTRA: CardDef = instant(
    "Test Mandatory Extra Modes",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: TWO_MODES,
            extra: Some(&ExtraModes {
                condition: CONTROLS_WIZARD,
                max: 2,
                optional: false,
            }),
            spree: false,
        })],
        ..INSTANT
    }],
);
static OPTIONAL_LAND_EXTRA: CardDef = instant(
    "Test Optional Land Extra",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: TWO_MODES,
            extra: Some(&ExtraModes {
                condition: CONTROLS_LAND,
                max: 2,
                optional: true,
            }),
            spree: false,
        })],
        ..INSTANT
    }],
);
static MANDATORY_LAND_EXTRA: CardDef = instant(
    "Test Mandatory Land Extra",
    &[Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: TWO_MODES,
            extra: Some(&ExtraModes {
                condition: CONTROLS_LAND,
                max: 2,
                optional: false,
            }),
            spree: false,
        })],
        ..INSTANT
    }],
);
static WIZARD: CardDef = CardDef {
    name: "Test Wizard",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Wizard])),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CARDS: CardTable = CardTable::new(&[
    &ONE,
    &THREE,
    &TIERED,
    &COSTED_PAIR,
    &FREE_CASTS,
    &OPTIONAL_EXTRA,
    &MANDATORY_EXTRA,
    &OPTIONAL_LAND_EXTRA,
    &MANDATORY_LAND_EXTRA,
    &BOUNCE,
    &COPY,
    &CREATURE_A,
    &CREATURE_B,
    &WIZARD,
    &LAND,
]);
const DECK: &[(u8, &str)] = &[
    (3, ONE.name),
    (3, THREE.name),
    (2, TIERED.name),
    (1, COSTED_PAIR.name),
    (1, FREE_CASTS.name),
    (3, OPTIONAL_EXTRA.name),
    (3, MANDATORY_EXTRA.name),
    (2, OPTIONAL_LAND_EXTRA.name),
    (2, MANDATORY_LAND_EXTRA.name),
    (3, BOUNCE.name),
    (3, COPY.name),
    (3, CREATURE_A.name),
    (3, CREATURE_B.name),
    (3, WIZARD.name),
    (9, LAND.name),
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
        crate::fixture_slots(self.state.zone(ZoneKey::Of(self.seat, Zone::Hand)))
            .find(|&slot| self.state.definition_name(&self.table, slot) == card.name)
            .unwrap_or_else(|| to_hand(&self.table, &mut self.state, self.seat, card.name))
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

#[test]
fn conditional_modal_renders_optional_two_and_mandatory_both() {
    assert_eq!(
        vellum_card::render::render_face(&OPTIONAL_EXTRA, vellum_card::FaceIx::FRONT),
        "Choose one. If you control a Wizard as you cast this spell, you may choose two instead.\n\
         • Return target creature to its owner's hand.\n\
         • Put target permanent into its owner's graveyard.\n\
         • You gain 2 life."
    );
    assert_eq!(
        vellum_card::render::render_face(&MANDATORY_EXTRA, vellum_card::FaceIx::FRONT),
        "Choose one. If you control a Wizard as you cast this spell, choose both instead.\n\
         • Return target creature to its owner's hand.\n\
         • You gain 2 life."
    );
}

#[test]
fn conditional_modal_chooses_one_when_condition_is_false() {
    let mut game = Game::new();
    let spell = game.hand(&OPTIONAL_EXTRA);
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    let d = game.next();
    assert_eq!(d.kind, DecisionKind::Mode);
    assert_eq!(d.prompt.count, 1);
    assert_eq!(d.prompt.most, 1);
    assert_eq!(index_of(&d, Opt::Pass), None);
    game.mode(2);
    // Condition is false, so picking 1 mode commits immediately without asking for a second.
    let next = game.next();
    assert_eq!(next.kind, DecisionKind::Priority);
    game.resolve();
    assert_eq!(game.life(), life + 2);
    assert_eq!(game.state.object(creature).zone(), Zone::Battlefield);
}

#[test]
fn conditional_optional_modal_can_pick_two_or_pass_after_one() {
    // Pick two modes when controlling a Wizard.
    let mut game = Game::new();
    let spell = game.hand(&OPTIONAL_EXTRA);
    let _wizard = game.permanent(&WIZARD);
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    let first = game.next();
    assert_eq!(first.kind, DecisionKind::Mode);
    assert_eq!(first.prompt.count, 2);
    assert_eq!(first.prompt.most, 2);
    assert_eq!(index_of(&first, Opt::Pass), None);
    game.mode(0);
    let second = game.next();
    assert_eq!(second.kind, DecisionKind::Mode);
    assert_eq!(second.prompt.count, 2);
    assert_eq!(second.prompt.most, 1);
    assert!(index_of(&second, Opt::Pass).is_some());
    game.mode(2);
    game.target(creature);
    game.resolve();
    assert_eq!(game.state.object(creature).zone(), Zone::Hand);
    assert_eq!(game.life(), life + 2);

    // Stop at one mode via Opt::Pass even while controlling a Wizard.
    let mut game = Game::new();
    let spell = game.hand(&OPTIONAL_EXTRA);
    let _wizard = game.permanent(&WIZARD);
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    game.mode(2);
    let second = game.next();
    assert_eq!(second.kind, DecisionKind::Mode);
    assert!(index_of(&second, Opt::Pass).is_some());
    game.option(DecisionKind::Mode, Opt::Pass);
    let after = game.next();
    assert_eq!(after.kind, DecisionKind::Priority);
    game.resolve();
    assert_eq!(game.life(), life + 2);
    assert_eq!(game.state.object(creature).zone(), Zone::Battlefield);
}

#[test]
fn conditional_optional_modal_auto_commits_when_only_one_mode_is_legal() {
    let mut game = Game::new();
    let opt_spell = game.hand(&OPTIONAL_LAND_EXTRA);
    let mand_spell = game.hand(&MANDATORY_LAND_EXTRA);
    let _land = game.permanent(&LAND);
    let life = game.life();
    // Condition (controls a land) holds, but no creature is on the battlefield so only
    // mode 1 (gain 2 life) is legal. The mandatory-both spell cannot be cast, while the
    // optional-extra spell can be cast and auto-commits after mode 1 without a Pass prompt.
    let priority = game.next();
    assert_eq!(index_of(&priority, cast(mand_spell)), None);
    assert!(index_of(&priority, cast(opt_spell)).is_some());
    game.cast(opt_spell);
    let first = game.next();
    assert_eq!(first.kind, DecisionKind::Mode);
    assert_eq!(first.len(), 1);
    assert_eq!(first.candidates.option(Choice(0)), Some(Opt::Number(1)));
    game.mode(1);
    // Auto-committed directly to priority without a Pass-only second mode prompt.
    let after = game.next();
    assert_eq!(after.kind, DecisionKind::Priority);
    game.resolve();
    assert_eq!(game.life(), life + 2);
}

#[test]
fn conditional_mandatory_modal_forces_two_modes() {
    let mut game = Game::new();
    let spell = game.hand(&MANDATORY_EXTRA);
    let wizard = game.permanent(&WIZARD);
    let life = game.life();
    game.cast(spell);
    let first = game.next();
    assert_eq!(first.kind, DecisionKind::Mode);
    assert_eq!(first.prompt.count, 2);
    assert_eq!(first.prompt.most, 2);
    assert_eq!(index_of(&first, Opt::Pass), None);
    game.mode(0);
    let second = game.next();
    assert_eq!(second.kind, DecisionKind::Mode);
    assert_eq!(second.prompt.count, 2);
    assert_eq!(second.prompt.most, 1);
    assert_eq!(index_of(&second, Opt::Pass), None);
    game.mode(1);
    game.target(wizard);
    game.resolve();
    assert_eq!(game.state.object(wizard).zone(), Zone::Hand);
    assert_eq!(game.life(), life + 2);
}

#[test]
fn removing_wizard_in_response_does_not_undo_chosen_modes() {
    let mut game = Game::new();
    let (spell, bounce) = (game.hand(&OPTIONAL_EXTRA), game.hand(&BOUNCE));
    let wizard = game.permanent(&WIZARD);
    let creature = game.permanent(&CREATURE_A);
    let life = game.life();
    game.cast(spell);
    game.mode(0);
    game.mode(2);
    game.target(creature);
    // Bounce the Wizard in response before OPTIONAL_EXTRA resolves.
    game.cast(bounce);
    game.target(wizard);
    game.resolve();
    assert_eq!(game.state.object(wizard).zone(), Zone::Hand);
    assert_eq!(game.state.object(creature).zone(), Zone::Hand);
    assert_eq!(game.life(), life + 2);
}

#[test]
fn a_tiered_spell_offers_only_modes_it_can_pay_for_and_target() {
    let mut game = Game::new();
    let spell = game.hand(&TIERED);
    game.permanent(&LAND);
    assert!(index_of(&game.next(), cast(spell)).is_none());

    game.permanent(&LAND);
    game.permanent(&LAND);
    game.cast(spell);
    let modes = game.next();
    assert_eq!(modes.kind, DecisionKind::Mode);
    assert_eq!(modes.len(), 1);
    assert_eq!(modes.candidates.option(Choice(0)), Some(Opt::Number(1)));
}

#[test]
fn a_tiered_spell_cast_without_its_mana_cost_still_pays_for_its_mode() {
    let mut game = Game::new();
    let spell = game.hand(&TIERED);
    game.permanent(&FREE_CASTS);
    let first = game.permanent(&LAND);
    let free = Opt::Cast {
        slot: spell,
        face: vellum_card::FaceIx::FRONT,
        costs: vellum_card::Castings::FREE,
    };
    assert!(index_of(&game.next(), free).is_none());
    let second = game.permanent(&LAND);
    game.option(DecisionKind::Priority, free);
    game.mode(1);
    game.next();
    assert!(game.state.object(first).is_tapped());
    assert!(game.state.object(second).is_tapped());
}

#[test]
fn a_tiered_spell_and_its_copy_keep_the_printed_mana_value_and_chosen_mode() {
    let mut game = Game::new();
    let (spell, copy) = (game.hand(&TIERED), game.hand(&COPY));
    for _ in 0..5 {
        game.permanent(&LAND);
    }
    let (first, second) = (game.permanent(&CREATURE_A), game.permanent(&CREATURE_B));
    game.cast(spell);
    game.mode(2);
    game.target(first);
    game.cast(copy);
    game.target(spell);
    assert_eq!(game.resolve().kind, DecisionKind::Target);
    game.target(second);
    assert_eq!(game.next().kind, DecisionKind::Priority);
    let copied = game.state.stack().last().unwrap().spell().unwrap().slot;
    assert_ne!(copied, spell);
    assert_eq!(
        game.state.spell_modes(copied),
        game.state.spell_modes(spell)
    );
    assert_eq!(game.state.mana_value(&game.table, spell), 1);
    assert_eq!(game.state.mana_value(&game.table, copied), 1);
    game.resolve();
    assert_eq!(game.state.object(first).zone(), Zone::Graveyard);
    assert_eq!(game.state.object(second).zone(), Zone::Graveyard);
}

#[test]
fn costed_mode_offers_require_enough_mana_for_distinct_picks() {
    let mut game = Game::new();
    let spell = game.hand(&COSTED_PAIR);
    game.permanent(&LAND);
    game.permanent(&LAND);
    assert!(index_of(&game.next(), cast(spell)).is_none());

    let third = game.permanent(&LAND);
    let fourth = game.permanent(&LAND);
    game.cast(spell);
    let life = game.life();
    game.mode(0);
    let modes = game.next();
    assert_eq!(modes.len(), 1);
    assert_eq!(modes.candidates.option(Choice(0)), Some(Opt::Number(1)));
    game.mode(1);
    game.resolve();
    assert!(game.state.object(third).is_tapped());
    assert!(game.state.object(fourth).is_tapped());
    assert_eq!(game.life(), life + 4);
}
