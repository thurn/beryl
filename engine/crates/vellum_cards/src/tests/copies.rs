//! A permanent that becomes a copy of a legendary permanent its controller already has meets
//! the legend rule ([CR 704.5j]): "If two or more legendary permanents with the same name are
//! controlled by the same player, that player chooses one of them, and the rest are put into
//! their owners' graveyards." Thespian's Stage that becomes a copy of its controller's Dark
//! Depths may be the one kept, and it has no ice counters, since it became a copy without
//! entering.
//!
//! The two are both named Dark Depths, and a scenario picks a permanent by name, so no
//! scenario can say which is kept: this test answers the legend rule with the Stage itself.
//!
//! [CR 704.5j]: https://yawgatog.com/resources/magic-rules/#R7045j

use vellum_card::FaceIx;
use vellum_engine::state::CounterKind;
use vellum_engine::{
    Choice, DecisionKind, GameTable, Opt, Replay, Scratch, Seat, Slot, State, Step, TurnStep, Zone,
    ZoneKey, apply, next,
};
use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::advance_to;

use crate::{CARDS, names};

const STAGE: &str = "Thespian's Stage";
const DEPTHS: &str = "Dark Depths";

#[test]
fn a_power_toughness_copy_exception_omits_the_defining_ability_from_later_copies() {
    let scenario = super::fixtures::GARGANTUAN_COPIES_TARMOGOYF;
    let (table, _) = vellum_scenario::position(&CARDS, scenario).unwrap();
    let mut last = None;
    vellum_scenario::watch(&CARDS, scenario, |state, _| last = Some(*state))
        .unwrap_or_else(|error| panic!("{error}"));
    let state = last.unwrap();
    for (card, base_pt, pt, abilities) in [
        (names::TARMOGOYF, (0, 1), (2, 3), 1),
        (names::QUICKSILVER_GARGANTUAN, (7, 7), (7, 7), 0),
        (names::GLASSPOOL_MIMIC, (7, 7), (7, 7), 0),
    ] {
        let slot = state
            .battlefield()
            .iter()
            .copied()
            .find(|&slot| state.definition_name(&table, slot) == card)
            .unwrap();
        assert_eq!(state.name(&table, slot), names::TARMOGOYF);
        let values = state.copiable(slot);
        assert_eq!((values.power(&table), values.toughness(&table)), base_pt);
        assert_eq!(
            (state.power(&table, slot), state.toughness(&table, slot)),
            pt
        );
        assert_eq!(state.abilities(&table, slot).count(), abilities);
        assert_eq!(
            state.has_ability(slot, vellum_card::AbilityIx::new(0)),
            abilities > 0
        );
    }
}

/// Under [CR 712.6d], "If a permanent is copying the back face of a nonmodal double-faced
/// permanent (even if the object representing that copy is itself a double-faced permanent),
/// the mana value of that permanent is 0."
///
/// [CR 712.6d]: https://yawgatog.com/resources/magic-rules/#R7126d
#[test]
fn a_card_copying_a_transformed_back_face_has_mana_value_zero() {
    const JACE: &str = names::JACE_VRYNS_PRODIGY;
    const GEMRAZER: &str = names::GEMRAZER;
    const SCENARIO: Scenario = Scenario::new("a nontoken copy of Jace, Telepath Unbound")
        .permanents(P0, &[Permanent::new(JACE).transformed()])
        .battlefield(P1, &[JACE])
        .hand(P0, &[GEMRAZER])
        .hand(P1, &[GEMRAZER]);
    let (table, mut state) = vellum_scenario::position(&CARDS, &SCENARIO).unwrap();
    let [original, copy] = [Seat::P0, Seat::P1].map(|seat| {
        state
            .battlefield()
            .iter()
            .copied()
            .find(|&slot| state.object(slot).owner() == Some(seat))
            .unwrap()
    });
    let source = state.card_behind(copy).unwrap();
    state
        .become_copy(
            &table,
            source,
            state.permanent_at(copy).unwrap(),
            state.copiable(original),
        )
        .unwrap();
    assert_eq!(
        [original, copy].map(|slot| state.mana_value(&table, slot)),
        [2, 0]
    );

    // A merge under either permanent keeps the origin of its top face.
    let mut scratch = Scratch::new();
    for (seat, permanent, mana_value) in [(P0, original, 2), (P1, copy, 0)] {
        let component = Slot::all()
            .find(|&slot| state.zone(ZoneKey::Of(seat, Zone::Hand)).contains(slot))
            .unwrap();
        state.board().place(component, Zone::Stack).unwrap();
        state
            .merge(
                &mut scratch.events,
                state.spell(state.object_ref(component)).unwrap(),
                FaceIx::FRONT,
                state.permanent_at(permanent).unwrap(),
                false,
            )
            .unwrap();
        assert_eq!(state.mana_value(&table, permanent), mana_value);
    }

    // Copying the merged original still copies its back face.
    state
        .become_copy(
            &table,
            source,
            state.permanent_at(copy).unwrap(),
            state.copiable(original),
        )
        .unwrap();
    assert_eq!(state.mana_value(&table, copy), 0);
}

/// P0's Thespian's Stage becomes a copy of P0's Dark Depths, which has its ten ice counters.
/// The scenario stops as the legend rule asks which to keep.
const STAGED: Scenario = Scenario::new("Thespian's Stage copies its controller's Dark Depths")
    .interaction(&[DEPTHS])
    .battlefield(P0, &[STAGE, names::ISLAND, names::ISLAND])
    .permanents(P0, &[Permanent::new(DEPTHS).counters(CounterKind::Ice, 10)])
    .actions(&[
        Action::activate(P0, STAGE, 1),
        Action::answer(P0, DecisionKind::Target, Pick::Card { card: DEPTHS }),
        Action::Resolve,
        Action::answer(P0, DecisionKind::ChooseObject, Pick::Card { card: DEPTHS }),
    ]);

/// The names of the cards `owner` has in `zone`, by the card each really is.
fn names_in(t: &GameTable, s: &State, owner: Seat, zone: Zone) -> Vec<&'static str> {
    let mut names: Vec<_> = (vellum_engine::Slot::all()
        .filter(|&slot| (s.zone(ZoneKey::Of(owner, zone))).contains(slot)))
    .map(|slot| s.definition_name(t, slot))
    .collect();
    names.sort_unstable();
    names
}

#[test]
fn the_stage_that_copies_dark_depths_may_be_kept_and_makes_marit_lage() {
    let (t, _) = vellum_scenario::position(&CARDS, &STAGED).unwrap_or_else(|e| panic!("{e}"));
    let mut states = Vec::new();
    vellum_scenario::visit(&CARDS, &STAGED, |_, s, _| states.push(*s))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut s = states.pop().expect("the scenario has actions");
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!((d.kind, d.len()), (DecisionKind::ChooseObject, 2));
    let stage: Slot = (s.battlefield().iter().copied())
        .find(|&slot| s.definition_name(&t, slot) == STAGE)
        .expect("the Stage is on the battlefield");
    assert_eq!(
        s.name(&t, stage),
        DEPTHS,
        "the Stage is a copy of Dark Depths"
    );
    assert_eq!(
        s.counters_of(stage, CounterKind::Ice),
        0,
        "a copy has no counters"
    );
    let keep = (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| d.candidates.object(c) == Some(stage))
        .expect("the Stage is a candidate");
    apply(&mut s, &t, &mut x, &mut Replay, keep);
    // Until the stack is empty, the kept copy's state trigger goes on it and resolves.
    for _ in 0..8 {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        if s.stack().is_empty() && s.triggers().is_empty() {
            break;
        }
        // Putting the one trigger on the stack has one answer; at priority, each passes.
        let answer = (0..d.len())
            .map(|i| Choice(i as u16))
            .find(|&c| {
                d.kind != DecisionKind::Priority || d.candidates.option(c) == Some(Opt::Pass)
            })
            .expect("an answer");
        apply(&mut s, &t, &mut x, &mut Replay, answer);
    }
    assert!(s.stack().is_empty());
    assert_eq!(
        names_in(&t, &s, P0, Zone::Graveyard),
        [DEPTHS, STAGE],
        "the original by the legend rule, and the Stage, sacrificed as itself"
    );
    let battlefield: Vec<_> = (s.battlefield().iter())
        .filter(|&&slot| s.controller(slot) == P0)
        .map(|&slot| s.name(&t, slot))
        .collect();
    assert!(battlefield.contains(&"Marit Lage"), "{battlefield:?}");
}

/// Thespian's Stage that becomes a copy of itself takes its own copiable values, which already
/// carry its copy exception, "except it has this ability", and makes the copy with that
/// exception again. The ability it gives is an activated ability, and a second instance of
/// one lets its controller do nothing a single instance doesn't ([CR 113.2c]): "If an object
/// has multiple instances of the same ability, each instance functions independently." So
/// the values keep the exception once, however often the Stage copies itself, and the game
/// stays in the `Small` layout, whose list of copy exceptions is short.
///
/// [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
#[test]
fn a_stage_that_copies_itself_ten_times_keeps_one_copy_exception() {
    const TIMES: u16 = 10;
    let mut actions = Vec::new();
    for i in 0..TIMES {
        if i > 0 {
            actions.push(advance_to(2 * i + 1, TurnStep::PrecombatMain));
        }
        actions.extend([
            Action::activate(P0, STAGE, 1),
            Action::answer(P0, DecisionKind::Target, Pick::Card { card: STAGE }),
            Action::Resolve,
        ]);
    }
    actions.push(advance_to(2 * TIMES + 1, TurnStep::PrecombatMain));
    let scenario = Scenario::new("Thespian's Stage copies itself ten times")
        .battlefield(P0, &[STAGE, names::ISLAND, names::ISLAND])
        .library(P0, &[names::ISLAND; 12])
        .library(P1, &[names::ISLAND; 12])
        .actions(Vec::leak(actions));
    let (t, _) = vellum_scenario::position(&CARDS, &scenario).unwrap_or_else(|e| panic!("{e}"));
    let mut last = None;
    vellum_scenario::visit(&CARDS, &scenario, |_, s, _| last = Some(*s))
        .unwrap_or_else(|e| panic!("{e}"));
    let s = last.expect("the scenario has actions");
    let stage: Slot = (s.battlefield().iter().copied())
        .find(|&slot| s.definition_name(&t, slot) == STAGE)
        .expect("the Stage is on the battlefield");
    assert_eq!(
        s.name(&t, stage),
        STAGE,
        "a copy of itself is still a Stage"
    );
    assert_eq!(
        s.copiable(stage).additions().count(),
        1,
        "one copy exception, however often it copied itself"
    );
    assert_eq!(
        s.copiable(stage).given_abilities(&t).count(),
        1,
        "the exception gives the ability that makes the copy"
    );
}
