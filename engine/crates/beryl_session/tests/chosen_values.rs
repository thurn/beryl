//! A value a permanent chooses as it enters, in a save: the answer is recorded by the value's
//! name, so a replay finds it in a game whose decklists number the cards and creature types
//! otherwise.

use beryl_engine::card::{
    Ability, CardDef, ChosenKind, Face, Purpose, Replacement, Subtype, Subtypes, Types,
};
use beryl_engine::chosen::ChosenValue;
use beryl_engine::event::Sink;
use beryl_engine::profile::Profile;
use beryl_engine::state::{Zone, ZoneKey};
use beryl_engine::table::{CardTable, Decklist};
use beryl_engine::zone::Place;
use beryl_engine::{
    Choice, Decision, DecisionKind, Format, GameTable, Opt, Replay, Scratch, State, Step, apply,
    next,
};
use beryl_session::save::{Act, Chosen};

static NEEDLE: CardDef = CardDef {
    name: "Test Needle",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::replacing(&Replacement::choose_as_enters(
            ChosenKind::CardName,
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CAVERN: CardDef = CardDef {
    name: "Test Cavern",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::replacing(&Replacement::choose_as_enters(
            ChosenKind::CreatureType,
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static GOBLIN: CardDef = CardDef {
    name: "Test Goblin",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        subtypes: beryl_card::SubtypeWords::new(Subtypes::of(&[Subtype::Goblin])),
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ELF: CardDef = CardDef {
    name: "Test Elf",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        subtypes: beryl_card::SubtypeWords::new(Subtypes::of(&[Subtype::Elf])),
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static LAND: CardDef = CardDef {
    name: "Test Plain Land",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&NEEDLE, &CAVERN, &GOBLIN, &ELF, &LAND]);

/// The game's cards with the creatures first, so the Goblin is game index 0 and Goblin is
/// the first creature type numbered after Elf.
const CREATURES_FIRST: &Decklist = &[
    (4, "Test Goblin"),
    (4, "Test Elf"),
    (4, "Test Needle"),
    (4, "Test Cavern"),
    (24, "Test Plain Land"),
];

/// The same cards in another order, which numbers them otherwise.
const NEEDLE_FIRST: &Decklist = &[
    (4, "Test Needle"),
    (4, "Test Cavern"),
    (4, "Test Elf"),
    (4, "Test Goblin"),
    (24, "Test Plain Land"),
];

fn decide(t: &GameTable, s: &mut State, x: &mut Scratch) -> Decision {
    match next(s, t, x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

fn find(d: &Decision, opt: Opt) -> Choice {
    (0..d.len() as u16)
        .map(Choice)
        .find(|&c| d.candidates.option(c) == Some(opt))
        .unwrap_or_else(|| panic!("no {opt:?}"))
}

/// A game of `deck` in its starting player's first main phase, with a copy of `card` moved to
/// that player's hand and taken: played if a land, cast otherwise, and passed on until the
/// value it chooses is asked. Returns the question.
fn asked(deck: &'static Decklist, card: &str) -> (GameTable, State, Decision) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 11, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    let mut d = decide(&t, &mut s, &mut x);
    while matches!(
        d.kind,
        DecisionKind::PlayOrDraw | DecisionKind::KeepOrMulligan
    ) {
        apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
        d = decide(&t, &mut s, &mut x);
    }
    let p = s.turn().starting_player();
    let slot = (beryl_engine::Slot::all()
        .filter(|&slot| (s.zone(ZoneKey::Of(p, Zone::Library))).contains(slot)))
    .find(|&slot| s.definition_name(&t, slot) == card)
    .unwrap();
    s.move_object(&mut Sink::off(), slot, Zone::Hand, Place::Top)
        .unwrap();
    let d = decide(&t, &mut s, &mut x);
    let take = (0..d.len() as u16).map(Choice).find(|&c| {
        matches!(d.candidates.option(c), Some(Opt::PlayLand(o) | Opt::Cast { slot: o, .. }) if o == slot)
    });
    apply(&mut s, &t, &mut x, &mut Replay, take.unwrap());
    loop {
        let d = decide(&t, &mut s, &mut x);
        if d.kind != DecisionKind::Priority {
            return (t, s, d);
        }
        apply(&mut s, &t, &mut x, &mut Replay, find(&d, Opt::Pass));
    }
}

/// The answer to `d` that names the value called `name`.
fn named(t: &GameTable, d: &Decision, kind: ChosenKind, name: &str) -> Choice {
    (0..d.len() as u16)
        .map(Choice)
        .find(|&c| match d.candidates.option(c) {
            Some(Opt::Number(n)) => ChosenValue::<beryl_engine::Small>::of_number(kind, n)
                .is_some_and(|value| value.name(t) == name),
            _ => false,
        })
        .unwrap_or_else(|| panic!("no {name}"))
}

/// A card name is saved as the name and found in a game that numbers the card otherwise.
#[test]
fn a_chosen_name_is_saved_by_name_and_replays_where_the_cards_are_numbered_otherwise() {
    let (t, s, d) = asked(CREATURES_FIRST, "Test Needle");
    assert_eq!(d.prompt.purpose, Purpose::CardName);
    let c = named(&t, &d, ChosenKind::CardName, "Test Goblin");
    let saved = Chosen::new(&t, &s, &d, c);
    let what = saved.what.as_ref().unwrap();
    assert_eq!(
        what.act,
        Act::Chosen {
            value: "Test Goblin".to_owned()
        }
    );
    let file = serde_json::to_string(&saved).unwrap();
    assert!(
        file.contains(r#""act":"chosen","value":"Test Goblin""#),
        "{file}"
    );
    let loaded: Chosen = serde_json::from_str(&file).unwrap();
    assert_eq!(loaded.find(&t, &s, &d), Some(c));

    // Another table numbers the Goblin otherwise, and the answer finds it by its name.
    let (other_t, other_s, other_d) = asked(NEEDLE_FIRST, "Test Needle");
    let goblin = named(&other_t, &other_d, ChosenKind::CardName, "Test Goblin");
    assert_ne!(
        other_d.candidates.option(goblin),
        d.candidates.option(c),
        "the two games number the Goblin alike: the test shows nothing"
    );
    assert_eq!(loaded.find(&other_t, &other_s, &other_d), Some(goblin));
}

/// A creature type chosen as a land is played is saved as the type's name, and "another
/// creature type" as those words.
#[test]
fn a_chosen_creature_type_is_saved_by_name() {
    let (t, s, d) = asked(CREATURES_FIRST, "Test Cavern");
    assert_eq!(d.prompt.purpose, Purpose::CreatureType);
    for name in ["Goblin", "Elf", "Another creature type"] {
        let c = named(&t, &d, ChosenKind::CreatureType, name);
        let saved = Chosen::new(&t, &s, &d, c);
        let value = name.to_owned();
        assert_eq!(saved.what.as_ref().unwrap().act, Act::Chosen { value });
        assert_eq!(saved.find(&t, &s, &d), Some(c));
    }
}

/// A list of card names longer than one page opens in pages through the session's catalog
/// prompt: the first page offers 62 names and "Another card", and submitting "Another card"
/// opens the second page with the remaining names.
#[test]
fn a_long_list_of_names_pages_through_session_catalog() {
    use beryl_session::StopsSetting;
    use beryl_session::protocol::{Moment, player_view};
    use beryl_session::{DecisionId, SessionId};

    // 70 distinct nonland cards + 1 land, more than OPTIONS (63).
    const fn make_def(name: &'static str) -> CardDef {
        CardDef {
            name,
            shape: beryl_card::definition::Shape::Single,
            faces: &[Face {
                types: Types::SORCERY,
                ..Face::EMPTY
            }],
            tokens: &[],
        }
    }
    static EXTRA: [CardDef; 70] = [
        make_def("Card 00"),
        make_def("Card 01"),
        make_def("Card 02"),
        make_def("Card 03"),
        make_def("Card 04"),
        make_def("Card 05"),
        make_def("Card 06"),
        make_def("Card 07"),
        make_def("Card 08"),
        make_def("Card 09"),
        make_def("Card 10"),
        make_def("Card 11"),
        make_def("Card 12"),
        make_def("Card 13"),
        make_def("Card 14"),
        make_def("Card 15"),
        make_def("Card 16"),
        make_def("Card 17"),
        make_def("Card 18"),
        make_def("Card 19"),
        make_def("Card 20"),
        make_def("Card 21"),
        make_def("Card 22"),
        make_def("Card 23"),
        make_def("Card 24"),
        make_def("Card 25"),
        make_def("Card 26"),
        make_def("Card 27"),
        make_def("Card 28"),
        make_def("Card 29"),
        make_def("Card 30"),
        make_def("Card 31"),
        make_def("Card 32"),
        make_def("Card 33"),
        make_def("Card 34"),
        make_def("Card 35"),
        make_def("Card 36"),
        make_def("Card 37"),
        make_def("Card 38"),
        make_def("Card 39"),
        make_def("Card 40"),
        make_def("Card 41"),
        make_def("Card 42"),
        make_def("Card 43"),
        make_def("Card 44"),
        make_def("Card 45"),
        make_def("Card 46"),
        make_def("Card 47"),
        make_def("Card 48"),
        make_def("Card 49"),
        make_def("Card 50"),
        make_def("Card 51"),
        make_def("Card 52"),
        make_def("Card 53"),
        make_def("Card 54"),
        make_def("Card 55"),
        make_def("Card 56"),
        make_def("Card 57"),
        make_def("Card 58"),
        make_def("Card 59"),
        make_def("Card 60"),
        make_def("Card 61"),
        make_def("Card 62"),
        make_def("Card 63"),
        make_def("Card 64"),
        make_def("Card 65"),
        make_def("Card 66"),
        make_def("Card 67"),
        make_def("Card 68"),
        make_def("Card 69"),
    ];
    static NAMER: CardDef = CardDef {
        name: "Test Namer",
        shape: beryl_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::SORCERY,
            cost: beryl_card::ManaCost::generic(1),
            abilities: &[Ability::spell().effect(&beryl_card::Effect::ChooseValue {
                player: beryl_card::Players::You,
                kind: ChosenKind::CardName,
                among: Some(&beryl_card::Filter::Not(&beryl_card::Filter::Types(
                    Types::LAND,
                ))),
            })],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static SWAMP: CardDef = CardDef {
        name: "Test Swamp",
        shape: beryl_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::LAND,
            abilities: &[Ability::mana(
                beryl_card::Cost::of_parts(&[beryl_card::CostPart::This(
                    beryl_card::CostAction::Tap,
                )]),
                beryl_card::ManaSet {
                    colors: 1 << 2,
                    amount: 1,
                },
            )],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    const fn refs() -> [&'static CardDef; 72] {
        let mut out: [&'static CardDef; 72] = [&NAMER; 72];
        out[1] = &SWAMP;
        let mut i = 0;
        while i < 70 {
            out[i + 2] = &EXTRA[i];
            i += 1;
        }
        out
    }
    static MANY_REFS: [&CardDef; 72] = refs();
    static MANY: CardTable = CardTable::new(&MANY_REFS);
    const DECK_A: &Decklist = &[
        (1, "Test Namer"),
        (1, "Card 00"),
        (1, "Card 01"),
        (1, "Card 02"),
        (1, "Card 03"),
        (1, "Card 04"),
        (1, "Card 05"),
        (1, "Card 06"),
        (1, "Card 07"),
        (1, "Card 08"),
        (1, "Card 09"),
        (1, "Card 10"),
        (1, "Card 11"),
        (1, "Card 12"),
        (1, "Card 13"),
        (1, "Card 14"),
        (1, "Card 15"),
        (1, "Card 16"),
        (1, "Card 17"),
        (1, "Card 18"),
        (1, "Card 19"),
        (1, "Card 20"),
        (1, "Card 21"),
        (1, "Card 22"),
        (1, "Card 23"),
        (1, "Card 24"),
        (1, "Card 25"),
        (1, "Card 26"),
        (1, "Card 27"),
        (1, "Card 28"),
        (1, "Card 29"),
        (1, "Card 30"),
        (1, "Card 31"),
        (1, "Card 32"),
        (1, "Card 33"),
        (1, "Card 34"),
        (1, "Test Swamp"),
    ];
    const DECK_B: &Decklist = &[
        (1, "Test Namer"),
        (1, "Card 35"),
        (1, "Card 36"),
        (1, "Card 37"),
        (1, "Card 38"),
        (1, "Card 39"),
        (1, "Card 40"),
        (1, "Card 41"),
        (1, "Card 42"),
        (1, "Card 43"),
        (1, "Card 44"),
        (1, "Card 45"),
        (1, "Card 46"),
        (1, "Card 47"),
        (1, "Card 48"),
        (1, "Card 49"),
        (1, "Card 50"),
        (1, "Card 51"),
        (1, "Card 52"),
        (1, "Card 53"),
        (1, "Card 54"),
        (1, "Card 55"),
        (1, "Card 56"),
        (1, "Card 57"),
        (1, "Card 58"),
        (1, "Card 59"),
        (1, "Card 60"),
        (1, "Card 61"),
        (1, "Card 62"),
        (1, "Card 63"),
        (1, "Card 64"),
        (1, "Card 65"),
        (1, "Card 66"),
        (1, "Card 67"),
        (1, "Card 68"),
        (1, "Card 69"),
        (1, "Test Swamp"),
    ];

    let t = GameTable::new(Format::CONSTRUCTED, &MANY, [DECK_A, DECK_B]).unwrap();
    let mut s = State::new(&t, 11, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    let mut d = decide(&t, &mut s, &mut x);
    while matches!(
        d.kind,
        DecisionKind::PlayOrDraw | DecisionKind::KeepOrMulligan
    ) {
        apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
        d = decide(&t, &mut s, &mut x);
    }
    let p = s.turn().starting_player();
    let slot = (beryl_engine::Slot::all().filter(|&slot| {
        s.zone(ZoneKey::Of(p, Zone::Hand)).contains(slot)
            || s.zone(ZoneKey::Of(p, Zone::Library)).contains(slot)
    }))
    .find(|&slot| s.definition_name(&t, slot) == "Test Namer")
    .unwrap();
    if !s.zone(ZoneKey::Of(p, Zone::Hand)).contains(slot) {
        s.move_object(&mut Sink::off(), slot, Zone::Hand, Place::Top)
            .unwrap();
    }
    let land = (beryl_engine::Slot::all().filter(|&slot| {
        s.zone(ZoneKey::Of(p, Zone::Hand)).contains(slot)
            || s.zone(ZoneKey::Of(p, Zone::Library)).contains(slot)
    }))
    .find(|&slot| s.definition_name(&t, slot) == "Test Swamp")
    .unwrap();
    s.move_object(&mut Sink::off(), land, Zone::Battlefield, Place::Top)
        .unwrap();
    let mut d = decide(&t, &mut s, &mut x);
    while s.turn().step() != beryl_engine::TurnStep::PrecombatMain {
        apply(&mut s, &t, &mut x, &mut Replay, find(&d, Opt::Pass));
        d = decide(&t, &mut s, &mut x);
    }
    let cast = (0..d.len() as u16)
        .map(Choice)
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { slot: o, .. }) if o == slot))
        .unwrap();
    apply(&mut s, &t, &mut x, &mut Replay, cast);
    let d = loop {
        let d = decide(&t, &mut s, &mut x);
        if d.kind != DecisionKind::Priority {
            break d;
        }
        apply(&mut s, &t, &mut x, &mut Replay, find(&d, Opt::Pass));
    };
    assert_eq!(d.prompt.purpose, Purpose::CardNameOfKind);

    let id = DecisionId {
        session: SessionId(1),
        seq: 1,
    };
    let view = player_view(
        &t,
        beryl_engine::Observation::new(&s, d.player),
        Moment::Deciding(id, &d, None),
        StopsSetting::SMART,
        &[],
    );
    let beryl_session::Status::Deciding { decision } = &view.status else {
        panic!("expected deciding");
    };
    assert_eq!(decision.candidates.len(), beryl_engine::OPTIONS);
    assert_eq!(
        crate::common::english(&decision.candidates.last().unwrap().label),
        "Another card"
    );

    // Picking "Another card" answers page 1 and opens page 2.
    let another = named(&t, &d, ChosenKind::CardName, "Another card");
    apply(&mut s, &t, &mut x, &mut Replay, another);

    let d2 = decide(&t, &mut s, &mut x);
    assert_eq!(d2.prompt.purpose, Purpose::CardNameOfKind);
    let view2 = player_view(
        &t,
        beryl_engine::Observation::new(&s, d2.player),
        Moment::Deciding(id, &d2, None),
        StopsSetting::SMART,
        &[],
    );
    let beryl_session::Status::Deciding { decision: dec2 } = &view2.status else {
        panic!("expected deciding");
    };
    // 71 nonland cards total (70 + Test Namer) - 62 on page 1 = 9 left + "Another card" = 10.
    assert_eq!(dec2.candidates.len(), 10);
    assert_eq!(
        crate::common::english(&dec2.candidates.last().unwrap().label),
        "Another card"
    );
}
