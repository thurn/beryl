//! Surveil choices and their resulting library order and zone changes.

use beryl_card::effect::build::{surveil, you};
use beryl_card::{Ability, Cost, Part, Place, Prompt, Purpose};
use beryl_kernel::reference::Library;

use super::effects::{game_with_source, resolve};
use crate::game::Game;
use crate::ids::Slot;
use crate::layout::Small;
use crate::replacement::event::{Event, Reason};
use crate::state::Zone;
use crate::{Choice, Decision, Opt, zones};

static SURVEIL_TWO: Ability = Ability::activated(Cost::NONE).effect(&surveil(you(), 2));
static SURVEIL_ONE: Ability = Ability::activated(Cost::NONE).effect(&surveil(you(), 1));
static SURVEIL_ZERO: Ability = Ability::activated(Cost::NONE).effect(&surveil(you(), 0));

fn choice(decision: &Decision<Small>, slot: Option<Slot>) -> u8 {
    let want = slot.map_or(Opt::Done, Opt::Object);
    (0..u8::try_from(decision.len()).unwrap())
        .find(|&index| {
            let answer = Choice(u16::from(index));
            let candidate = decision
                .candidates
                .option(answer)
                .or_else(|| decision.candidates.object(answer).map(Opt::Object));
            candidate == Some(want)
        })
        .expect("the decision offers the requested choice")
}

#[test]
fn surveil_two_can_keep_both_in_either_order_or_move_either_or_both() {
    let (table, mut start, mut scratch, player, source) = game_with_source();
    let top = *start.library(player).last().unwrap();
    let other = start
        .library_cards_from_top(player)
        .find(|&slot| start.copiable(slot).record(&table).0 != start.copiable(top).record(&table).0)
        .expect("another card with a distinct identity");
    for slot in [other, top] {
        let card = start.card_in(start.object_ref(slot), Library).unwrap();
        start
            .reorder_library(card, crate::zone::Place::Top)
            .unwrap();
    }
    for (picks, kept) in [
        (vec![None, Some(top)], vec![top, other]),
        (vec![None, Some(other)], vec![other, top]),
        (vec![Some(top), None], vec![other]),
        (vec![Some(other), None], vec![top]),
        (vec![Some(top), Some(other)], vec![]),
    ] {
        let moved: Vec<_> = picks
            .iter()
            .take_while(|pick| pick.is_some())
            .flatten()
            .copied()
            .collect();
        let mut answers = Vec::new();
        for pick in picks {
            let decision = resolve(
                &table,
                &mut { start },
                &mut scratch,
                source,
                &SURVEIL_TWO,
                &[],
                &answers,
            )
            .expect("surveil still asks for an answer");
            if answers.is_empty() {
                assert_eq!(
                    decision.prompt,
                    Prompt::new(Purpose::Surveil)
                        .count(2)
                        .most(2)
                        .places(Place::Graveyard, Place::Top)
                        .part(Part::First)
                );
            }
            answers.push(choice(&decision, pick));
        }
        scratch.events.drain();
        let mut state = start;
        assert!(
            resolve(
                &table,
                &mut state,
                &mut scratch,
                source,
                &SURVEIL_TWO,
                &[],
                &answers
            )
            .is_none()
        );
        assert_eq!(
            state
                .library_cards_from_top(player)
                .take(kept.len())
                .collect::<Vec<_>>(),
            kept
        );
        assert_eq!(
            state.library(player).len(),
            start.library(player).len() - moved.len()
        );
        assert_eq!(state.graveyard(player).len(), moved.len());
        let events: Vec<_> = scratch.events.drain_tagged().collect();
        assert_surveil_events(&events, player, &moved, kept.len());
    }
}

fn assert_surveil_events(
    events: &[beryl_kernel::event::Tagged],
    player: crate::ids::Seat,
    moved: &[Slot],
    kept: usize,
) {
    let transfers: Vec<_> = events
        .iter()
        .filter_map(|entry| match entry.event {
            Event::ZoneChange {
                object,
                from: Zone::Library,
                to: Zone::Graveyard,
                reason,
                ..
            } => {
                assert_eq!(reason, Reason::Effect);
                Some((object.slot, entry.tag.together))
            }
            _ => None,
        })
        .collect();
    assert_eq!(transfers.len(), moved.len());
    assert!(transfers.iter().all(|(slot, _)| moved.contains(slot)));
    assert!(transfers.iter().skip(1).all(|(_, together)| *together));
    assert!(matches!(
        events.last().unwrap().event,
        Event::Surveil { player: who, top, graveyard }
            if who == player && usize::from(top) == kept
                && usize::from(graveyard) == moved.len()
    ));
}

#[test]
fn surveil_one_asks_once_and_an_empty_library_needs_no_answer() {
    let (table, mut state, mut scratch, player, source) = game_with_source();
    let top = *state.library(player).last().unwrap();
    for ability in [&SURVEIL_ONE, &SURVEIL_TWO] {
        // A surveil of zero never announces a result even while cards remain.
        scratch.events.drain();
        assert!(
            resolve(
                &table,
                &mut state,
                &mut scratch,
                source,
                &SURVEIL_ZERO,
                &[],
                &[]
            )
            .is_none()
        );
        assert!(
            !scratch
                .events
                .drain()
                .any(|event| matches!(event, Event::Surveil { .. }))
        );

        let others = state.library_cards_from_top(player).skip(1).collect();
        zones::move_all_by(
            &mut Game::new(&mut state, &table, &mut scratch.events),
            player,
            others,
            Zone::Exile,
            Reason::Exile,
        )
        .unwrap();
        assert_eq!(state.library(player), &[top]);

        for (answer, kept) in [(0, true), (1, false)] {
            let mut answered = state;
            assert!(
                resolve(
                    &table,
                    &mut answered,
                    &mut scratch,
                    source,
                    ability,
                    &[],
                    &[answer]
                )
                .is_none()
            );
            assert_eq!(answered.library(player).last(), kept.then_some(&top));
        }
    }

    assert!(
        resolve(
            &table,
            &mut state,
            &mut scratch,
            source,
            &SURVEIL_ONE,
            &[],
            &[1]
        )
        .is_none()
    );
    assert!(state.library(player).is_empty());
    scratch.events.drain();
    assert!(
        resolve(
            &table,
            &mut state,
            &mut scratch,
            source,
            &SURVEIL_TWO,
            &[],
            &[]
        )
        .is_none()
    );
    assert!(scratch.events.drain().any(|event| matches!(event,
        Event::Surveil { player: who, top: 0, graveyard: 0 } if who == player
    )));
}
