//! The cases of the timing rules on hand-built steps: which case each act is of, and what a
//! case is made of where a reader looks. The rules that change a step's timing from its
//! case's values are in `rules.rs`.

use std::collections::BTreeSet;

use super::conventions::DATA;
use super::{case_of, time_script, timing_of};
use crate::protocol::{
    CardHandling, Counter, Mana, ObjectId, ObjectView, PaidCost, Side, StackItem, Step as TurnStep,
    TargetRef, Why, ZoneName,
};
use crate::script::{
    Act, AffectTone, Arrow, Entry, Fact, Mark, Notice, Script, Span, Step, Stream, Subject, Table,
    Tally,
};

pub(super) fn card(slot: u16, zone: ZoneName, controller: Side) -> ObjectView {
    ObjectView::card(ObjectId(slot), "Card", zone, controller, controller)
}

pub(super) fn object(slot: u16) -> Subject {
    Subject::Object {
        slot: ObjectId(slot),
    }
}

pub(super) fn player(player: Side) -> Subject {
    Subject::Player { player }
}

pub(super) fn fly(from: ZoneName, why: Why, object: ObjectView) -> Act {
    Act::Fly {
        from,
        why,
        object,
        at: None,
        item: None,
        origin: None,
    }
}

pub(super) fn vanish(subject: Subject, why: Why, object: Option<ObjectView>) -> Act {
    Act::Vanish {
        subject,
        from: ZoneName::Battlefield,
        why,
        object,
        at: None,
    }
}

fn ability(triggered: bool) -> StackItem {
    StackItem::Ability {
        source: Some(ObjectId(1)),
        ability: 0,
        granted: false,
        name: "Ability".to_owned(),
        triggered,
        taps_to_pay: None,
        chapter: None,
        crew: None,
        cycling: false,
        nth: 0,
        text: None,
        controller: Side::YOU,
        manual: None,
        targets: Vec::new(),
        x: 0,
        count: 1,
    }
}

pub(super) fn point(span: Span, arrow: Arrow, to: Subject) -> Act {
    Act::Point {
        span,
        arrow,
        from: object(1),
        to,
        lane: 0,
    }
}

pub(super) fn mark(span: Span, mark: Mark) -> Act {
    Act::Mark {
        span,
        mark,
        on: object(1),
    }
}

/// The data's case names of every verb, as `verb/case`.
fn data_cases() -> BTreeSet<String> {
    let data: serde_json::Value = serde_json::from_str(DATA).unwrap();
    let mut cases = BTreeSet::new();
    for verb in data["verbs"].as_array().unwrap() {
        let name = verb["name"].as_str().unwrap();
        for case in verb["cases"].as_object().into_iter().flat_map(|c| c.keys()) {
            cases.insert(format!("{name}/{case}"));
        }
    }
    cases
}

#[test]
fn escape_case_requires_a_graveyard_cast_with_escape_paid() {
    let table = Table::empty(20);
    let mut act = fly(
        ZoneName::Graveyard,
        Why::Cast,
        card(1, ZoneName::Stack, Side::YOU),
    );
    let Act::Fly { ref mut item, .. } = act else {
        unreachable!()
    };
    *item = Some(StackItem::Spell {
        slot: ObjectId(1),
        targets: vec![],
        x: 0,
        paid: vec![PaidCost::Escape],
        count: 1,
    });
    assert_eq!(case_of(&act, &table, &[&act]), Some("escape"));
    let Act::Fly { ref mut item, .. } = act else {
        unreachable!()
    };
    *item = Some(StackItem::spell(ObjectId(1)));
    assert_eq!(case_of(&act, &table, &[&act]), None);
}

/// One hand-built act for each case the data names, each found as that case; the `tray` and
/// `sort` cases of `lift` are the web stage's own steps, of the cards a prompt holds up, which
/// no script has.
#[test]
#[allow(clippy::too_many_lines)] // One act per case.
fn each_case_of_the_data_is_found_on_one_act() {
    let table = Table::empty(20);
    let mut beginning = Table::empty(20);
    beginning.turn.step = TurnStep::Draw;
    let mut opening = Table::empty(20);
    opening.turn.number = 0;
    let mut stack = Table::empty(20);
    stack
        .objects
        .insert(ObjectId(2), card(2, ZoneName::Stack, Side::YOU));
    stack.stack.push(Entry {
        item: StackItem::Spell {
            slot: ObjectId(2),
            targets: vec![TargetRef::Object { slot: ObjectId(1) }],
            x: 0,
            paid: Vec::new(),
            count: 1,
        },
        id: None,
    });
    let mut warp_stack = Table::empty(20);
    warp_stack.stack.push(Entry {
        item: StackItem::Ability {
            source: Some(ObjectId(1)),
            ability: 0,
            granted: false,
            triggered: true,
            name: "Quantum Riddler".to_owned(),
            text: Some(
                "Exile this at the beginning of the next end step. You may cast it from exile on a later turn."
                    .to_owned(),
            ),
            targets: Vec::new(),
            taps_to_pay: None,
            chapter: None,
            crew: None,
            cycling: false,
            nth: 0,
            x: 0,
            count: 1,
            controller: Side::YOU,
            manual: None,
        },
        id: Some(1),
    });
    let (you, them) = (Side::YOU, Side::OPPONENT);
    let tapped = ObjectView {
        tapped: true,
        ..card(1, ZoneName::Battlefield, you)
    };
    let drawn = fly(ZoneName::Library, Why::Draw, card(1, ZoneName::Hand, you));
    let other = fly(ZoneName::Library, Why::Draw, card(2, ZoneName::Hand, you));
    let strike = |to| Act::Strike {
        source: ObjectId(1),
        to,
        amount: 2,
        object: None,
    };
    let streak = |stream| Act::Streak {
        from: Some(object(1)),
        to: object(2),
        stream,
        amount: 1,
        object: None,
    };
    let life = |life| Act::Count {
        tally: Tally::Life { player: you, life },
    };
    let counters = |counter| Act::Count {
        tally: Tally::Counters {
            counter,
            object: card(1, ZoneName::Battlefield, you),
            amass: false,
        },
    };
    let stats = Act::Count {
        tally: Tally::Stats {
            object: card(1, ZoneName::Battlefield, you),
        },
    };
    let counters_count = |counter, count| {
        let mut obj = card(1, ZoneName::Battlefield, you);
        if count != 0 {
            obj.counters.push(crate::protocol::CounterView {
                kind: counter,
                count,
            });
        }
        Act::Count {
            tally: Tally::Counters {
                counter,
                object: obj,
                amass: false,
            },
        }
    };
    let amass_count = {
        let mut obj = card(1, ZoneName::Battlefield, you);
        obj.counters.push(crate::protocol::CounterView {
            kind: Counter::PlusOne,
            count: 1,
        });
        Act::Count {
            tally: Tally::Counters {
                counter: Counter::PlusOne,
                object: obj,
                amass: true,
            },
        }
    };
    let mut table_with_counters = table.clone();
    {
        let mut obj = card(1, ZoneName::Battlefield, you);
        obj.counters = vec![
            crate::protocol::CounterView {
                kind: Counter::PlusOne,
                count: 2,
            },
            crate::protocol::CounterView {
                kind: Counter::Shield,
                count: 1,
            },
            crate::protocol::CounterView {
                kind: Counter::Loyalty,
                count: 4,
            },
        ];
        table_with_counters.objects.insert(obj.slot, obj);
    }
    let appear = |from, why| Act::Appear {
        from,
        why,
        object: card(1, ZoneName::Battlefield, you),
        at: None,
        item: None,
    };
    let emerge = |triggered| Act::Emerge {
        id: 1,
        item: ability(triggered),
        at: None,
    };
    let gone = |zone| Some(card(1, zone, you));
    let set = |fact| Act::Set { fact };
    let announce = |notice| Act::Announce { notice };
    let cases: Vec<(&str, Act, &Table, Vec<&Act>)> = vec![
        (
            "helpful",
            Act::Affect {
                subject: object(1),
                tone: crate::script::AffectTone::Helpful,
            },
            &table,
            vec![],
        ),
        (
            "harmful",
            Act::Affect {
                subject: object(1),
                tone: crate::script::AffectTone::Harmful,
            },
            &table,
            vec![],
        ),
        (
            "land played",
            fly(
                ZoneName::Hand,
                Why::Play,
                card(1, ZoneName::Battlefield, you),
            ),
            &table,
            vec![],
        ),
        (
            "opponent land played",
            fly(
                ZoneName::Hand,
                Why::Play,
                card(1, ZoneName::Battlefield, them),
            ),
            &table,
            vec![],
        ),
        (
            "opponent exile from hand",
            fly(ZoneName::Hand, Why::Exile, card(1, ZoneName::Exile, them)),
            &table,
            vec![],
        ),
        (
            "permanent resolves",
            fly(
                ZoneName::Stack,
                Why::Resolve,
                card(1, ZoneName::Battlefield, you),
            ),
            &table,
            vec![],
        ),
        (
            "library to battlefield",
            fly(
                ZoneName::Library,
                Why::Return,
                card(1, ZoneName::Battlefield, you),
            ),
            &table,
            vec![],
        ),
        (
            "opponent library to battlefield",
            fly(
                ZoneName::Library,
                Why::Return,
                card(1, ZoneName::Battlefield, them),
            ),
            &table,
            vec![],
        ),
        (
            "opponent graveyard to hand",
            fly(
                ZoneName::Graveyard,
                Why::Return,
                card(1, ZoneName::Hand, them),
            ),
            &table,
            vec![],
        ),
        (
            "exile to battlefield",
            fly(
                ZoneName::Exile,
                Why::Return,
                card(1, ZoneName::Battlefield, you),
            ),
            &table,
            vec![],
        ),
        (
            "exile to stack",
            fly(ZoneName::Exile, Why::Cast, card(1, ZoneName::Stack, you)),
            &table,
            vec![],
        ),
        (
            "escape",
            Act::Fly {
                from: ZoneName::Graveyard,
                why: Why::Cast,
                object: card(1, ZoneName::Stack, you),
                at: None,
                item: Some(StackItem::Spell {
                    slot: ObjectId(1),
                    targets: vec![],
                    x: 0,
                    paid: vec![PaidCost::Escape],
                    count: 1,
                }),
                origin: None,
            },
            &table,
            vec![],
        ),
        (
            "mill",
            fly(
                ZoneName::Library,
                Why::Mill,
                card(1, ZoneName::Graveyard, you),
            ),
            &table,
            vec![],
        ),
        (
            "discard",
            fly(
                ZoneName::Hand,
                Why::Discard,
                card(1, ZoneName::Graveyard, you),
            ),
            &table,
            vec![],
        ),
        (
            "opponent discard",
            fly(
                ZoneName::Hand,
                Why::Discard,
                card(1, ZoneName::Graveyard, them),
            ),
            &table,
            vec![],
        ),
        (
            "random discard",
            fly(
                ZoneName::Hand,
                Why::RandomDiscard,
                card(1, ZoneName::Graveyard, you),
            ),
            &table,
            vec![],
        ),
        (
            "opponent random discard",
            fly(
                ZoneName::Hand,
                Why::RandomDiscard,
                card(1, ZoneName::Graveyard, them),
            ),
            &table,
            vec![],
        ),
        (
            "own spell cast",
            fly(ZoneName::Hand, Why::Cast, card(1, ZoneName::Stack, you)),
            &table,
            vec![],
        ),
        (
            "opponent spell cast",
            fly(ZoneName::Hand, Why::Cast, card(1, ZoneName::Stack, them)),
            &table,
            vec![],
        ),
        ("draw", drawn.clone(), &beginning, vec![]),
        ("fast draw", drawn.clone(), &table, vec![]),
        ("draw of several", drawn.clone(), &table, vec![&other]),
        (
            "opponent draw",
            fly(
                ZoneName::Library,
                Why::Draw,
                ObjectView::hidden(ObjectId(1), ZoneName::Hand, them, them),
            ),
            &table,
            vec![],
        ),
        (
            "token",
            appear(ZoneName::Nowhere, Why::Created),
            &table,
            vec![],
        ),
        (
            "spell copy",
            Act::Appear {
                from: ZoneName::Nowhere,
                why: Why::Created,
                object: ObjectView {
                    token: true,
                    ..card(1, ZoneName::Stack, you)
                },
                at: None,
                item: None,
            },
            &table,
            vec![],
        ),
        (
            "opening hand",
            appear(ZoneName::Library, Why::Draw),
            &table,
            vec![],
        ),
        (
            "mulligan",
            Act::Vanish {
                subject: object(1),
                from: ZoneName::Hand,
                why: Why::Effect,
                object: gone(ZoneName::Library),
                at: None,
            },
            &table,
            vec![],
        ),
        (
            "opening hand",
            Act::Lift {
                span: Span::Begin,
                handling: CardHandling::Hand { side: them },
            },
            &opening,
            vec![],
        ),
        (
            "destroyed",
            vanish(object(1), Why::Destroy, gone(ZoneName::Graveyard)),
            &table,
            vec![],
        ),
        (
            "countered",
            vanish(object(1), Why::Counter, gone(ZoneName::Graveyard)),
            &table,
            vec![],
        ),
        (
            "resolved instant or sorcery",
            vanish(object(1), Why::Resolve, gone(ZoneName::Graveyard)),
            &table,
            vec![],
        ),
        (
            "exiled",
            vanish(object(1), Why::Exile, gone(ZoneName::Exile)),
            &table,
            vec![],
        ),
        (
            "warped",
            vanish(object(1), Why::Effect, gone(ZoneName::Exile)),
            &warp_stack,
            vec![],
        ),
        (
            "bounced",
            vanish(object(1), Why::Return, gone(ZoneName::Hand)),
            &table,
            vec![],
        ),
        // An opponent's spell returned from the stack to their hand breaks up as a countered
        // spell does.
        (
            "countered",
            Act::Vanish {
                subject: object(1),
                from: ZoneName::Stack,
                why: Why::Return,
                object: gone(ZoneName::Hand),
                at: None,
            },
            &table,
            vec![],
        ),
        (
            "sacrificed",
            vanish(object(1), Why::Sacrifice, gone(ZoneName::Graveyard)),
            &table,
            vec![],
        ),
        (
            "ability finished",
            vanish(Subject::Ability { id: 1 }, Why::Resolve, None),
            &table,
            vec![],
        ),
        ("triggered ability", emerge(true), &table, vec![]),
        ("activated ability", emerge(false), &table, vec![]),
        ("tap", Act::Tap { object: tapped }, &table, vec![]),
        (
            "untap",
            Act::Tap {
                object: card(1, ZoneName::Battlefield, you),
            },
            &table,
            vec![],
        ),
        ("blocked attacker", strike(object(2)), &table, vec![]),
        ("unblocked attacker", strike(player(them)), &table, vec![]),
        (
            "mana",
            streak(Stream::Mana { color: Mana::Blue }),
            &table,
            vec![],
        ),
        ("damage", streak(Stream::Damage), &table, vec![]),
        ("energy", streak(Stream::Energy), &table, vec![]),
        (
            "player counters",
            Act::Count {
                tally: Tally::PlayerCounters {
                    player: you,
                    counters: vec![],
                },
            },
            &table,
            vec![],
        ),
        ("life loss", life(17), &table, vec![]),
        ("life gain", life(23), &table, vec![]),
        ("counter", counters(Counter::PlusOne), &table, vec![]),
        (
            "counter add",
            counters_count(Counter::PlusOne, 1),
            &table,
            vec![],
        ),
        ("amass", amass_count, &table, vec![]),
        (
            "counter add negative",
            counters_count(Counter::MinusOne, 1),
            &table,
            vec![],
        ),
        (
            "counter remove",
            counters_count(Counter::PlusOne, 1),
            &table_with_counters,
            vec![],
        ),
        (
            "shield counter add",
            counters_count(Counter::Shield, 1),
            &table,
            vec![],
        ),
        (
            "shield counter remove",
            counters_count(Counter::Shield, 0),
            &table_with_counters,
            vec![],
        ),
        ("stats change", stats, &table, vec![]),
        ("loyalty", counters(Counter::Loyalty), &table, vec![]),
        (
            "loyalty up",
            counters_count(Counter::Loyalty, 3),
            &table,
            vec![],
        ),
        (
            "loyalty down",
            counters_count(Counter::Loyalty, 3),
            &table_with_counters,
            vec![],
        ),
        (
            "step begins",
            set(Fact::Turn {
                number: 2,
                own_number: 1,
                active: them,
                step: TurnStep::Upkeep,
            }),
            &table,
            vec![],
        ),
        (
            "library shuffled",
            set(Fact::Library {
                player: you,
                order: Vec::new(),
            }),
            &table,
            vec![],
        ),
        (
            "game's end",
            Act::Dwell {
                subject: player(you),
                loss: None,
            },
            &table,
            vec![],
        ),
        (
            "turn banner",
            announce(Notice::Turn { active: them }),
            &table,
            vec![],
        ),
        (
            "scry pill",
            announce(Notice::Scry {
                player: them,
                top: 1,
                bottom: 0,
            }),
            &table,
            vec![],
        ),
        (
            "coin",
            announce(Notice::Coin {
                player: you,
                won: true,
                source: ObjectId(1),
            }),
            &table,
            vec![],
        ),
        (
            "source line",
            point(Span::Begin, Arrow::Source, object(2)),
            &table,
            vec![],
        ),
        (
            "target arrow",
            point(Span::Begin, Arrow::HostileTarget, object(2)),
            &table,
            vec![],
        ),
        (
            "stack arrow",
            point(Span::Begin, Arrow::HostileTarget, object(2)),
            &stack,
            vec![],
        ),
        (
            "block line",
            point(Span::Begin, Arrow::Block, object(2)),
            &table,
            vec![],
        ),
        (
            "attack line",
            point(Span::Begin, Arrow::Attack, player(them)),
            &table,
            vec![],
        ),
        (
            "end",
            point(Span::End, Arrow::HostileTarget, object(2)),
            &table,
            vec![],
        ),
        (
            "source line end",
            point(Span::End, Arrow::Source, object(2)),
            &table,
            vec![],
        ),
        (
            "eligible",
            mark(Span::Begin, Mark::Eligible),
            &table,
            vec![],
        ),
        (
            "selected",
            mark(Span::Begin, Mark::Selected),
            &table,
            vec![],
        ),
        (
            "target",
            mark(Span::Begin, Mark::FriendlyTarget),
            &table,
            vec![],
        ),
        ("paying", mark(Span::Begin, Mark::Paying), &table, vec![]),
        ("end", mark(Span::End, Mark::Eligible), &table, vec![]),
        (
            "helpful",
            Act::Affect {
                subject: object(1),
                tone: AffectTone::Helpful,
            },
            &table,
            vec![],
        ),
        (
            "harmful",
            Act::Affect {
                subject: object(1),
                tone: AffectTone::Harmful,
            },
            &table,
            vec![],
        ),
    ];
    let mut found = BTreeSet::new();
    for (case, act, table, others) in &cases {
        let mut beside = vec![act];
        beside.extend(others.iter().copied());
        assert_eq!(case_of(act, table, &beside), Some(*case), "{act:?}");
        found.insert(format!("{}/{case}", act.verb().name()));
    }
    // A permanent destroyed by a spell targeting it is struck by its bolt first, which the
    // step's cause says and its act alone does not.
    let mut destroying = stack.clone();
    destroying
        .objects
        .insert(ObjectId(1), card(1, ZoneName::Battlefield, them));
    let destroyed = Script {
        reset: None,
        beats: vec![vec![Step {
            act: vanish(object(1), Why::Destroy, gone(ZoneName::Graveyard)),
            cause: Some(object(2)),
        }]],
        timing: Vec::new(),
    };
    let bolted = time_script(&destroyed, &destroying);
    let case = bolted[0].case.clone().expect("a bolted step has a case");
    found.insert(format!("vanish/{case}"));
    let wanted: BTreeSet<String> = data_cases()
        .into_iter()
        .filter(|case| case != "lift/tray" && case != "lift/sort")
        .collect();
    assert_eq!(found, wanted);
}

/// The opponent's hand that they consider is held up at once only before the first turn, when
/// it lies under the opening; in a game it lifts at the verb's pace.
#[test]
fn a_hand_lifts_at_once_only_under_the_opening() {
    let look = Act::Lift {
        span: Span::Begin,
        handling: CardHandling::Hand {
            side: Side::OPPONENT,
        },
    };
    let mut table = Table::empty(20);
    assert_eq!(case_of(&look, &table, &[&look]), None);
    table.turn.number = 0;
    assert_eq!(case_of(&look, &table, &[&look]), Some("opening hand"));
}

/// A session's look at the top of a library is no case: it plays with the verb's values.
#[test]
fn a_look_at_a_library_is_no_case_and_lifts_each_card_in_turn() {
    let look = Act::Lift {
        span: Span::Begin,
        handling: CardHandling::Library {
            side: Side::OPPONENT,
            count: Some(3),
            scry: None,
        },
    };
    let table = Table::empty(20);
    assert_eq!(case_of(&look, &table, &[&look]), None);
    let timing = timing_of(&look, &table, None, &[&look]);
    let each = timing.each.unwrap();
    assert!((timing.duration - (each + 2.0 * timing.stagger)).abs() < 1e-9);
}

/// One timing for each step, in playing order, whatever the beats: the second beat's tap is
/// timed as the second step and the third beat's count as the last.
#[test]
fn a_script_of_three_beats_has_one_timing_per_step() {
    let step = |act| Step { act, cause: None };
    let mut lands = card(1, ZoneName::Battlefield, Side::YOU);
    let script = Script {
        reset: None,
        beats: vec![
            vec![step(fly(ZoneName::Hand, Why::Play, lands.clone()))],
            vec![step(Act::Tap {
                object: {
                    lands.tapped = true;
                    lands.clone()
                },
            })],
            vec![
                step(Act::Count {
                    tally: Tally::Life {
                        player: Side::YOU,
                        life: 18,
                    },
                }),
                step(Act::Count {
                    tally: Tally::Life {
                        player: Side::YOU,
                        life: 18,
                    },
                }),
            ],
        ],
        timing: Vec::new(),
    };
    let timings = time_script(&script, &Table::empty(20));
    let cases: Vec<_> = timings.iter().map(|t| t.case.as_deref()).collect();
    // The second count finds the table the first left: the life total no longer changes.
    assert_eq!(
        cases,
        [Some("land played"), Some("tap"), Some("life loss"), None]
    );
}

/// Every shape of step a client makes itself has one timing, and an arrow's says the client
/// names what it waits for.
#[test]
fn own_timings_has_an_entry_for_every_own_step() {
    use super::{OwnStep, own_timings};
    let timings = own_timings();
    let steps: Vec<OwnStep> = timings.entries.iter().map(|entry| entry.step).collect();
    assert_eq!(steps, OwnStep::all());
    for entry in &timings.entries {
        assert!(entry.timing.after.is_empty(), "{entry:?}");
        let begins_arrow = matches!(entry.step, OwnStep::ArrowBegins { .. });
        assert_eq!(entry.after_ends, begins_arrow, "{entry:?}");
    }
    let tray = |sorted| {
        timings
            .entries
            .iter()
            .find(|e| e.step == OwnStep::TrayLifts { sorted })
            .and_then(|e| e.timing.case.clone())
    };
    assert_eq!(tray(false).as_deref(), Some("tray"));
    assert_eq!(tray(true).as_deref(), Some("sort"));
}

/// The cards that stay in a hand regroup in a sixth of a second as a card is drawn into it,
/// whatever the draw's own time; a permanent's row makes room once it has turned, which is
/// `TURNED` of its step in `ui/src/stage/tracks.ts`, where the web stage turns the card; and a
/// strike sends where its creature dashes and where its blow lands.
#[test]
fn a_step_says_when_what_it_makes_room_among_moves_and_a_strike_its_phases() {
    use super::{Phase, Room};
    let table = Table::empty(20);
    let time = |act: &Act| timing_of(act, &table, None, &[act]);

    let draw = fly(
        ZoneName::Library,
        Why::Draw,
        card(1, ZoneName::Hand, Side::YOU),
    );
    assert_eq!(time(&draw).room, Room::For { ms: 250.0 });

    let mut land = card(2, ZoneName::Battlefield, Side::YOU);
    land.tapped = true;
    assert_eq!(
        time(&Act::Tap { object: land }).room,
        Room::From { share: 0.6 }
    );

    let strike = Act::Strike {
        source: ObjectId(3),
        to: player(Side::OPPONENT),
        amount: 2,
        object: None,
    };
    let phase = |name: &str, at| Phase {
        name: name.to_owned(),
        at,
    };
    let timing = time(&strike);
    // It deals 2 and the table shows no power for it: the band of power 2 to 3.
    assert_eq!(timing.phases, [phase("poise", 0.165), phase("hit", 0.301)]);
    assert_eq!(timing.profile, 1);
    assert_eq!(timing.room, Room::Step);

    // What leaves the battlefield for a graveyard touches no hand, and what vanishes from
    // one leaves its room to close once it has gone.
    let dies = vanish(
        object(2),
        Why::Destroy,
        Some(card(2, ZoneName::Graveyard, Side::YOU)),
    );
    assert_eq!(time(&dies).room, Room::Step);
    assert!(time(&draw).phases.is_empty());
}

#[test]
fn affect_cues_choose_a_tone_without_delaying_the_next_step() {
    for (tone, expected) in [
        (AffectTone::Helpful, "choice-helpful"),
        (AffectTone::Harmful, "choice-harmful"),
    ] {
        let act = Act::Affect {
            subject: object(1),
            tone,
        };
        let table = Table::empty(20);
        let timing = timing_of(&act, &table, None, &[]);
        let effects = super::effects_of(&act, &table, None);
        assert!(timing.duration.abs() < f64::EPSILON);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].name, expected);
        assert_eq!(effects[0].duration, Some(750.0));
    }
}

#[test]
fn spell_copy_pulses_original_spell_from_stack_trigger() {
    let mut table = Table::empty(20);
    let source = card(2, ZoneName::Stack, Side::YOU);
    table.objects.insert(source.slot, source);
    table.stack.push(Entry {
        item: StackItem::Spell {
            slot: ObjectId(2),
            targets: vec![],
            x: 0,
            paid: vec![],
            count: 1,
        },
        id: None,
    });
    table.stack.push(Entry {
        item: StackItem::Ability {
            source: Some(ObjectId(2)),
            ability: 0,
            granted: false,
            name: "Tendrils of Agony".to_owned(),
            triggered: true,
            taps_to_pay: None,
            chapter: None,
            crew: None,
            cycling: false,
            nth: 0,
            text: Some("Storm".to_owned()),
            controller: Side::YOU,
            manual: None,
            targets: vec![],
            x: 0,
            count: 1,
        },
        id: Some(1),
    });

    let copy = Act::Appear {
        from: ZoneName::Nowhere,
        why: Why::Created,
        object: ObjectView {
            token: true,
            ..card(512, ZoneName::Stack, Side::YOU)
        },
        at: None,
        item: Some(StackItem::Spell {
            slot: ObjectId(512),
            targets: vec![],
            x: 0,
            paid: vec![],
            count: 1,
        }),
    };

    let from_trigger = time_script(
        &Script {
            beats: vec![vec![Step {
                act: copy.clone(),
                cause: Some(Subject::Ability { id: 1 }),
            }]],
            reset: None,
            timing: vec![],
        },
        &table,
    );
    assert_eq!(from_trigger[0].case.as_deref(), Some("spell copy"));
    assert_eq!(from_trigger[0].effects.len(), 1);
    assert_eq!(from_trigger[0].effects[0].name, "storm-pulse");
    assert_eq!(from_trigger[0].effects[0].on, Some(object(2)));

    let from_spell = time_script(
        &Script {
            beats: vec![vec![Step {
                act: copy,
                cause: Some(object(2)),
            }]],
            reset: None,
            timing: vec![],
        },
        &table,
    );
    assert_eq!(from_spell[0].effects.len(), 1);
    assert_eq!(from_spell[0].effects[0].name, "storm-pulse");
    assert_eq!(from_spell[0].effects[0].on, None);
}
