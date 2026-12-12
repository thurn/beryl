//! Ward ([`Ability::ward`], CR 702.21): a spell or ability an opponent controls that targets
//! the permanent is countered unless that player pays the ward cost, whatever form the cost
//! takes, wherever the ward came from, and wherever the spell or ability sits on the stack by
//! the time the ward trigger resolves.

use vellum_card::effect::build::{counter, destroy, gain_life, sequence, target};
use vellum_card::{
    Ability, Amount, CardDef, Cost, CostPart, Effect, Face, Filter, Governed, LayerSpec, ManaCost,
    Modification, ObjectAbility, Objects, Part, Players, Purpose, RuleChange, Subtype, Subtypes,
    TargetKind, TargetSpec, Types, When,
};

use super::LAND;
use super::cast::{Game, cast, index_of, object_index};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

/// "Ward {2}"
static WARD_MANA: CardDef = CardDef {
    name: "Test Ward Mana",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::mana(ManaCost::generic(2)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Ward—Pay 3 life."
static WARD_LIFE: CardDef = CardDef {
    name: "Test Ward Life",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::part(&CostPart::Life(3)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Ward—Discard a card."
static WARD_DISCARD: CardDef = CardDef {
    name: "Test Ward Discard",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::part(&CostPart::discard(Filter::Any)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Ward—Sacrifice a permanent."
static WARD_SACRIFICE: CardDef = CardDef {
    name: "Test Ward Sacrifice",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::part(&CostPart::sacrifice(Filter::Any)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Ward—Sacrifice two permanents."
static WARD_SACRIFICE_TWO: CardDef = CardDef {
    name: "Test Ward Sacrifice Two",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::part(&CostPart::sacrifice_n(
            Filter::Any,
            2,
        )))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Ward—{1}, Pay 2 life."
static WARD_MANA_LIFE: CardDef = CardDef {
    name: "Test Ward Mana Life",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::ward(Cost::of(
            ManaCost::generic(1),
            &[CostPart::Life(2)],
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature with no abilities.
static PLAIN: CardDef = CardDef {
    name: "Test Ward Plain",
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

const ANY_CREATURE: TargetSpec =
    TargetSpec::one(TargetKind::Permanent, Filter::Types(Types::CREATURE));

/// A free instant: "Destroy target creature."
static KILL: CardDef = CardDef {
    name: "Test Ward Kill",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[ANY_CREATURE])
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "This spell can't be countered. Destroy target creature."
static UNCOUNTERABLE_KILL: CardDef = CardDef {
    name: "Test Ward Sure Kill",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[
            Ability::rule_change(&RuleChange {
                players: Players::EachPlayer,
                what: Governed::Counter(Objects::This),
                when: When::Never,
            }),
            Ability::spell()
                .targeting(&[ANY_CREATURE])
                .effect(&destroy(target())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free sorcery: "Destroy two target creatures."
static DOUBLE_KILL: CardDef = CardDef {
    name: "Test Ward Double Kill",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec {
                count: 2,
                ..ANY_CREATURE
            }])
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free sorcery with two separate targets that may be the same creature: "Tap target
/// creature. Untap target creature."
static TAP_UNTAP: CardDef = CardDef {
    name: "Test Ward Tap Untap",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[ANY_CREATURE, ANY_CREATURE])
            .effect(&sequence(&[
                Effect::Tap(Objects::Target(vellum_card::SpecIx::new(0))),
                Effect::Untap(Objects::Target(vellum_card::SpecIx::new(1))),
            ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "You gain 1 life."
static FILLER: CardDef = CardDef {
    name: "Test Ward Filler",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&gain_life(Players::You, 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Counter target spell."
static NEGATE: CardDef = CardDef {
    name: "Test Ward Negate",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(TargetKind::Spell, Filter::Any)])
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Counter target activated ability."
static STIFLE: CardDef = CardDef {
    name: "Test Ward Stifle",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(TargetKind::ActivatedAbility, Filter::Any)])
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An artifact: "{0}: Tap target creature."
static TAPPER: CardDef = CardDef {
    name: "Test Ward Tapper",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::NONE)
            .targeting(&[ANY_CREATURE])
            .effect(&Effect::Tap(Objects::Target(vellum_card::SpecIx::new(0))))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An enchantment: "Other creatures you control have "Ward—Pay 2 life.""
static WARD_ANTHEM: CardDef = CardDef {
    name: "Test Ward Anthem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: vellum_card::effect::build::permanents(Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::You),
            ])),
            condition: None,
            modifications: &[Modification::grant(0)],
        })],
        grants: &[Ability::ward(Cost::part(&CostPart::Life(2)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An Equipment: "Equipped creature has ward {1}. Equip {0}"
static WARD_BOOTS: CardDef = CardDef {
    name: "Test Ward Boots",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Equipment])),
        abilities: &[
            Ability::static_ability(&LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications: &[Modification::grant(0)],
            }),
            Ability::equip(ManaCost::NONE),
        ],
        grants: &[Ability::ward(Cost::mana(ManaCost::generic(1)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free sorcery: "Copy target instant or sorcery spell. You may choose new targets for the
/// copy."
static TWINCAST: CardDef = CardDef {
    name: "Test Ward Twincast",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(
                TargetKind::Spell,
                Filter::Types(Types::INSTANT.union(Types::SORCERY)),
            )])
            .effect(&Effect::CopySpell {
                spells: Objects::Target(vellum_card::SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: true,
            })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &WARD_MANA,
    &WARD_LIFE,
    &WARD_DISCARD,
    &WARD_SACRIFICE,
    &WARD_SACRIFICE_TWO,
    &WARD_MANA_LIFE,
    &PLAIN,
    &KILL,
    &UNCOUNTERABLE_KILL,
    &DOUBLE_KILL,
    &TAP_UNTAP,
    &FILLER,
    &NEGATE,
    &STIFLE,
    &TAPPER,
    &WARD_ANTHEM,
    &WARD_BOOTS,
    &TWINCAST,
]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (10, LAND.name),
            (2, WARD_MANA.name),
            (1, WARD_LIFE.name),
            (1, WARD_DISCARD.name),
            (1, WARD_SACRIFICE.name),
            (1, WARD_SACRIFICE_TWO.name),
            (1, WARD_MANA_LIFE.name),
            (3, PLAIN.name),
            (2, KILL.name),
            (1, UNCOUNTERABLE_KILL.name),
            (1, DOUBLE_KILL.name),
            (1, TAP_UNTAP.name),
            (1, FILLER.name),
            (1, NEGATE.name),
            (1, STIFLE.name),
            (1, TAPPER.name),
            (1, WARD_ANTHEM.name),
            (1, WARD_BOOTS.name),
            (1, TWINCAST.name),
        ],
        Profile::EXACT,
    )
}

/// Answers the open decision with the option that names `at`, or with its first option, until
/// a player has priority.
fn aim(g: &mut Game, at: &[Slot]) {
    let mut left = at.to_vec();
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        let offered = |slot| object_index(&d, slot).or_else(|| index_of(&d, Opt::Object(slot)));
        let pick = left.iter().position(|&slot| offered(slot).is_some());
        let choice = pick.map_or(Choice(0), |i| offered(left.remove(i)).unwrap());
        g.choose(choice);
    }
}

/// Casts `spell` at the objects `at`, in order, and stops once its caster has priority.
fn cast_at(g: &mut Game, spell: Slot, at: &[Slot]) {
    g.pick(cast(spell));
    aim(g, at);
}

/// Activates the first ability of `source` at `at`, and stops once its controller has
/// priority.
fn activate_at(g: &mut Game, source: Slot, at: Slot) {
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::own(0),
    });
    aim(g, &[at]);
}

/// Both players pass, and the top of the stack resolves, up to the next decision that is not
/// a pass.
fn resolve_top(g: &mut Game) {
    g.pass_both();
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

fn lands(g: &mut Game, player: crate::facade::ids::Seat, n: usize) -> Vec<Slot> {
    (0..n)
        .map(|_| g.give(player, LAND.name, Zone::Battlefield))
        .collect()
}

/// The ward question the open decision asks, if it is one.
fn ward_question(g: &mut Game) -> Option<Purpose> {
    let d = g.current();
    (d.kind == DecisionKind::YesNo).then_some(d.prompt.purpose)
}

#[test]
fn ward_of_mana_paid_lets_the_spell_resolve() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let paid = lands(&mut g, me, 2);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    assert_eq!(g.s.stack().len(), 2, "the ward trigger is on the stack");
    resolve_top(&mut g);
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::YesNo, "{d:?}");
    assert_eq!(d.prompt.purpose, Purpose::UnlessPays);
    assert_eq!(d.prompt.cost, ManaCost::generic(2));
    assert_eq!(d.about, crate::facade::bitboard::Bitboard::single(kill));
    g.pick(Opt::Yes);
    assert!(paid.iter().all(|&land| g.s.object(land).is_tapped()));
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);
}

#[test]
fn ward_of_mana_declined_or_unpayable_counters_the_spell() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    lands(&mut g, me, 2);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    g.pick(Opt::No);
    assert_eq!(zone(&g, kill), Zone::Graveyard, "countered");
    assert!(g.s.stack().is_empty());
    assert_eq!(zone(&g, warded), Zone::Battlefield);

    // With one land, {2} cannot be paid: nothing is asked and the spell is countered.
    let mut g = game();
    lands(&mut g, me, 1);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), None);
    assert_eq!(zone(&g, kill), Zone::Graveyard);
    assert_eq!(zone(&g, warded), Zone::Battlefield);
}

#[test]
fn ward_of_life_is_asked_at_exactly_that_life_and_not_below() {
    for (life, asked) in [(3, true), (2, false)] {
        let mut g = game();
        let (me, them) = (g.me, g.them);
        g.s.board().set_life(me, life);
        let warded = g.give(them, WARD_LIFE.name, Zone::Battlefield);
        let kill = g.give(me, KILL.name, Zone::Hand);
        cast_at(&mut g, kill, &[warded]);
        resolve_top(&mut g);
        assert_eq!(
            ward_question(&mut g),
            asked.then_some(Purpose::UnlessPaysLife),
            "at {life} life"
        );
        if asked {
            g.pick(Opt::Yes);
            assert_eq!(g.s.player(me).life(), 0);
        } else {
            assert_eq!(zone(&g, kill), Zone::Graveyard);
            assert_eq!(zone(&g, warded), Zone::Battlefield);
        }
    }
}

#[test]
fn ward_of_a_discard_takes_a_card_from_the_hand() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_DISCARD.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let spare = g.give(me, PLAIN.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    g.pick(Opt::Yes);
    assert_eq!(zone(&g, spare), Zone::Graveyard);
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);
}

#[test]
fn ward_of_a_sacrifice_takes_one_or_two_permanents() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_SACRIFICE.name, Zone::Battlefield);
    let mine = g.give(me, PLAIN.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    let d = g.current();
    assert_eq!(
        (d.prompt.purpose, d.prompt.part),
        (Purpose::Sacrifice, Part::Whether)
    );
    g.pick(Opt::Yes);
    aim(&mut g, &[mine]);
    assert_eq!(zone(&g, mine), Zone::Graveyard);
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);

    // Two permanents: with one, nothing is asked; with two, both go.
    let mut g = game();
    let warded = g.give(them, WARD_SACRIFICE_TWO.name, Zone::Battlefield);
    let first = g.give(me, PLAIN.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), None);
    assert_eq!(zone(&g, kill), Zone::Graveyard);
    assert_eq!(zone(&g, first), Zone::Battlefield);

    let mut g = game();
    let warded = g.give(them, WARD_SACRIFICE_TWO.name, Zone::Battlefield);
    let first = g.give(me, PLAIN.name, Zone::Battlefield);
    let second = g.give(me, PLAIN.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    let d = g.current();
    assert_eq!(
        (d.prompt.purpose, d.prompt.part),
        (Purpose::Sacrifice, Part::Whether)
    );
    assert_eq!(d.prompt.most, 2);
    g.pick(Opt::Yes);
    aim(&mut g, &[first, second]);
    assert_eq!(zone(&g, first), Zone::Graveyard);
    assert_eq!(zone(&g, second), Zone::Graveyard);
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);
}

#[test]
fn ward_of_mana_and_life_asks_once_for_both() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let land = lands(&mut g, me, 1)[0];
    let warded = g.give(them, WARD_MANA_LIFE.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::UnlessPays);
    assert_eq!(d.prompt.cost, ManaCost::generic(1));
    assert_eq!(d.prompt.count, 2);
    let before = g.s.player(me).life();
    g.pick(Opt::Yes);
    assert!(g.s.object(land).is_tapped());
    assert_eq!(g.s.player(me).life(), before - 2);

    // Without the mana, the life alone is not enough to be asked.
    let mut g = game();
    let warded = g.give(them, WARD_MANA_LIFE.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), None);
    assert_eq!(zone(&g, kill), Zone::Graveyard);
    assert_eq!(g.s.player(me).life(), 20);
}

#[test]
fn ward_counters_an_activated_ability_and_leaves_its_source() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let tapper = g.give(me, TAPPER.name, Zone::Battlefield);
    activate_at(&mut g, tapper, warded);
    assert_eq!(g.s.stack().len(), 2, "the ward trigger is on the stack");
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), None, "no mana to pay");
    assert!(g.s.stack().is_empty(), "the ability was countered");
    assert!(!g.s.object(warded).is_tapped());
    assert_eq!(zone(&g, tapper), Zone::Battlefield);
}

#[test]
fn ward_counters_the_right_ability_after_its_place_on_the_stack_changes() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let tapper = g.give(me, TAPPER.name, Zone::Battlefield);
    let filler = g.give(me, FILLER.name, Zone::Hand);
    let negate = g.give(them, NEGATE.name, Zone::Hand);
    g.pick(cast(filler));
    activate_at(&mut g, tapper, warded);
    // The filler at the bottom, the tapper's ability above it, the ward trigger on top.
    assert_eq!(g.s.stack().len(), 3);
    g.pick(Opt::Pass);
    cast_at(&mut g, negate, &[filler]);
    resolve_top(&mut g);
    assert_eq!(zone(&g, filler), Zone::Graveyard, "countered from beneath");
    assert_eq!(g.s.stack().len(), 2);
    resolve_top(&mut g);
    assert!(
        g.s.stack().is_empty(),
        "ward countered the ability in its new place"
    );
    assert!(!g.s.object(warded).is_tapped());
}

#[test]
fn ward_does_nothing_once_the_ability_has_left_the_stack() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let tapper = g.give(me, TAPPER.name, Zone::Battlefield);
    let filler = g.give(me, FILLER.name, Zone::Hand);
    let stifle = g.give(them, STIFLE.name, Zone::Hand);
    g.pick(cast(filler));
    activate_at(&mut g, tapper, warded);
    g.pick(Opt::Pass);
    g.pick(cast(stifle));
    // Its only target, the tapper's ability, is chosen without a question.
    assert_eq!(g.s.stack().len(), 4);
    resolve_top(&mut g);
    // The stifle countered the ability: the ward trigger finds nothing and the filler is
    // still there beneath it.
    assert_eq!(g.s.stack().len(), 2);
    resolve_top(&mut g);
    assert_eq!(g.s.stack().len(), 1);
    assert_eq!(zone(&g, filler), Zone::Stack);
}

#[test]
fn one_spell_at_two_ward_permanents_is_countered_unless_both_are_paid() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    lands(&mut g, me, 2);
    let first = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let second = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, DOUBLE_KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[first, second]);
    assert_eq!(g.s.stack().len(), 3, "two ward triggers");
    resolve_top(&mut g);
    g.pick(Opt::Yes);
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), None, "the lands are tapped");
    assert_eq!(zone(&g, kill), Zone::Graveyard);
    assert_eq!(zone(&g, first), Zone::Battlefield);
    assert_eq!(zone(&g, second), Zone::Battlefield);
}

#[test]
fn one_permanent_chosen_for_two_targets_triggers_ward_once() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let spell = g.give(me, TAP_UNTAP.name, Zone::Hand);
    cast_at(&mut g, spell, &[warded, warded]);
    assert_eq!(g.s.stack().len(), 2, "one ward trigger");
}

#[test]
fn its_controllers_own_spell_does_not_trigger_ward() {
    let mut g = game();
    let me = g.me;
    let warded = g.give(me, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    assert_eq!(g.s.stack().len(), 1);
}

#[test]
fn a_spell_that_cannot_be_countered_resolves_when_ward_is_declined() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    lands(&mut g, me, 2);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let kill = g.give(me, UNCOUNTERABLE_KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    g.pick(Opt::No);
    assert_eq!(g.s.stack().len(), 1, "the spell stays");
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);
}

#[test]
fn ward_granted_by_a_static_ability_triggers() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(them, WARD_ANTHEM.name, Zone::Battlefield);
    let warded = g.give(them, PLAIN.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[warded]);
    assert_eq!(g.s.stack().len(), 2, "the granted ward triggers");
    resolve_top(&mut g);
    assert_eq!(ward_question(&mut g), Some(Purpose::UnlessPaysLife));
    g.pick(Opt::No);
    assert_eq!(zone(&g, kill), Zone::Graveyard);
    assert_eq!(zone(&g, warded), Zone::Battlefield);
}

#[test]
fn ward_from_an_equipment_moved_away_before_targeting_does_not_trigger() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let boots = g.give(them, WARD_BOOTS.name, Zone::Battlefield);
    let first = g.give(them, PLAIN.name, Zone::Battlefield);
    let second = g.give(them, PLAIN.name, Zone::Battlefield);
    g.main(them);
    for at in [first, second] {
        g.pick(Opt::Activate {
            slot: boots,
            ability: ObjectAbility::own(1),
        });
        aim(&mut g, &[at]);
        resolve_top(&mut g);
    }
    g.main(me);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[first]);
    assert_eq!(g.s.stack().len(), 1, "the boots left the first creature");
    resolve_top(&mut g);
    assert_eq!(zone(&g, first), Zone::Graveyard);

    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[second]);
    assert_eq!(g.s.stack().len(), 2, "the boots' ward triggers");
}

#[test]
fn ward_resolves_after_its_permanent_leaves_the_battlefield() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let tapper = g.give(me, TAPPER.name, Zone::Battlefield);
    let kill = g.give(them, KILL.name, Zone::Hand);
    activate_at(&mut g, tapper, warded);
    g.pick(Opt::Pass);
    // Its controller destroys the warded creature in response.
    cast_at(&mut g, kill, &[warded]);
    resolve_top(&mut g);
    assert_eq!(zone(&g, warded), Zone::Graveyard);
    resolve_top(&mut g);
    assert!(g.s.stack().is_empty(), "ward still countered the ability");
}

#[test]
fn a_copy_put_on_the_stack_targeting_a_ward_permanent_triggers_ward() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let warded = g.give(them, WARD_MANA.name, Zone::Battlefield);
    let plain = g.give(them, PLAIN.name, Zone::Battlefield);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let twincast = g.give(me, TWINCAST.name, Zone::Hand);
    cast_at(&mut g, kill, &[plain]);
    cast_at(&mut g, twincast, &[kill]);
    resolve_top(&mut g);
    // The copy's new target is the warded creature.
    aim(&mut g, &[warded]);
    assert_eq!(
        g.s.stack().len(),
        3,
        "the copy and the ward trigger above the original"
    );
}
