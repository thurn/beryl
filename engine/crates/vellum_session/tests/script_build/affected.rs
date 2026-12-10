//! Affected permanents from resolving effects, as both seats see their scripts.

use vellum_card::definition::Shape;
use vellum_card::prelude::{
    Ability, CardDef, Duration, Face, Filter, ManaCost, Modification, Purpose, Types, creature,
    modify, permanents, permanents_controlled_by, scry, sequence, you,
};
use vellum_cards::names::{
    BATTLEWISE_VALOR, CHARGE, GLORIOUS_ANTHEM, PLAINS, SWAMP, THE_ELDEST_REBORN,
};
use vellum_cards::{CARDS, props::Prop};
use vellum_engine::{CardTable, Seat};
use vellum_scenario::prelude::{ME, P0, P1, Resolve, Scenario, TurnStep, advance_to};
use vellum_session::protocol::{
    Candidate, DecisionView, GameEvent, ObjectId, PlayerView, Side, Why, ZoneName,
};
use vellum_session::script::{Act, AffectTone, Script, Step, Subject};
use vellum_session::{CandidateIndex, Game, Prepared, SessionId, Status, StopsSetting};

use crate::common;
use crate::play::Casts;

fn object(slot: ObjectId) -> Subject {
    Subject::Object { slot }
}

fn script(view: &PlayerView) -> &Script {
    view.script.as_ref().expect("a view's script")
}

fn affects(script: &Script) -> impl Iterator<Item = (usize, &Step)> {
    script.beats.iter().enumerate().flat_map(|(beat, steps)| {
        steps
            .iter()
            .filter(|step| matches!(step.act, Act::Affect { .. }))
            .map(move |step| (beat, step))
    })
}

#[test]
fn charge_marks_only_its_creatures_in_one_beat_and_never_on_expiry() {
    const GROUP: Scenario = Scenario::new("Charge resolves and expires")
        .hand(P0, &[CHARGE])
        .battlefield(P0, &[PLAINS, Prop::Vanilla, Prop::Flier])
        .battlefield(P1, &[Prop::Vanilla])
        .actions(&[
            ME.casts(CHARGE),
            Resolve,
            ME.pt(Prop::Vanilla, 3, 2),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(2, TurnStep::PrecombatMain),
            ME.pt(Prop::Vanilla, 2, 1),
        ]);
    let views = common::views(&GROUP, |_, _, _| {});
    for (seat, own) in [(0, Side::YOU), (1, Side::OPPONENT)] {
        let marked: Vec<_> = views
            .iter()
            .filter(|views| affects(script(&views[seat])).next().is_some())
            .map(|views| &views[seat])
            .collect();
        let [view] = marked.as_slice() else {
            panic!("only the resolving spell marks permanents");
        };
        let spell = view
            .objects
            .iter()
            .find(|card| card.name.as_deref() == Some(CHARGE))
            .unwrap();
        let steps: Vec<_> = affects(script(view)).collect();
        let [(beat, first), (same_beat, second)] = steps.as_slice() else {
            panic!("the cue marks two creatures: {}", script(view));
        };
        assert_eq!(beat, same_beat);
        assert_ne!(first.act, second.act);
        let mut subjects = Vec::new();
        for step in [first, second] {
            let Act::Affect {
                subject: Subject::Object { slot },
                tone: AffectTone::Helpful,
            } = step.act
            else {
                panic!("expected a helpful permanent cue: {step:?}");
            };
            assert_eq!(step.cause, Some(object(spell.slot)));
            subjects.push(slot);
        }
        let creatures: Vec<_> = view
            .battlefield
            .iter()
            .copied()
            .filter(|slot| {
                view.objects
                    .iter()
                    .any(|card| card.slot == *slot && card.pt.is_some() && card.controller == own)
            })
            .collect();
        assert_eq!(subjects, creatures);
        let wire = serde_json::to_value(script(view)).unwrap();
        assert_eq!(
            serde_json::from_value::<Script>(wire).unwrap(),
            *script(view)
        );
    }
}

#[test]
fn static_and_targeted_stat_changes_have_no_affect_cue() {
    const ANTHEM: Scenario = Scenario::new("Anthem raises power and toughness when it enters")
        .hand(P0, &[GLORIOUS_ANTHEM])
        .battlefield(P0, &[PLAINS, PLAINS, PLAINS, Prop::Vanilla])
        .actions(&[
            ME.casts(GLORIOUS_ANTHEM),
            Resolve,
            ME.pt(Prop::Vanilla, 3, 2),
        ]);
    const VALOR: Scenario = Scenario::new("Battlewise Valor targets one of two creatures")
        .hand(P0, &[BATTLEWISE_VALOR])
        .battlefield(P0, &[PLAINS, PLAINS, Prop::Vanilla])
        .battlefield(P1, &[Prop::Flier])
        .actions(&[
            ME.casts(BATTLEWISE_VALOR),
            ME.targets(Prop::Vanilla),
            Resolve,
            ME.done_picking(),
            ME.pt(Prop::Vanilla, 4, 3),
        ]);
    for scenario in [&ANTHEM, &VALOR] {
        for views in common::views(scenario, |_, _, _| {}) {
            for view in views {
                assert!(affects(script(&view)).next().is_none(), "{}", scenario.name);
            }
        }
    }
}

fn prepared(cards: &'static CardTable, scenario: &Scenario, human: Seat) -> Game {
    let (table, state) = vellum_scenario::position(cards, scenario).unwrap();
    Game::prepared(
        Prepared {
            table,
            state,
            human,
            agents: Prepared::across(human, Box::new(Casts)),
            stand_in: Box::new(Casts),
            hand_over: None,
            scripted: false,
            stops: StopsSetting::SMART,
        },
        SessionId(1),
    )
}

fn answer(game: &mut Game, decision: &DecisionView, candidate: &Candidate) {
    let index = decision
        .candidates
        .iter()
        .position(|c| &c.option == candidate)
        .unwrap_or_else(|| panic!("{candidate:?} is absent from {decision:?}"));
    let index = CandidateIndex(u16::try_from(index).unwrap());
    game.choose(game.answer(decision.id, index).unwrap());
}

#[test]
fn the_eldest_reborn_marks_the_chosen_permanent_before_sacrificing_it() {
    for manual in [false, true] {
        let saga = Scenario::new("The first chapter chooses what to sacrifice")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[THE_ELDEST_REBORN])
            .battlefield(P0, &[SWAMP; 5])
            .battlefield(
                P1,
                if manual {
                    &[Prop::Vanilla, Prop::Flier]
                } else {
                    &[Prop::Flier]
                },
            );
        let mut game = prepared(&CARDS, &saga, Seat::P1);
        let start = game.next_view().expect("the first priority");
        let chosen = start
            .objects
            .iter()
            .find(|card| card.name.as_deref() == Some(Prop::Flier))
            .unwrap()
            .slot;
        let mut views = vec![[start, game.opponent_view()]];
        let mut asked = 0;
        while let Some([view, _]) = views.last() {
            if view
                .objects
                .iter()
                .any(|card| card.slot == chosen && card.zone == ZoneName::Graveyard)
            {
                break;
            }
            assert_eq!(view.turn.number, 1, "the first chapter has resolved");
            if let Status::Deciding { decision } = &view.status {
                let option = if decision.prompt.is(Purpose::Choose) {
                    asked += 1;
                    Candidate::Object { slot: chosen }
                } else {
                    Candidate::Pass
                };
                answer(&mut game, decision, &option);
            }
            let next = game.next_view().expect("the game plays to the sacrifice");
            views.push([next, game.opponent_view()]);
        }
        assert_eq!(asked, usize::from(manual));
        for (seat, controller, source_controller) in [
            (0, Side::YOU, Side::OPPONENT),
            (1, Side::OPPONENT, Side::YOU),
        ] {
            let events: Vec<_> = views
                .iter()
                .flat_map(|views| views[seat].events.iter())
                .filter(|event| matches!(event, GameEvent::PermanentAffected { .. }))
                .collect();
            assert_eq!(
                events,
                [&GameEvent::PermanentAffected {
                    slot: chosen,
                    controller,
                    source_controller,
                    impact: None,
                }]
            );
            let steps: Vec<_> = views
                .iter()
                .flat_map(|views| script(&views[seat]).beats.iter().flatten())
                .collect();
            let (at, cue) = steps
                .iter()
                .enumerate()
                .find(|(_, step)| matches!(step.act, Act::Affect { .. }))
                .unwrap();
            assert_eq!(
                cue.act,
                Act::Affect {
                    subject: object(chosen),
                    tone: AffectTone::Harmful,
                }
            );
            let sacrifice = steps[at + 1..]
                .iter()
                .find(|step| {
                    matches!(step.act, Act::Vanish {
                        subject, from: ZoneName::Battlefield, why: Why::Sacrifice, ..
                    } if subject == object(chosen))
                })
                .expect("the cue plays before the permanent leaves");
            assert!(matches!(cue.cause, Some(Subject::Ability { .. })));
            assert_eq!(cue.cause, sacrifice.cause);
        }
    }
}

// No implemented group modifier also pauses for a choice. Scry makes the session replay
// the stat changes when the choice is answered.
const SPELL_NAME: &str = "Modify Then Scry";
static MODIFY_THEN_SCRY: CardDef = CardDef {
    name: SPELL_NAME,
    shape: Shape::Single,
    faces: &[Face {
        cost: ManaCost::NONE,
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&sequence(&[
            modify(
                permanents(Filter::Any),
                &[Modification::ModifyPt(-1, 0)],
                Duration::EndOfTurn,
            ),
            modify(
                permanents_controlled_by(&you(), creature()),
                &[Modification::ModifyPt(-1, 1)],
                Duration::EndOfTurn,
            ),
            scry(you(), 1),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

#[test]
fn resuming_a_paused_resolution_does_not_repeat_its_cues() {
    static SPELLS: &[&CardDef] = &[&MODIFY_THEN_SCRY];
    let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, SPELLS)));
    let scenario = Scenario::new("Group effects before a pause")
        .at(1, P0, TurnStep::PrecombatMain)
        .hand(P0, &[SPELL_NAME])
        .battlefield(P0, &[PLAINS, Prop::Vanilla])
        .battlefield(P1, &[Prop::Flier])
        .library(P0, &[PLAINS; 2]);
    let mut game = prepared(cards, &scenario, Seat::P0);
    let mut saw_scry = false;
    let mut finished = false;
    while let Some(view) = game.next_view() {
        let other = game.opponent_view();
        let decision = match &view.status {
            Status::Deciding { decision } => Some(decision),
            _ => None,
        };
        if let Some(decision) = decision.filter(|d| d.prompt.is(Purpose::Scry)) {
            assert!(!saw_scry);
            saw_scry = true;
            for view in [&view, &other] {
                let slot = |name| {
                    view.objects
                        .iter()
                        .find(|card| card.name.as_deref() == Some(name))
                        .unwrap()
                        .slot
                };
                let marked: Vec<_> = affects(script(view)).collect();
                let [(first_beat, own), (same_beat, theirs), (later_beat, mixed)] =
                    marked.as_slice()
                else {
                    panic!(
                        "two harmful cues followed by a mixed change: {}",
                        script(view)
                    );
                };
                assert_eq!(first_beat, same_beat);
                assert!(first_beat < later_beat);
                for (step, name, tone) in [
                    (own, Prop::Vanilla, AffectTone::Harmful),
                    (theirs, Prop::Flier, AffectTone::Harmful),
                    (mixed, Prop::Vanilla, AffectTone::Helpful),
                ] {
                    assert_eq!(
                        step.act,
                        Act::Affect {
                            subject: object(slot(name)),
                            tone,
                        }
                    );
                    assert_eq!(step.cause, Some(object(slot(SPELL_NAME))));
                }
            }
            answer(&mut game, decision, &Candidate::Done);
        } else {
            assert!(affects(script(&view)).next().is_none());
            assert!(affects(script(&other)).next().is_none());
            if saw_scry {
                finished = view.objects.iter().any(|card| {
                    card.name.as_deref() == Some(SPELL_NAME) && card.zone == ZoneName::Graveyard
                });
                if finished {
                    break;
                }
            }
            assert_eq!(view.turn.number, 1, "the spell has resolved");
            if let Some(decision) = decision {
                let candidate = decision
                    .candidates
                    .iter()
                    .find(|c| matches!(c.option, Candidate::Cast { .. }))
                    .map_or(&Candidate::Pass, |cast| &cast.option);
                answer(&mut game, decision, candidate);
            }
        }
    }
    assert!(finished, "the spell resolved after the scry");
}
