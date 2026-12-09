//! The static abilities of emblems: continuous effects on the permanents of the emblem's
//! holder, and rule changes for players, read from the command zone.

use vellum_card::effect::build::{gain_life, get_emblem, you};
use vellum_card::{
    Amount, Governed, PlayerRules, Replacement, RuleChange, SubtypeWord, SubtypeWords, When,
};
use vellum_kernel::static_ability::Unapplied;
use vellum_kernel::table::TableError;

use super::events::{find, put, resolve_all, with_game};
use super::{LAND, begin};
use crate::facade::actions::destroy::destroy;
use crate::facade::card::{
    Ability, CardDef, Face, LayerSpec, Modification, Objects, Players, Subtype, Subtypes, Trigger,
    Types,
};
use crate::facade::continuous::{layers, rule_change};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// "Ninjas you control".
static NINJAS_YOU_CONTROL: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[
        Filter::SubtypeWord(SubtypeWord::new(Subtype::Ninja)),
        Filter::Whose(&Players::You),
    ]),
};

/// An emblem with "Ninjas you control get +1/+1."
static NINJA_EMBLEM: CardDef = CardDef {
    name: "Test Ninja Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: NINJAS_YOU_CONTROL,
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An emblem with "You have no maximum hand size."
static HAND_EMBLEM: CardDef = CardDef {
    name: "Test Hand Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Player(PlayerRules::NO_MAXIMUM_HAND_SIZE),
            when: When::AsUsual,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An emblem with "This gets +1/+1.", which names the emblem as an object.
static THIS_EMBLEM: CardDef = CardDef {
    name: "Test This Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An emblem with "Ninjas you control have base power and toughness 1/1.", which sets a
/// value.
static SET_EMBLEM: CardDef = CardDef {
    name: "Test Set Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: NINJAS_YOU_CONTROL,
            condition: None,
            modifications: &[Modification::SetBasePt(
                &Amount::Fixed(1),
                &Amount::Fixed(1),
            )],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An emblem with "Creatures you control can't attack.", which is a non-player rule change.
static RULE_EMBLEM: CardDef = CardDef {
    name: "Test Rule Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Attack {
                attackers: Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::Types(Types::CREATURE),
                },
                unless_defender_controls: None,
            },
            when: When::Never,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A land with "When this land enters, you get" the emblem `NINJA_EMBLEM`.
static NINJA_LAND: CardDef = CardDef {
    name: "Test Ninja Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &NINJA_EMBLEM))],
        ..Face::EMPTY
    }],
    tokens: &[&NINJA_EMBLEM],
};

/// A land with "When this land enters, you get" the emblem `HAND_EMBLEM`.
static HAND_LAND: CardDef = CardDef {
    name: "Test Hand Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &HAND_EMBLEM))],
        ..Face::EMPTY
    }],
    tokens: &[&HAND_EMBLEM],
};

/// A land with "When this land enters, you get" the emblem `THIS_EMBLEM`.
static THIS_LAND: CardDef = CardDef {
    name: "Test This Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &THIS_EMBLEM))],
        ..Face::EMPTY
    }],
    tokens: &[&THIS_EMBLEM],
};

/// A land with "When this land enters, you get" the emblem `SET_EMBLEM`.
static SET_LAND: CardDef = CardDef {
    name: "Test Set Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &SET_EMBLEM))],
        ..Face::EMPTY
    }],
    tokens: &[&SET_EMBLEM],
};

/// An emblem with "If an opponent would draw a card, you gain 1 life instead.", a
/// replacement effect, which nothing reads from the command zone.
static REPLACING_EMBLEM: CardDef = CardDef {
    name: "Test Replacing Emblem",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[
            Ability::replacing(&Replacement::draws(Players::EachOpponent))
                .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A land with "When this land enters, you get" the emblem `REPLACING_EMBLEM`.
static REPLACING_LAND: CardDef = CardDef {
    name: "Test Replacing Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[
            Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &REPLACING_EMBLEM))
        ],
        ..Face::EMPTY
    }],
    tokens: &[&REPLACING_EMBLEM],
};

/// A land with "When this land enters, you get" the emblem `RULE_EMBLEM`.
static RULE_LAND: CardDef = CardDef {
    name: "Test Rule Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&get_emblem(you(), &RULE_EMBLEM))],
        ..Face::EMPTY
    }],
    tokens: &[&RULE_EMBLEM],
};

/// A 1/1 Ninja creature.
static NINJA: CardDef = CardDef {
    name: "Test Ninja",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Ninja])),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &NINJA_LAND,
    &HAND_LAND,
    &THIS_LAND,
    &SET_LAND,
    &RULE_LAND,
    &REPLACING_LAND,
    &NINJA,
]);

const DECK: &Decklist = &[
    (2, "Test Ninja Land"),
    (1, "Test Hand Land"),
    (2, "Test Ninja"),
    (15, "Test Land"),
];

/// A game in the starting player's first main phase, with that player. Each player gets a
/// basic land in hand, so that every main phase of theirs is a decision.
fn game() -> (GameTable, State, Seat) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    for player in Seat::BOTH {
        let land = crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Library)))
            .find(|&slot| s.definition_name(&t, slot) == "Test Land")
            .unwrap();
        s.move_object(&mut Sink::off(), land, Zone::Hand, Place::Top)
            .unwrap();
    }
    let p = s.turn().starting_player();
    (t, s, p)
}

/// Puts `name` onto the battlefield under `player`'s control and resolves what it triggers.
fn arrives(t: &GameTable, s: &mut State, x: &mut Scratch, player: Seat, name: &str) -> Slot {
    let slot = put(t, s, x, player, name);
    resolve_all(t, s, x);
    layers::refresh(s, t, &mut Sink::off()).unwrap();
    slot
}

/// The power and toughness of the permanent in `slot`.
fn pt(s: &State, slot: Slot) -> (i64, i64) {
    let d = s.derived(slot);
    (i64::from(d.power), i64::from(d.toughness))
}

/// An emblem's static ability raises the Ninjas its holder controls, one that arrives
/// after the emblem as well (see CR 114.4: "Abilities of emblems function in the command
/// zone."), and none of the opponent's.
#[test]
fn an_emblem_raises_the_creatures_of_its_holder_that_arrive_later() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    assert!(t.can(Capability::EmblemStatics));
    arrives(&t, &mut s, &mut x, p, "Test Ninja Land");
    assert_eq!(s.player(p).emblems().len(), 1);
    let mine = arrives(&t, &mut s, &mut x, p, "Test Ninja");
    let theirs = arrives(&t, &mut s, &mut x, p.opponent(), "Test Ninja");
    assert_eq!(pt(&s, mine), (2, 2));
    assert_eq!(pt(&s, theirs), (1, 1));
}

/// Two emblems of one player both apply.
#[test]
fn two_emblems_of_one_player_both_apply() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    arrives(&t, &mut s, &mut x, p, "Test Ninja Land");
    let ninja = arrives(&t, &mut s, &mut x, p, "Test Ninja");
    assert_eq!(pt(&s, ninja), (2, 2));
    arrives(&t, &mut s, &mut x, p, "Test Ninja Land");
    assert_eq!(s.player(p).emblems().len(), 2);
    assert_eq!(pt(&s, ninja), (3, 3));
}

/// The emblem stays and keeps working when the permanent that made it leaves.
#[test]
fn an_emblem_outlives_the_permanent_that_made_it() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    let land = arrives(&t, &mut s, &mut x, p, "Test Ninja Land");
    let ninja = arrives(&t, &mut s, &mut x, p, "Test Ninja");
    with_game(&t, &mut s, &mut x, land, |game, resolution| {
        destroy(
            game,
            game.state()
                .permanent(resolution.source().unwrap())
                .unwrap(),
        )
        .unwrap();
    });
    layers::refresh(&mut s, &t, &mut Sink::off()).unwrap();
    assert_ne!(s.object(land).zone(), Zone::Battlefield);
    assert_eq!(pt(&s, ninja), (2, 2));
}

/// "You have no maximum hand size" on an emblem: its holder discards nothing in the cleanup
/// step, and the opponent still discards down to seven (see CR 514.1).
#[test]
fn an_emblem_with_no_maximum_hand_size_spares_only_its_holder_at_cleanup() {
    let (t, mut s, p) = game();
    let mut x = Scratch::new();
    arrives(&t, &mut s, &mut x, p, "Test Hand Land");
    for player in Seat::BOTH {
        while s.hand_size(player) < 9 {
            let card = find(&s, &t, player, "Test Land");
            let card = if s.object(card).zone() == Zone::Library {
                card
            } else {
                crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Library)))
                    .next()
                    .unwrap()
            };
            s.move_object(&mut Sink::off(), card, Zone::Hand, Place::Top)
                .unwrap();
        }
    }
    layers::refresh(&mut s, &t, &mut Sink::off()).unwrap();
    assert_eq!(s.turn().active(), p);
    assert_eq!(rule_change::maximum_hand(&s, &t, p), u32::MAX);
    assert_eq!(crate::facade::turn::cleanup_discards(&s, &t), 0);
    assert_eq!(rule_change::maximum_hand(&s, &t, p.opponent()), 7);
    assert_eq!(s.hand_size(p.opponent()), 9);
}

/// The card table refuses an emblem whose static ability names the emblem itself, which is
/// no object, sets a value, whose result would depend on the order the layers apply it,
/// changes a rule that is not for players, or whose ability nothing reads from the command
/// zone, such as a replacement effect.
#[test]
fn a_table_refuses_an_emblem_static_the_layers_cannot_apply() {
    for (land, card, unapplied) in [
        (
            "Test This Land",
            "Test This Emblem",
            Unapplied::EmblemAffected,
        ),
        (
            "Test Set Land",
            "Test Set Emblem",
            Unapplied::EmblemModification,
        ),
        (
            "Test Rule Land",
            "Test Rule Emblem",
            Unapplied::EmblemAbility,
        ),
        (
            "Test Replacing Land",
            "Test Replacing Emblem",
            Unapplied::EmblemAbility,
        ),
    ] {
        let table = GameTable::new(
            Format::CONSTRUCTED,
            &CARDS,
            [&[(1, land)], &[(1, "Test Land")]],
        );
        assert_eq!(table.err(), Some(TableError::Static { card, unapplied }));
    }
}

/// A game whose emblems have only triggered abilities, or that has no emblems, lacks the
/// capability, so its layers never look at the players' emblems.
#[test]
fn a_game_without_static_emblems_lacks_the_capability() {
    let deck: &Decklist = &[(1, "Test Ninja"), (9, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    assert!(!t.can(Capability::EmblemStatics));
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &super::events::CARDS,
        [super::events::DECK, super::events::DECK],
    )
    .unwrap();
    assert!(!t.can(Capability::EmblemStatics));
}
