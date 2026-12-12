//! The protocol's unit tests.

use super::{costs::cost_text, mana_text};
use vellum_engine::card::{Cost, CostPart, ManaCost};
use vellum_engine::state::CounterKind;
use vellum_messages::Msg;

#[test]
fn costs_read_as_printed() {
    const STAFF: &[CostPart] = &[CostPart::TAP, CostPart::remove(CounterKind::Story)];
    let mana = |generic, symbols, x| ManaCost {
        generic,
        symbols,
        x,
        ..ManaCost::NONE
    };
    // Jace, the Mind Sculptor's -1, Map's cost, Staff of the Storyteller's, kicker {X}.
    let english = |cost: &Cost| crate::ai::english().format(&cost_text(cost));
    let loyalty = Cost::loyalty(-1);
    assert_eq!(english(&loyalty), "\u{2212}1");
    let map = Cost::of(mana(1, [0; 6], 0), &[CostPart::TAP, CostPart::SACRIFICE]);
    assert_eq!(english(&map), "{1}, {T}, Sacrifice this");
    let staff = Cost::of(mana(0, [1, 0, 0, 0, 0, 0], 0), STAFF);
    assert_eq!(english(&staff), "{W}, {T}, Remove a story counter");
    assert_eq!(mana_text(mana(0, [0; 6], 1)), "{X}");
    assert_eq!(mana_text(mana(2, [0, 2, 0, 0, 0, 0], 0)), "{2}{U}{U}");
    let hybrid = vellum_engine::card::mana("{2}{W/B}{W/B}{U}");
    assert_eq!(mana_text(hybrid), "{2}{W/B}{W/B}{U}");
    assert_eq!(mana_text(vellum_engine::card::mana("{B/W}")), "{W/B}");
}

#[test]
fn a_neutral_view_round_trips_without_manual_defaults_on_the_wire() {
    use super::{ObjectId, ObjectView, PlayerState, PlayerView, Side, Status, ZoneName};

    let mut view = PlayerView::neutral(PlayerState::neutral(20), PlayerState::neutral(20));
    view.objects.push(ObjectView::hidden(
        ObjectId(1),
        ZoneName::Sideboard,
        Side::OPPONENT,
        Side::OPPONENT,
    ));
    let wire = serde_json::to_value(&view).unwrap();
    assert_eq!(wire["status"]["kind"], "free");
    assert!(wire["turn"]["priority"].is_null());
    assert!(wire.get("table").is_none());
    assert!(wire["players"]["you"].get("namedCounters").is_none());
    let object = &wire["objects"][0];
    for key in ["note", "pinned", "face", "namedCounters", "doesntUntap"] {
        assert!(object.get(key).is_none(), "{key} has a wire default");
    }
    let decoded: PlayerView = serde_json::from_value(wire).unwrap();
    assert_eq!(decoded.status, Status::Free);
    assert_eq!(decoded, view);
}

fn counter_game() -> (vellum_engine::GameTable, vellum_engine::State) {
    use vellum_card::definition::Shape;
    use vellum_engine::card::{Ability, Amount, CardDef, Cost, Effect, Face, Players, Types};
    use vellum_engine::{CardTable, Decklist, Format, GameTable, Profile, State};

    static SOURCE: CardDef = CardDef {
        name: "Test Energy Source",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::ARTIFACT,
            abilities: &[
                Ability::activated(Cost::TAP).effect(&Effect::AddPlayerCounters {
                    player: Players::You,
                    kind: CounterKind::Energy,
                    count: Amount::Fixed(1),
                }),
            ],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable = CardTable::new(&[&SOURCE]);
    const DECK: &Decklist = &[(40, "Test Energy Source")];

    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let state = State::deal(&table, 5, Profile::EXACT).unwrap();
    (table, state)
}

#[test]
fn both_seats_see_both_players_energy_and_its_count_step() {
    use super::{Moment, Side, StopsSetting, player_view};
    use crate::script::{Act, Heard, Screen, Tally};
    use vellum_engine::event::Event;
    use vellum_engine::{Observation, Seat};

    let (table, before) = counter_game();
    let mut after = before;
    after
        .add_player_counters(Seat::P0, CounterKind::Energy, 2)
        .unwrap();
    after
        .add_player_counters(Seat::P1, CounterKind::Energy, 3)
        .unwrap();
    let event = Event::PlayerCounters {
        player: Seat::P0,
        kind: CounterKind::Energy,
        count: 2,
    };
    for viewer in [Seat::P0, Seat::P1] {
        let view = |state, events| {
            player_view(
                &table,
                Observation::new(state, viewer),
                Moment::Playing,
                StopsSetting::default(),
                events,
            )
        };
        let mut screen = Screen::default();
        screen.script(&view(&before, &[]), &Heard::default());
        let view = view(&after, std::slice::from_ref(&event));
        let (you, opponent, changed) = if viewer == Seat::P0 {
            (2, 3, Side::YOU)
        } else {
            (3, 2, Side::OPPONENT)
        };
        for (player, expected) in [
            (view.players.you(), you),
            (view.players.at(Side::OPPONENT), opponent),
        ] {
            let [energy] = &player.named_counters[..] else {
                panic!("expected one kind")
            };
            assert_eq!(energy.name, CounterKind::Energy.name());
            assert_eq!(energy.count, expected);
        }
        let script = screen.script(&view, &Heard::default());
        assert!(script.beats.iter().flatten().any(|step| {
            matches!(&step.act, Act::Count { tally: Tally::PlayerCounters { player, counters } }
                if *player == changed && counters[0].count == 2)
        }));
    }
}

#[test]
fn a_checkpoint_restores_player_counters_from_the_save() {
    use crate::checkpoint::Checkpoint;
    use vellum_engine::Seat;

    let (table, mut start) = counter_game();
    start.board().begin_before_turn(2, Seat::P1);
    start
        .add_player_counters(Seat::P0, CounterKind::Energy, 7)
        .unwrap();
    start
        .add_player_counters(Seat::P1, CounterKind::Energy, 11)
        .unwrap();
    let file = serde_json::to_vec(&Checkpoint::of(&table, &start)).unwrap();
    let loaded: Checkpoint = serde_json::from_slice(&file).unwrap();
    let (_, mut restored) = counter_game();
    loaded.arrange(&table, &mut restored, 5).unwrap();
    assert_eq!(
        restored.player_counters_of(Seat::P0, CounterKind::Energy),
        7
    );
    assert_eq!(
        restored.player_counters_of(Seat::P1, CounterKind::Energy),
        11
    );
}

#[test]
#[allow(clippy::too_many_lines, reason = "plays a whole cast from each seat")]
fn modal_spell_choices_and_stack_text_from_both_seats() {
    use vellum_card::{
        Ability, Amount, CardDef, Effect, Face, FaceIx, Modal, Mode, Players, Types,
        definition::Shape,
    };
    use vellum_engine::card::Purpose;
    use vellum_engine::{
        CardTable, Choice, DecisionKind, Format, GameTable, Observation, Opt, Profile, Replay,
        Scratch, Seat, State, Step, apply, next,
    };
    use vellum_protocol::prompt::{ButtonId, ModeOption, ModeSelection, ShapeBody};

    use super::{DecisionId, Moment, ObjectId, Status, StopsSetting, player_view};

    const MODES: &[Mode] = &[
        Mode::new(
            &Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(1),
            },
            &[],
        ),
        Mode::new(
            &Effect::Draw {
                player: Players::You,
                count: Amount::Fixed(1),
            },
            &[],
        ),
    ];
    static SPELL: CardDef = CardDef {
        name: "Test Modal Spell",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::INSTANT,
            abilities: &[Ability::modal(&Modal {
                tiered: false,
                choose: 3,
                repeat: true,
                modes: MODES,
                extra: None,
                spree: false,
            })],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static TABLE: CardTable = CardTable::new(&[&SPELL]);
    const DECK: &[(u8, &str)] = &[(40, SPELL.name)];

    assert_eq!(
        vellum_card::render::render_face(&SPELL, FaceIx::FRONT),
        "Choose three. You may choose the same mode more than once.\n• You gain 1 life.\n• Draw a card."
    );
    let table = GameTable::new(Format::CONSTRUCTED, &TABLE, [DECK, DECK]).unwrap();
    for caster in [Seat::P0, Seat::P1] {
        let mut state: State = State::new(&table, 7, Profile::EXACT).unwrap();
        let mut scratch = Scratch::new();
        loop {
            let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
                panic!("the game ended in its opening");
            };
            if d.kind == DecisionKind::Priority {
                break;
            }
            apply(&mut state, &table, &mut scratch, &mut Replay, Choice(0));
        }
        state.give_priority(caster);
        let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
            panic!("the caster has priority");
        };
        let i = (0..d.len())
            .map(|i| Choice(u16::try_from(i).unwrap()))
            .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { .. })))
            .expect("a cast option");
        apply(&mut state, &table, &mut scratch, &mut Replay, i);
        let spell = state.stack().last().unwrap().spell().unwrap().slot;
        let id = ObjectId::of(spell);
        for (picked, remaining, mode) in [([0, 0], 3, 1), ([0, 1], 2, 0), ([1, 1], 1, 1)] {
            let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
                panic!("the spell asks which mode to use");
            };
            assert_eq!((d.player, d.kind), (caster, DecisionKind::Mode));
            let acting = player_view(
                &table,
                Observation::new(&state, caster),
                Moment::Deciding(
                    DecisionId {
                        session: vellum_protocol::SessionId(1),
                        seq: 1,
                    },
                    &d,
                    None,
                ),
                StopsSetting::default(),
                &[],
            );
            let Status::Deciding { decision } = &acting.status else {
                panic!("the caster sees a decision");
            };
            assert_eq!(decision.prompt.purpose, Purpose::Modes);
            assert_eq!(english(&decision.prompt.title), "Choose 3");
            assert_eq!(
                english(&decision.prompt.subtitle),
                format!(
                    "You may choose the same option more than once, {remaining} options remaining"
                )
            );
            assert_eq!(decision.candidates[1].label, "Draw a card.");
            let prompt = crate::prompt::Held::opening(&acting, &state, &table, Some(&d)).unwrap();
            assert!(prompt.view().buttons.iter().any(|button| {
                button.id == ButtonId::Confirm
                    && english(&button.label) == "Done"
                    && !button.enabled
            }));
            assert_eq!(
                prompt.view().body,
                ShapeBody::Mode {
                    about: vec![id],
                    selection: Some(ModeSelection {
                        remaining,
                        repeat: true,
                        picked: picked.to_vec(),
                        options: ["You gain 1 life.", "Draw a card."]
                            .into_iter()
                            .enumerate()
                            .map(|(index, label)| ModeOption {
                                label: Msg::literal(label),
                                candidate: Some(u16::try_from(index).unwrap()),
                                additional_cost: None,
                            })
                            .collect(),
                        spree: None,
                    }),
                    displays: Vec::new(),
                }
            );
            let watching = player_view(
                &table,
                Observation::new(&state, state.next_player(caster)),
                Moment::Thinking {
                    resolving: None,
                    decision: Some(&d),
                },
                StopsSetting::default(),
                &[],
            );
            assert_eq!(watching.status, Status::Thinking);
            apply(&mut state, &table, &mut scratch, &mut Replay, Choice(mode));
        }
        for viewer in [caster, state.next_player(caster)] {
            let view = player_view(
                &table,
                Observation::new(&state, viewer),
                Moment::Playing,
                StopsSetting::default(),
                &[],
            );
            let row = view
                .objects
                .iter()
                .find(|object| object.slot == id)
                .unwrap();
            assert_eq!(
                row.text.as_deref(),
                Some("You gain 1 life.\nDraw a card.\nDraw a card.")
            );
        }
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "drives both mode prompts end to end")]
fn optional_extra_mode_enables_done_button_and_submits_pass() {
    use vellum_card::ExtraModes;
    use vellum_card::definition::Shape;
    use vellum_engine::card::{
        Ability, Amount, CardDef, Comparison, Condition, Effect, Face, Modal, Mode, Players,
        Purpose, Types,
    };
    use vellum_engine::{
        CardTable, Choice, DecisionKind, Format, GameTable, Observation, Opt, Profile, Replay,
        Scratch, Seat, State, Step, apply, next,
    };
    use vellum_messages::Msg;
    use vellum_protocol::prompt::{ButtonId, Click, ModeOption, ModeSelection, ShapeBody};

    use super::{DecisionId, Moment, ObjectId, Status, StopsSetting, player_view};

    const MODES: &[Mode] = &[
        Mode::new(
            &Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(1),
            },
            &[],
        ),
        Mode::new(
            &Effect::Draw {
                player: Players::You,
                count: Amount::Fixed(1),
            },
            &[],
        ),
    ];
    const ALWAYS: Condition =
        Condition::Compare(Amount::Fixed(1), Comparison::AtLeast, Amount::Fixed(1));
    static SPELL: CardDef = CardDef {
        name: "Test Optional Modal Spell",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::INSTANT,
            abilities: &[Ability::modal(&Modal {
                tiered: false,
                choose: 1,
                repeat: false,
                modes: MODES,
                extra: Some(&ExtraModes {
                    condition: ALWAYS,
                    max: 2,
                    optional: true,
                }),
                spree: false,
            })],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static TABLE: CardTable = CardTable::new(&[&SPELL]);
    const DECK: &[(u8, &str)] = &[(40, SPELL.name)];

    let table = GameTable::new(Format::CONSTRUCTED, &TABLE, [DECK, DECK]).unwrap();
    let mut state: State = State::new(&table, 7, Profile::EXACT).unwrap();
    let mut scratch = Scratch::new();
    loop {
        let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
            panic!("the game ended in its opening");
        };
        if d.kind == DecisionKind::Priority {
            break;
        }
        apply(&mut state, &table, &mut scratch, &mut Replay, Choice(0));
    }
    state.give_priority(Seat::P0);
    let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        panic!("the caster has priority");
    };
    let cast = (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap()))
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { .. })))
        .expect("a cast option");
    apply(&mut state, &table, &mut scratch, &mut Replay, cast);
    let spell = state.stack().last().unwrap().spell().unwrap().slot;
    let id = ObjectId::of(spell);

    // The first mode must be chosen before the player can stop.
    let Step::Decide(first) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        panic!("first mode decision");
    };
    assert_eq!(first.kind, DecisionKind::Mode);
    let first_view = player_view(
        &table,
        Observation::new(&state, Seat::P0),
        Moment::Deciding(
            DecisionId {
                session: vellum_protocol::SessionId(1),
                seq: 1,
            },
            &first,
            None,
        ),
        StopsSetting::default(),
        &[],
    );
    let first_prompt =
        crate::prompt::Held::opening(&first_view, &state, &table, Some(&first)).unwrap();
    assert!(
        !first_prompt
            .view()
            .buttons
            .iter()
            .any(|button| button.id == ButtonId::Confirm)
    );
    apply(&mut state, &table, &mut scratch, &mut Replay, Choice(0));

    // Second mode pick: Opt::Pass is offered, so Done is enabled and clicking it submits Pass.
    let Step::Decide(second) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        panic!("second mode decision");
    };
    assert_eq!(second.kind, DecisionKind::Mode);
    let pass_index = (0..second.len())
        .find(|&i| second.candidates.option(Choice(u16::try_from(i).unwrap())) == Some(Opt::Pass))
        .expect("Opt::Pass offered after minimum pick");
    let second_view = player_view(
        &table,
        Observation::new(&state, Seat::P0),
        Moment::Deciding(
            DecisionId {
                session: vellum_protocol::SessionId(1),
                seq: 2,
            },
            &second,
            None,
        ),
        StopsSetting::default(),
        &[],
    );
    let Status::Deciding { decision } = &second_view.status else {
        panic!("the caster sees a decision");
    };
    assert_eq!(decision.prompt.purpose, Purpose::Modes);
    assert_eq!(english(&decision.prompt.title), "Choose 2");
    assert_eq!(english(&decision.prompt.subtitle), "1 options remaining");
    let mut second_prompt =
        crate::prompt::Held::opening(&second_view, &state, &table, Some(&second)).unwrap();
    assert!(second_prompt.view().buttons.iter().any(|button| {
        button.id == ButtonId::Confirm && english(&button.label) == "Done" && button.enabled
    }));
    assert_eq!(
        second_prompt.view().body,
        ShapeBody::Mode {
            about: vec![id],
            selection: Some(ModeSelection {
                remaining: 1,
                repeat: false,
                picked: vec![1, 0],
                options: vec![
                    ModeOption {
                        label: Msg::literal("You gain 1 life."),
                        candidate: None,
                        additional_cost: None,
                    },
                    ModeOption {
                        label: Msg::literal("Draw a card."),
                        candidate: Some(0),
                        additional_cost: None,
                    },
                ],
                spree: None,
            }),
            displays: Vec::new(),
        }
    );
    let clicked = second_prompt.click(
        &state,
        &table,
        Some(&second),
        Click::Button {
            button: ButtonId::Confirm,
        },
    );
    let crate::prompt::Clicked::Answers(mut run) = clicked else {
        panic!("clicking enabled Done should answer the mode decision");
    };
    let expected = Choice(u16::try_from(pass_index).unwrap());
    assert_eq!(run.answer(&state, &second), Some(expected));
}

fn game_at_surveil() -> (
    vellum_engine::GameTable,
    vellum_engine::State,
    vellum_engine::Scratch,
    vellum_engine::Decision,
) {
    use vellum_card::definition::Shape;
    use vellum_card::effect::build::{surveil, you};
    use vellum_engine::card::{Ability, CardDef, Face, Purpose, Types};
    use vellum_engine::{
        CardTable, Choice, Decklist, Format, GameTable, Opt, Profile, Replay, Scratch, State, Step,
        apply, next,
    };

    static SPELL: CardDef = CardDef {
        name: "Test Surveil",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::SORCERY,
            abilities: &[Ability::spell().effect(&surveil(you(), 2))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static LAND: CardDef = CardDef {
        name: "Test Surveil Land",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::LAND,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable = CardTable::new(&[&SPELL, &LAND]);
    const DECK: &Decklist = &[(20, "Test Surveil"), (20, "Test Surveil Land")];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut state = State::new(&table, 5, Profile::EXACT).unwrap();
    let mut scratch = Scratch::recording();
    let mut cast = false;
    let decision = loop {
        let Step::Decide(d) = next(&mut state, &table, &mut scratch, &mut Replay) else {
            panic!("the game ended before surveil");
        };
        if d.prompt.purpose == Purpose::Surveil {
            break d;
        }
        let choose = (0..u16::try_from(d.len()).unwrap())
            .map(Choice)
            .find(|&c| !cast && matches!(d.candidates.option(c), Some(Opt::Cast { .. })));
        cast |= choose.is_some();
        apply(
            &mut state,
            &table,
            &mut scratch,
            &mut Replay,
            choose.unwrap_or(Choice(0)),
        );
    };
    (table, state, scratch, decision)
}

fn assert_surveil_prompt(local: &super::PlayerView, [sent, kept]: [super::ObjectId; 2]) {
    use super::Status;
    use vellum_engine::card::Purpose;

    let Status::Deciding {
        decision: local_decision,
    } = &local.status
    else {
        panic!("surveil did not open a prompt");
    };
    assert_eq!(local_decision.prompt.purpose, Purpose::Surveil);
    assert_eq!(english(&local_decision.prompt.title), "Surveil");
    assert_eq!(
        english(&local_decision.prompt.subtitle),
        "Drag cards to put them on the top of your library or into your graveyard."
    );
    assert_eq!(
        local_decision.prompt.words.piles,
        [
            vellum_messages::Msg::prompt_pile_graveyard(),
            vellum_messages::Msg::prompt_pile_library()
        ]
    );
    assert_eq!(english(&local_decision.prompt.words.confirm), "Done");
    assert!(
        local
            .objects
            .iter()
            .filter(|card| [sent, kept].contains(&card.slot))
            .all(|card| card.name.is_some())
    );
}

fn assert_surveil_flight(
    script: &crate::script::Script,
    sent_id: super::ObjectId,
    kept_id: super::ObjectId,
) {
    use super::ZoneName;
    use crate::script::{Act, Notice};

    assert!(!script.beats.iter().flatten().any(|step| {
        step.act
            .object()
            .is_some_and(|card| card.slot == kept_id && card.name.is_some())
    }));
    assert!(script.beats.iter().flatten().any(|step| matches!(
        &step.act, Act::Fly { object, from: ZoneName::Library, .. }
            if object.slot == sent_id && object.zone == ZoneName::Graveyard && object.name.is_some()
    )));
    // Arena shows the opponent's surveil with no result pill.
    assert!(!script.beats.iter().flatten().any(|step| matches!(
        step.act,
        Act::Announce {
            notice: Notice::Surveil { .. }
        }
    )));
}

#[test]
fn surveil_shows_kept_cards_only_to_the_looking_seat() {
    use super::{
        CardHandling, DecisionId, Moment, ObjectId, SessionId, Side, StopsSetting, ZoneName,
        player_view,
    };
    use crate::script::{Act, Heard, Screen, Span};
    use vellum_engine::SlotId;
    use vellum_engine::card::Purpose;
    use vellum_engine::{Choice, Observation, Opt, Replay, State, Step, apply, next, view};

    let (table, mut state, mut scratch, decision) = game_at_surveil();
    let player = decision.player;
    let opponent = state.next_player(decision.decider);
    let shown = view(&state, &table, &mut scratch);
    let top: Vec<_> = shown.library_cards_from_top(player).take(2).collect();
    let [sent, kept] = [top[0], top[1]].map(|slot| ObjectId(slot.num()));
    let make_view =
        |state: &State, seat, moment: Moment<'_>, events: &[vellum_engine::event::Event]| {
            player_view(
                &table,
                Observation::new(state, seat),
                moment,
                StopsSetting::default(),
                events,
            )
        };
    let local = make_view(
        shown,
        player,
        Moment::Deciding(
            DecisionId {
                session: SessionId(1),
                seq: 1,
            },
            &decision,
            None,
        ),
        &[],
    );
    assert_surveil_prompt(&local, [sent, kept]);
    let mut screen = Screen::default();
    screen.script(
        &make_view(&state, opponent, Moment::Playing, &[]),
        &Heard::default(),
    );
    let watching = make_view(
        shown,
        opponent,
        Moment::Thinking {
            resolving: None,
            decision: Some(&decision),
        },
        &[],
    );
    let handling = CardHandling::Library {
        side: Side::OPPONENT,
        count: Some(2),
        scry: Some(true),
    };
    assert_eq!(watching.handling, Some(handling));
    assert!(
        watching
            .objects
            .iter()
            .filter(|card| [sent, kept].contains(&card.slot))
            .all(|card| card.name.is_none())
    );
    let script = screen.script(&watching, &Heard::default());
    assert!(script.beats.iter().flatten().any(|step| matches!(
        step.act, Act::Lift { span: Span::Begin, handling: lift } if lift == handling
    )));

    scratch.events.drain();
    // The first non-Done option takes one of the viewed cards.
    let Some(Opt::Object(slot)) = decision.candidates.option(Choice(1)) else {
        panic!("surveil did not offer a viewed card");
    };
    let sent_id = ObjectId(slot.num());
    let kept_id = if sent == sent_id { kept } else { sent };
    apply(&mut state, &table, &mut scratch, &mut Replay, Choice(1));
    let Step::Decide(next_decision) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        panic!("the game ended before the second surveil choice");
    };
    assert_eq!(next_decision.prompt.purpose, Purpose::Surveil);
    apply(&mut state, &table, &mut scratch, &mut Replay, Choice(0));
    assert!(matches!(
        next(&mut state, &table, &mut scratch, &mut Replay),
        Step::Decide(_)
    ));
    let events: Vec<_> = scratch.events.drain().collect();
    let after = make_view(&state, opponent, Moment::Playing, &events);
    assert!(after.objects.iter().any(|card| card.slot == sent_id
        && card.zone == ZoneName::Graveyard
        && card.name.is_some()));
    assert!(
        after.objects.iter().any(|card| card.slot == kept_id
            && card.zone == ZoneName::Library
            && card.name.is_none())
    );
    assert_surveil_flight(&screen.script(&after, &Heard::default()), sent_id, kept_id);
}

#[test]
fn search_result_returns_to_the_library_as_a_card_back_for_both_seats() {
    use super::{Moment, ObjectId, StopsSetting, ZoneName, player_view};
    use crate::script::{Act, Fact, Heard, Screen};
    use vellum_engine::event::{Event, Sink};
    use vellum_engine::{Bitboard, Observation, Seat, SlotId};

    let (table, mut before) = counter_game();
    let player = Seat::P0;
    let old_top = *before.library(player).last().unwrap();
    let picked = Bitboard::single(old_top);
    for viewer in [Seat::P0, Seat::P1] {
        before.look(&mut Sink::off(), viewer, picked);
    }
    let mut after = before;
    let top = after
        .shuffle_library_under(player, picked)
        .unwrap()
        .sole()
        .unwrap();
    let top_id = ObjectId(top.num());
    let events = [
        Event::LibraryShuffled { player },
        Event::LibraryCardPlacedOnTop { player, slot: top },
    ];

    for viewer in [Seat::P0, Seat::P1] {
        let view = |state, events| {
            player_view(
                &table,
                Observation::new(state, viewer),
                Moment::Playing,
                StopsSetting::default(),
                events,
            )
        };
        let mut screen = Screen::default();
        screen.script(&view(&before, &[]), &Heard::default());
        let view = view(&after, &events);
        let top = view
            .objects
            .iter()
            .find(|card| card.slot == top_id)
            .unwrap();
        assert_eq!(top.name.is_some(), viewer == player);

        let script = screen.script(&view, &Heard::default());
        let steps: Vec<_> = script
            .beats
            .iter()
            .flatten()
            .map(|step| &step.act)
            .collect();
        let shuffle = steps
            .iter()
            .position(|act| {
                matches!(
                    act,
                    Act::Set {
                        fact: Fact::ShuffledLibrary { .. }
                    }
                )
            })
            .unwrap();
        let flight = steps.iter().position(|act| matches!(
            act, Act::Fly { from: ZoneName::Library, object, .. }
                if object.zone == ZoneName::Library && object.slot == top_id && object.name.is_none()
        )).unwrap();
        assert!(shuffle < flight);
        assert!(!steps.iter().any(|act| matches!(
            act, Act::Flip { object } if object.slot == top_id
        )));
    }
}

#[test]
fn transformed_flag_marks_only_visible_transformed_battlefield_permanents() {
    use super::{Moment, ObjectId, StopsSetting, player_view};
    use vellum_card::definition::Shape;
    use vellum_engine::card::{CardDef, Face, FaceIx, Types};
    use vellum_engine::{
        CardTable, Decklist, Format, GameTable, Observation, Profile, Seat, SlotId, State, Zone,
    };

    static TDFC: CardDef = CardDef {
        name: "Front Face",
        shape: Shape::Transforming,
        faces: &[
            Face {
                types: Types::CREATURE,
                has_mana_cost: true,
                ..Face::EMPTY
            },
            Face {
                name: "Back Face",
                types: Types::CREATURE,
                has_mana_cost: true,
                ..Face::EMPTY
            },
        ],
        tokens: &[],
    };
    static MDFC: CardDef = CardDef {
        name: "Modal Front",
        shape: Shape::Modal,
        faces: &[
            Face {
                types: Types::CREATURE,
                has_mana_cost: true,
                ..Face::EMPTY
            },
            Face {
                name: "Modal Back",
                types: Types::LAND,
                ..Face::EMPTY
            },
        ],
        tokens: &[],
    };

    static CARDS: CardTable = CardTable::new(&[&TDFC, &MDFC]);
    const TDFC_DECK: &Decklist = &[(40, "Front Face")];
    const MDFC_DECK: &Decklist = &[(40, "Modal Front")];

    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [TDFC_DECK, MDFC_DECK]).unwrap();
    let mut state = State::deal(&table, 1, Profile::EXACT).unwrap();

    let tdfc_hand = state.library(Seat::P0)[0];
    let tdfc_bf = state.library(Seat::P0)[1];
    let mdfc_bf = state.library(Seat::P1)[0];

    state.board().place(tdfc_hand, Zone::Hand).unwrap();
    state.board().place(tdfc_bf, Zone::Battlefield).unwrap();
    state.board().place(mdfc_bf, Zone::Battlefield).unwrap();
    state.board().set_face(mdfc_bf, FaceIx::BACK);
    vellum_engine::rederive(&mut state, &table).unwrap();

    let obj = |state: &State, viewer: Seat, slot: vellum_engine::Slot| {
        let view = player_view(
            &table,
            Observation::new(state, viewer),
            Moment::Playing,
            StopsSetting::default(),
            &[],
        );
        view.objects
            .into_iter()
            .find(|o| o.slot == ObjectId(slot.num()))
            .unwrap()
    };

    // Front face on battlefield, modal back face on battlefield, and card in hand: never transformed.
    for viewer in [Seat::P0, Seat::P1] {
        assert!(!obj(&state, viewer, tdfc_bf).transformed);
        assert!(!obj(&state, viewer, mdfc_bf).transformed);
        assert!(!obj(&state, viewer, tdfc_hand).transformed);
    }

    // Back face of transforming permanent on battlefield: transformed for both seats, with original face.
    state.board().set_face(tdfc_bf, FaceIx::BACK);
    vellum_engine::rederive(&mut state, &table).unwrap();
    for viewer in [Seat::P0, Seat::P1] {
        let back = obj(&state, viewer, tdfc_bf);
        assert!(back.transformed);
        assert_eq!(back.name.as_deref(), Some("Back Face"));
        assert_eq!(back.other_face.as_deref(), Some("Front Face"));
    }

    // Face-down permanent: not transformed for either seat, even its controller.
    state.board().set_face(tdfc_bf, FaceIx::DOWN);
    vellum_engine::rederive(&mut state, &table).unwrap();
    for viewer in [Seat::P0, Seat::P1] {
        assert!(!obj(&state, viewer, tdfc_bf).transformed);
    }
}

#[test]
fn large_damage_and_life_gain_events_are_preserved() {
    use super::{GameEvent, Moment, ObjectId, Side, StopsSetting, TargetRef, player_view};
    use vellum_card::definition::Shape;
    use vellum_engine::card::{CardDef, Face, Types};
    use vellum_engine::{
        CardTable, Decklist, Format, GameTable, Large, Observation, Profile, Seat, SlotId, State,
        Zone,
    };

    static CREATURE: CardDef = CardDef {
        name: "Colossus",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::CREATURE,
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable = CardTable::new(&[&CREATURE]);
    const DECK: &Decklist = &[(40, "Colossus")];

    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut state = State::<Large>::deal(&table, 1, Profile::EXACT).unwrap();
    let source = state.library(Seat::P0)[0];
    state.board().place(source, Zone::Battlefield).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();

    let source_ref = state.object_ref(source);
    let damage = state
        .damage_player(source_ref, Seat::P1, 123_456, false, true)
        .unwrap();
    let gain = state.gain_life(Seat::P0, 123_456).unwrap();

    let view = player_view(
        &table,
        Observation::new(&state, Seat::P0),
        Moment::Playing,
        StopsSetting::default(),
        &[damage, gain],
    );
    assert_eq!(
        view.events,
        vec![
            GameEvent::Damage {
                source: ObjectId(source.num()),
                to: TargetRef::Player {
                    player: Side::OPPONENT,
                },
                amount: 123_456,
                combat: false,
            },
            GameEvent::LifeGain {
                player: Side::YOU,
                amount: 123_456,
            },
        ]
    );
}

#[test]
#[allow(clippy::too_many_lines, reason = "one game's setup and its two views")]
fn a_commander_cast_twice_that_dealt_damage_shows_its_tax_and_damage() {
    use super::{
        CommanderDamage, GameEvent, Moment, ObjectId, Side, StopsSetting, TargetRef, player_view,
    };
    use vellum_engine::card::{CardDef, Face, Supertypes, Types};
    use vellum_engine::{
        CardTable, Decklist, Format, GameTable, Large, Observation, Profile, Seat, SlotId, State,
        Zone,
    };

    static LEADER: CardDef = vellum_card::card(
        "Test Leader",
        &[Face {
            supertypes: Supertypes::LEGENDARY,
            types: Types::CREATURE,
            has_mana_cost: true,
            power: Some(5),
            toughness: Some(5),
            ..Face::EMPTY
        }],
    );
    static FILLER: CardDef = vellum_card::card(
        "Test Filler",
        &[Face {
            types: Types::CREATURE,
            has_mana_cost: true,
            ..Face::EMPTY
        }],
    );
    static CARDS: CardTable = CardTable::new(&[&LEADER, &FILLER]);
    const DECK: &Decklist = &[(40, "Test Filler")];
    const COMMANDERS: &Decklist = &[(1, "Test Leader")];

    let table = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &[DECK, DECK, DECK],
        &[COMMANDERS, COMMANDERS, COMMANDERS],
        &[],
    )
    .unwrap();
    let mut state = State::<Large>::deal(&table, 1, Profile::EXACT).unwrap();
    let commander = |state: &State<Large>, seat| {
        crate::protocol::build::slots_by_id(state.commanders_of(seat))
            .next()
            .unwrap()
    };
    let leader = commander(&state, Seat::P0);
    let other = commander(&state, Seat::P1);

    // P1's commander is untouched; P0's has been cast twice and hit the third seat for 5.
    state.count_commander_cast(leader);
    state.count_commander_cast(leader);
    state.board().place(leader, Zone::Battlefield).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    state.add_commander_damage(Seat::P2, leader, 5);
    let hit = state
        .damage_player(state.object_ref(leader), Seat::P2, 5, true, true)
        .unwrap();

    let view = player_view(
        &table,
        Observation::new(&state, Seat::P0),
        Moment::Playing,
        StopsSetting::default(),
        &[hit],
    );
    let you = view.players.at(Side::YOU);
    assert_eq!(
        you.command,
        Vec::<ObjectId>::new(),
        "cast, so no longer there"
    );
    let next = view.players.at(Side::OPPONENT);
    assert_eq!(next.command, vec![ObjectId(other.num())]);
    assert_eq!(next.commander_tax, vec![0]);
    let third = view.players.at(Side::new(2));
    assert_eq!(
        third.commander_damage,
        vec![CommanderDamage {
            from: ObjectId(leader.num()),
            amount: 5
        }]
    );
    assert!(you.commander_damage.is_empty());
    assert_eq!(
        view.events.last(),
        Some(&GameEvent::CommanderDamage {
            player: Side::new(2),
            from: ObjectId(leader.num()),
            amount: 5,
        })
    );
    assert!(matches!(
        view.events[0],
        GameEvent::Damage {
            to: TargetRef::Player { .. },
            combat: true,
            ..
        }
    ));
    // A second cast puts it back in the command zone first: the tax is then four.
    state.board().place(leader, Zone::Command).unwrap();
    let view = player_view(
        &table,
        Observation::new(&state, Seat::P0),
        Moment::Playing,
        StopsSetting::default(),
        &[],
    );
    let you = view.players.at(Side::YOU);
    assert_eq!(you.command, vec![ObjectId(leader.num())]);
    assert_eq!(you.commander_tax, vec![4]);
}

/// `message` in English.
fn english(message: &vellum_messages::Msg) -> String {
    vellum_words::Words::english().format(message)
}
