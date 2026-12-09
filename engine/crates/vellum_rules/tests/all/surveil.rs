//! Surveil choices and their resulting library order and zone changes.

use vellum_card::effect::build::{surveil, you};
use vellum_card::{Ability, Cost, Part, Place, Prompt, Purpose};
use vellum_kernel::reference::Library;

use super::effects::{game_with_source, resolve};
use crate::facade::game::Game;
use crate::facade::ids::Slot;
use crate::facade::layout::Small;
use crate::facade::replacement::event::{Event, Reason};
use crate::facade::state::Zone;
use crate::facade::{Choice, Decision, Opt, zones};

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
            .reorder_library(card, crate::facade::zone::Place::Top)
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
    events: &[vellum_kernel::event::Tagged],
    player: crate::facade::ids::Seat,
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

#[test]
fn surveil_with_dynamic_amount_256_on_two_card_library_completes_and_draws() {
    use vellum_card::definition::Shape;
    use vellum_card::effect::build::{draw, sequence};
    use vellum_card::{Amount, CardDef, Effect, Face, Filter, Objects, Types};

    static ARTIFACT_DEF: CardDef = CardDef {
        name: "Test Artifact Token",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::ARTIFACT,
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static OTHER_LAND: CardDef = CardDef {
        name: "Test Surveil Island",
        shape: Shape::Single,
        faces: &[Face {
            types: Types::LAND,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static ARTIFACTS_YOU_CONTROL: Objects = Objects::All {
        zone: vellum_card::Zone::Battlefield,
        filter: Filter::Types(Types::ARTIFACT),
    };
    static DYNAMIC_SURVEIL_THEN_DRAW: Effect = sequence(&[
        Effect::Surveil {
            player: you(),
            count: Amount::Count(&ARTIFACTS_YOU_CONTROL),
        },
        draw(you(), 1),
    ]);
    static ABILITY: Ability = Ability::activated(Cost::NONE).effect(&DYNAMIC_SURVEIL_THEN_DRAW);
    static CARDS: crate::facade::CardTable =
        crate::facade::CardTable::new(&[&super::LAND, &OTHER_LAND, &ARTIFACT_DEF]);

    let p0_deck: &crate::facade::Decklist = &[(1, super::LAND.name), (1, OTHER_LAND.name)];
    let p1_deck: &crate::facade::Decklist = &[(1, ARTIFACT_DEF.name)];
    let table = crate::facade::GameTable::new(
        vellum_kernel::format::Format::CONSTRUCTED,
        &CARDS,
        [p0_deck, p1_deck],
    )
    .unwrap();
    let mut state = crate::facade::State::<crate::facade::Large>::deal(
        &table,
        1,
        crate::facade::Profile::EXACT,
    )
    .unwrap();
    let player = crate::facade::ids::Seat::P0;
    let mut scratch = crate::facade::Scratch::<crate::facade::Large>::recording();

    // Put 256 artifacts on the battlefield while keeping only the two lands in the library.
    let artifact_slot = state.library(crate::facade::ids::Seat::P1)[0];
    let artifact_card = state.copiable(artifact_slot).record(&table).0;
    let mut source = None;
    for _ in 0..256 {
        let slot = state
            .board()
            .place_token(player, artifact_card, vellum_card::FaceIx::FRONT, &[])
            .unwrap();
        let obj = state.object_ref(slot);
        source.get_or_insert(obj);
    }
    crate::facade::continuous::layers::refresh(&mut state, &table, &mut scratch.events).unwrap();
    let source = source.expect("at least one artifact on battlefield");
    assert_eq!(state.library(player).len(), 2);
    let top = *state.library(player).last().unwrap();
    let second = state.library(player)[0];
    scratch.events.drain();

    let mut seen = Vec::new();
    super::effects::resolve_large(&table, &mut state, &mut scratch, source, &ABILITY, |d| {
        seen.push(d.prompt);
        let want = if seen.len() == 1 {
            Opt::Object(top)
        } else {
            Opt::Done
        };
        (0..d.len())
            .map(|i| Choice(u16::try_from(i).unwrap()))
            .find(|&c| d.candidates.option(c) == Some(want))
    });

    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].purpose, Purpose::Surveil);
    assert_eq!(seen[0].count, 2);
    assert_eq!(seen[0].most, 2);
    assert_eq!(state.graveyard(player), &[top]);
    assert!(state.library(player).is_empty());
    assert!(
        state
            .zone(crate::facade::state::ZoneKey::Of(player, Zone::Hand))
            .contains(second)
    );
    assert!(scratch.events.drain().any(|event| matches!(
        event,
        Event::Surveil { player: who, top: 1, graveyard: 1 } if who == player
    )));
}

#[test]
fn surveil_256_across_full_256_card_library_reports_exact_counts_without_stalling() {
    use vellum_card::effect::build::sequence;
    use vellum_card::{Amount, Effect};

    static HALF: Amount = Amount::Fixed(128);
    static SURVEIL_256_THEN_LIFE: Effect = sequence(&[
        Effect::Surveil {
            player: you(),
            count: Amount::Times(2, &HALF),
        },
        Effect::GainLife {
            player: you(),
            amount: Amount::ThatMany,
        },
    ]);
    static ABILITY: Ability = Ability::activated(Cost::NONE).effect(&SURVEIL_256_THEN_LIFE);
    static CARDS: crate::facade::CardTable = crate::facade::CardTable::new(&[&super::LAND]);

    let deck: &crate::facade::Decklist = &[(200, super::LAND.name), (56, super::LAND.name)];
    let table = crate::facade::GameTable::new(
        vellum_kernel::format::Format::CONSTRUCTED,
        &CARDS,
        [deck, deck],
    )
    .unwrap();
    let player = crate::facade::ids::Seat::P0;
    let setup = || {
        let mut state = crate::facade::State::<crate::facade::Large>::deal(
            &table,
            1,
            crate::facade::Profile::EXACT,
        )
        .unwrap();
        let mut scratch = crate::facade::Scratch::<crate::facade::Large>::recording();
        let land_card = state.copiable(state.library(player)[0]).record(&table).0;
        let source_slot = state
            .board()
            .place_token(player, land_card, vellum_card::FaceIx::FRONT, &[])
            .unwrap();
        let source = state.object_ref(source_slot);
        assert_eq!(state.library(player).len(), 256);
        scratch.events.drain();
        (state, scratch, source)
    };

    // Path 1: put all 256 cards into the graveyard and gain life equal to that many.
    {
        let (mut state, mut scratch, source) = setup();
        let mut first_prompt = None;
        let mut picks = 0usize;
        super::effects::resolve_large(&table, &mut state, &mut scratch, source, &ABILITY, |d| {
            first_prompt.get_or_insert(d.prompt);
            picks += 1;
            (0..d.len())
                .map(|i| Choice(u16::try_from(i).unwrap()))
                .find(|&c| matches!(d.candidates.option(c), Some(Opt::Object(_))))
        });
        let first = first_prompt.expect("surveil asked");
        assert_eq!(first.count, 256);
        assert_eq!(first.most, 256);
        assert_eq!(picks, 256);
        assert!(state.library(player).is_empty());
        assert_eq!(state.graveyard(player).len(), 256);
        assert_eq!(state.player(player).life(), 20 + 256);
        assert!(scratch.events.drain().any(|event| matches!(
            event,
            Event::Surveil { player: who, top: 0, graveyard: 256 } if who == player
        )));
    }

    // Path 2: keep all 256 cards on top of the library.
    {
        let (mut state, mut scratch, source) = setup();
        super::effects::resolve_large(&table, &mut state, &mut scratch, source, &ABILITY, |d| {
            (0..d.len())
                .map(|i| Choice(u16::try_from(i).unwrap()))
                .find(|&c| d.candidates.option(c) == Some(Opt::Done))
                .or(Some(Choice(0)))
        });
        assert_eq!(state.library(player).len(), 256);
        assert!(state.graveyard(player).is_empty());
        assert_eq!(state.player(player).life(), 20);
        assert!(scratch.events.drain().any(|event| matches!(
            event,
            Event::Surveil { player: who, top: 256, graveyard: 0 } if who == player
        )));
    }
}
