//! Per-turn casting limits, increasing costs, and tap-for-mana replacement.

use vellum_card::prelude::{
    Ability, Amount, CardDef, Cost, Face, Filter, Governed, ManaChange, ManaColor, ManaSet,
    Players, Purpose, RuleChange, SpellCost, Types, When, card, mana,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::state::{CastStep, ManaPool, Pending, Zone};
use crate::facade::{CardTable, Decklist, Opt, Profile};
use vellum_card::prelude::{permanents, yours};

static SILENCE: CardDef = card(
    "Test Silence",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::SpellCap {
                spells: Filter::Not(&Filter::Types(Types::CREATURE)),
                limit: 1,
            },
            when: When::Never,
        })])],
);

static SPHERE: CardDef = card(
    "Test Sphere",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::mana_change(&ManaChange::ReplaceIfAtLeast {
                tapped: Filter::Types(Types::LAND),
                min_amount: 2,
                replacement: ManaSet::one(ManaColor::Colorless),
            }),
            Ability::rule_change(&RuleChange::spell_costs(
                Players::EachPlayer,
                Filter::Any,
                SpellCost::MoreBy(&Amount::SpellsCast(Players::You)),
            )),
        ])],
);

static DOUBLER: CardDef = card(
    "Test Mana Doubler",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::mana_change(&ManaChange::Multiplies {
            tapped: Filter::Any,
            by: 2,
        })])],
);

static UNTAPPED_COST: CardDef = card(
    "Test Sacrificed Land",
    &[Face::EMPTY.types(Types::LAND).abilities(&[Ability::mana(
        Cost::part(&vellum_card::CostPart::SACRIFICE),
        ManaSet::of(ManaColor::Green, 2),
    )])],
);

static LAND_MANA: CardDef = card(
    "Test Two Green Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::mana(Cost::TAP, ManaSet::of(ManaColor::Green, 2))])],
);

static COUNTED_LAND: CardDef = card(
    "Test Counted Green Land",
    &[Face::EMPTY.types(Types::LAND).abilities(&[Ability::mana_of(
        Cost::TAP,
        &[vellum_card::Term::counted(
            ManaColor::Green,
            Amount::Count(&permanents(Filter::All(&[
                Filter::Types(Types::CREATURE),
                yours(),
            ]))),
        )],
    )])],
);

static EXTRA_MANA: CardDef = card(
    "Test Extra Mana",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::mana_change(&ManaChange::Adds {
            tapped: vellum_card::Tapped::AttachedTo,
            added: vellum_card::Added::Of(ManaSet::one(ManaColor::Green)),
        })])],
);

static ARTIFACT_MANA: CardDef = card(
    "Test Two Green Artifact",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::mana(Cost::TAP, ManaSet::of(ManaColor::Green, 2))])],
);

static SPELL: CardDef = card(
    "Test Permanent Spell",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)],
);
static CREATURE: CardDef = card(
    "Test Creature Spell",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)],
);
static COLORLESS: CardDef = card(
    "Test Colorless Spell",
    &[Face::EMPTY.types(Types::ARTIFACT).cost(mana("{C}"))],
);
static TWO_COLORLESS: CardDef = card(
    "Test Two Colorless Spell",
    &[Face::EMPTY.types(Types::ARTIFACT).cost(mana("{C}{C}"))],
);
static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SILENCE,
    &SPHERE,
    &DOUBLER,
    &UNTAPPED_COST,
    &LAND_MANA,
    &ARTIFACT_MANA,
    &COUNTED_LAND,
    &EXTRA_MANA,
    &SPELL,
    &CREATURE,
    &COLORLESS,
    &TWO_COLORLESS,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Silence"),
    (2, "Test Sphere"),
    (2, "Test Mana Doubler"),
    (1, "Test Sacrificed Land"),
    (2, "Test Two Green Land"),
    (1, "Test Two Green Artifact"),
    (2, "Test Counted Green Land"),
    (1, "Test Extra Mana"),
    (4, "Test Permanent Spell"),
    (2, "Test Creature Spell"),
    (1, "Test Colorless Spell"),
    (1, "Test Two Colorless Spell"),
];

#[test]
fn spell_cap_counts_only_noncreature_spells() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, SILENCE.name, Zone::Battlefield);
    for name in [CREATURE.name, SPELL.name, CREATURE.name] {
        let spell = g.give(g.me, name, Zone::Hand);
        g.pick(cast(spell));
        g.pass_both();
    }
    let refused = g.give(g.me, SPELL.name, Zone::Hand);
    assert!(!g.offers_cast(refused));
}

#[test]
fn spell_tax_counts_prior_spells_and_stacks() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, SPHERE.name, Zone::Battlefield);
    let mut pool = ManaPool::default();
    pool[ManaColor::Colorless] = 7;
    g.s.board().set_mana(g.me, pool);
    for left in [7, 6, 2] {
        let spell = g.give(g.me, SPELL.name, Zone::Hand);
        g.pick(cast(spell));
        g.pass_both();
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], left);
        if left == 6 {
            g.give(g.me, SPHERE.name, Zone::Battlefield);
        }
    }
}

#[test]
fn solver_and_manual_mana_apply_the_same_replacement() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, SPHERE.name, Zone::Battlefield);
    let land = g.give(g.me, LAND_MANA.name, Zone::Battlefield);
    let spell = g.give(g.me, COLORLESS.name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert!(g.s.object(land).is_tapped());
    assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);

    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.s.set_profile(Profile {
        taps_mana: Some(me),
        ..Profile::EXACT
    });
    g.give(g.them, SPHERE.name, Zone::Battlefield);
    g.give(me, CREATURE.name, Zone::Hand);
    let land = g.give(me, LAND_MANA.name, Zone::Battlefield);
    let artifact = g.give(me, ARTIFACT_MANA.name, Zone::Battlefield);
    for slot in [land, artifact] {
        g.pick(Opt::Mana {
            slot,
            color: ManaColor::Green,
        });
    }
    assert_eq!(g.s.player(me).mana()[ManaColor::Colorless], 1);
    assert_eq!(g.s.player(me).mana()[ManaColor::Green], 2);
}

#[test]
fn counted_mana_is_replaced_before_the_attached_mana_trigger() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.s.set_profile(Profile {
        taps_mana: Some(me),
        full_control: Some(me),
        ..Profile::EXACT
    });
    g.give(g.them, SPHERE.name, Zone::Battlefield);
    let first = g.give(me, COUNTED_LAND.name, Zone::Battlefield);
    g.give(me, CREATURE.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: first,
        ability: vellum_card::ObjectAbility::own(0),
    });
    assert_eq!(g.s.player(me).mana()[ManaColor::Green], 1);
    assert_eq!(g.s.player(me).mana()[ManaColor::Colorless], 0);

    let second = g.give(me, COUNTED_LAND.name, Zone::Battlefield);
    g.give(me, CREATURE.name, Zone::Battlefield);
    let aura = g.give(me, EXTRA_MANA.name, Zone::Battlefield);
    g.s.attach(
        g.s.permanent_at(aura).unwrap(),
        g.s.permanent_at(second).unwrap(),
    );
    g.pick(Opt::Activate {
        slot: second,
        ability: vellum_card::ObjectAbility::own(0),
    });
    assert_eq!(g.s.player(me).mana()[ManaColor::Green], 2);
    assert_eq!(g.s.player(me).mana()[ManaColor::Colorless], 1);
}

#[test]
fn mana_replacements_are_rechecked_after_doubling_one() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.s.set_profile(Profile {
        taps_mana: Some(me),
        ..Profile::EXACT
    });
    g.give(g.them, SPHERE.name, Zone::Battlefield);
    g.give(me, DOUBLER.name, Zone::Battlefield);
    g.give(me, CREATURE.name, Zone::Hand);
    let basic = g.give(me, LAND.name, Zone::Battlefield);
    let counted = g.give(me, COUNTED_LAND.name, Zone::Battlefield);
    g.give(me, CREATURE.name, Zone::Battlefield);
    g.pick(Opt::Mana {
        slot: basic,
        color: ManaColor::White,
    });
    g.pick(Opt::Activate {
        slot: counted,
        ability: vellum_card::ObjectAbility::own(0),
    });
    assert_eq!(g.s.player(me).mana().amounts(), [0, 0, 0, 0, 0, 2]);

    let sacrifice = g.give(me, UNTAPPED_COST.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: sacrifice,
        ability: vellum_card::ObjectAbility::own(0),
    });
    assert_eq!(g.s.player(me).mana()[ManaColor::Green], 2);
    assert_eq!(g.s.player(me).mana()[ManaColor::Colorless], 2);
}

#[test]
fn affected_player_chooses_mana_replacement_order() {
    for (sphere_first, expected) in [(false, 1), (true, 2)] {
        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        let me = g.me;
        g.s.set_profile(Profile {
            taps_mana: Some(me),
            ..Profile::EXACT
        });
        let sphere = g.give(g.them, SPHERE.name, Zone::Battlefield);
        let doubler = g.give(me, DOUBLER.name, Zone::Battlefield);
        let land = g.give(me, LAND_MANA.name, Zone::Battlefield);
        let aura = g.give(me, EXTRA_MANA.name, Zone::Battlefield);
        g.s.attach(
            g.s.permanent_at(aura).unwrap(),
            g.s.permanent_at(land).unwrap(),
        );
        g.give(me, CREATURE.name, Zone::Hand);
        g.pick(Opt::Mana {
            slot: land,
            color: ManaColor::Green,
        });
        let d = g.decide();
        assert_eq!(d.player, me);
        assert_eq!(d.prompt.purpose, Purpose::Replace);
        assert_eq!(d.len(), 2);
        g.pick(Opt::Object(if sphere_first { sphere } else { doubler }));
        assert_eq!(g.s.player(me).mana()[ManaColor::Colorless], expected);
        assert_eq!(g.s.player(me).mana()[ManaColor::Green], 1);
    }
}

#[test]
fn payment_can_use_the_larger_replacement_outcome() {
    for (land, spell) in [
        (LAND.name, COLORLESS.name),
        (LAND_MANA.name, TWO_COLORLESS.name),
    ] {
        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        g.give(g.them, SPHERE.name, Zone::Battlefield);
        g.give(g.me, DOUBLER.name, Zone::Battlefield);
        let source = g.give(g.me, land, Zone::Battlefield);
        let spell = g.give(g.me, spell, Zone::Hand);
        assert!(g.offers_cast(spell));
        let reference = crate::facade::reference::reference_sequences;
        assert_eq!(
            reference(&g.s, &g.t, g.me, mana("{C}{C}")),
            Some(land == LAND_MANA.name)
        );
        assert_eq!(reference(&g.s, &g.t, g.me, mana("{G}")), Some(false));
        g.pick(cast(spell));
        g.pass_both();
        assert!(g.s.object(source).is_tapped());
        assert_eq!(g.s.object(spell).zone(), Zone::Battlefield);
        assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);
    }
}

#[test]
fn manual_payment_can_choose_replacement_order() {
    for sphere_first in [false, true] {
        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        let me = g.me;
        g.s.set_profile(Profile {
            payment: crate::facade::profile::Payment::Manual,
            taps_mana: Some(me),
            ..Profile::EXACT
        });
        let sphere = g.give(g.them, SPHERE.name, Zone::Battlefield);
        let doubler = g.give(me, DOUBLER.name, Zone::Battlefield);
        let land = g.give(me, LAND_MANA.name, Zone::Battlefield);
        let spell = g.give(me, COLORLESS.name, Zone::Hand);
        g.pick(cast(spell));
        if let Pending::Casting(casting) = g.s.pending() {
            assert!(matches!(casting.step, CastStep::Manual { .. }));
            g.pick(Opt::Activate {
                slot: land,
                ability: vellum_card::ObjectAbility::own(0),
            });
        }
        assert_eq!(g.decide().prompt.purpose, Purpose::Replace);
        g.pick(Opt::Object(if sphere_first { sphere } else { doubler }));
        g.pass_both();
        assert_eq!(g.s.object(spell).zone(), Zone::Battlefield);
        assert_eq!(
            g.s.player(me).mana()[ManaColor::Colorless],
            u8::from(sphere_first)
        );
    }
}
