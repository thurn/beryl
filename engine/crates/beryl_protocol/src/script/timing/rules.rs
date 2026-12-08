//! The rules that change a step's timing from its case's values in the data, and the effects
//! a step begins, each on hand-built steps. Before the session sent each step's timing, the
//! web interface had these rules too, and its unit tests checked them there.
//!
//! Times compared exactly are copied from the data or from another timing, never computed.
#![allow(clippy::float_cmp)]

use super::conventions::Conventions;
use super::tests::{card, fly, mark, object, player, point, vanish};
use super::{Edge, StepTiming, case_of, effects_of, time_script, timing_of};
use crate::protocol::{ObjectId, ObjectView, PowerToughness, Side, StackItem, Why, ZoneName};
use crate::script::{
    Act, Arrow, Entry, Fact, Mark, Notice, Script, Span, Step, Stream, Subject, Table, Tally, Verb,
};

/// The timing of `act` alone in its beat, with no step before it.
fn alone(act: &Act) -> StepTiming {
    timing_of(act, &Table::empty(20), None, &[act])
}

/// The timing of each step of the beat `beat`, each with the step before it.
fn beat(beat: &[Act]) -> Vec<StepTiming> {
    let table = Table::empty(20);
    let beside: Vec<&Act> = beat.iter().collect();
    beat.iter()
        .enumerate()
        .map(|(i, act)| timing_of(act, &table, i.checked_sub(1).map(|j| &beat[j]), &beside))
        .collect()
}

/// Each effect `act` begins as (name, edge, what it is on, how far into the step).
fn effects(act: &Act) -> Vec<(String, Edge, Option<Subject>, Option<f64>)> {
    effects_of(act, &Table::empty(20), None)
        .into_iter()
        .map(|effect| (effect.name, effect.when, effect.on, effect.into))
        .collect()
}

fn strike(source: u16, to: Subject) -> Act {
    Act::Strike {
        source: ObjectId(source),
        to,
        amount: 2,
        object: None,
    }
}

fn streak(from: Option<Subject>, to: Subject, stream: Stream) -> Act {
    Act::Streak {
        from,
        to,
        stream,
        amount: 1,
        object: None,
    }
}

fn mana() -> Stream {
    Stream::Mana {
        color: crate::protocol::Mana::Blue,
    }
}

fn opponent_life(life: i64) -> Act {
    Act::Count {
        tally: Tally::Life {
            player: Side::Opponent,
            life,
        },
    }
}

/// A finished ability is cut at once (UI Conventions, "A finished ability"), and what it left
/// room for then closes up.
#[test]
fn a_finished_ability_is_cut_and_closes_up() {
    let timing = alone(&vanish(Subject::Ability { id: 1 }, Why::Resolve, None));
    assert_eq!((timing.duration, timing.delay), (0.0, 0.0));
    assert!(timing.closes.is_some_and(|closes| closes > 0.0));
}

/// Only a permanent turns over: a card's name learned elsewhere is no motion.
#[test]
fn only_a_permanent_turns_face_up() {
    let flip = |zone| Act::Flip {
        object: card(1, zone, Side::You),
    };
    assert_eq!(alone(&flip(ZoneName::Library)).duration, 0.0);
    assert!(alone(&flip(ZoneName::Battlefield)).duration > 0.0);
}

/// A permanent tapped and sacrificed in one beat leaves only once it has turned.
#[test]
fn a_permanent_that_taps_and_leaves_in_one_beat_leaves_turned() {
    let tapped = ObjectView {
        tapped: true,
        ..card(1, ZoneName::Battlefield, Side::You)
    };
    let sacrificed = vanish(
        object(1),
        Why::Sacrifice,
        Some(card(1, ZoneName::Graveyard, Side::You)),
    );
    let timings = beat(&[Act::Tap { object: tapped }, sacrificed.clone()]);
    assert_eq!(timings[1].after, [object(1)]);
    assert!(alone(&sacrificed).after.is_empty());
}

/// An arrow goes with the step that calls for it and waits for its ends that move; its end
/// waits until it has been read and holds up what follows. The line to a source waits for
/// nothing, and goes with the step before it as it ends. A mark is a turn of its own.
#[test]
fn arrows_go_with_their_step_and_are_read_before_they_end() {
    let at_card = alone(&point(Span::Begin, Arrow::HostileTarget, object(2)));
    assert!(at_card.with);
    assert_eq!(at_card.after, [object(1), object(2)]);
    let at_player = alone(&point(Span::Begin, Arrow::Attack, player(Side::Opponent)));
    assert_eq!(at_player.after, [object(1)]);
    let source = alone(&point(Span::Begin, Arrow::Source, object(2)));
    assert!(source.with && source.after.is_empty());

    let read = alone(&point(Span::End, Arrow::HostileTarget, object(2)));
    let values = Conventions::get().timing(Verb::Point, Some("end"));
    assert_eq!(read.delay, 0.0);
    assert_eq!(read.hold, Some(values.delay));
    assert!(read.with && read.leads);
    let source_end = alone(&point(Span::End, Arrow::Source, object(2)));
    assert!(source_end.with && !source_end.leads && source_end.hold.is_none());

    for span in [Span::Begin, Span::End] {
        let marked = alone(&mark(span, Mark::Eligible));
        assert!(!marked.with && marked.after.is_empty() && marked.hold.is_none());
    }
}

/// An announcement passes over the table while play goes on under it; a coin is waited for,
/// and is thrown only once nothing else passes over the table.
#[test]
fn announcements_pass_over_the_table_but_a_coin_is_waited_for() {
    let announce = |notice| alone(&Act::Announce { notice });
    let passing = [
        Notice::Turn {
            active: Side::Opponent,
        },
        Notice::Scry {
            player: Side::You,
            top: 1,
            bottom: 1,
        },
        Notice::TopOrBottom {
            player: Side::Opponent,
            top: false,
        },
        Notice::Chosen {
            player: Side::Opponent,
            value: "Plains".into(),
        },
    ];
    for notice in passing {
        let timing = announce(notice);
        assert!(timing.passes && !timing.alone, "{timing:?}");
    }
    let coin = announce(Notice::Coin {
        player: Side::You,
        won: true,
        source: ObjectId(1),
    });
    assert!(!coin.passes && coin.alone);
}

/// A row opens for a permanent before it appears there; a hand dealt opens nothing.
#[test]
fn a_permanent_that_appears_finds_its_row_open() {
    let appear = |from, why, zone| Act::Appear {
        from,
        why,
        object: card(1, zone, Side::You),
        at: None,
        item: None,
    };
    let token = appear(ZoneName::Nowhere, Why::Created, ZoneName::Battlefield);
    assert!(alone(&token).opens);
    let dealt = appear(ZoneName::Library, Why::Draw, ZoneName::Hand);
    assert!(!alone(&dealt).opens);
}

/// The hand makes room for every card of a draw at once; a card an effect puts there that
/// the player can read is no draw.
#[test]
fn the_cards_of_a_draw_go_ahead_together() {
    let drawn = fly(
        ZoneName::Library,
        Why::Draw,
        card(1, ZoneName::Hand, Side::You),
    );
    assert!(alone(&drawn).ahead);
    let returned = fly(
        ZoneName::Library,
        Why::Return,
        card(1, ZoneName::Hand, Side::You),
    );
    assert!(!alone(&returned).ahead);
}

/// The blow a blocker deals back is one with the attacker's strike at it.
#[test]
fn the_blow_dealt_back_goes_with_the_strike() {
    let timings = beat(&[strike(1, object(2)), strike(2, object(1))]);
    assert!(!timings[0].with);
    assert!(timings[1].with);
}

/// A strike plays in its creature's power band, as Arena picks its attack spline by power: a
/// stronger creature takes longer and dashes later, and the blow a creature deals back plays
/// in the band of the strike it answers, so the two meet at one time.
#[test]
fn a_strike_plays_in_its_creatures_power_band() {
    let mut table = Table::empty(20);
    for (slot, power) in [(1, 1), (2, 2), (3, 5), (4, 9)] {
        let mut creature = card(slot, ZoneName::Battlefield, Side::You);
        creature.pt = Some(PowerToughness {
            power,
            toughness: 3,
        });
        table.objects.insert(ObjectId(slot), creature);
    }
    let at = |source: u16, to: Subject, before: Option<&Act>| {
        let act = strike(source, to);
        let beside: Vec<&Act> = before.into_iter().chain([&act]).collect();
        timing_of(&act, &table, before, &beside)
    };
    let them = player(Side::Opponent);
    let bands: Vec<_> = [1, 2, 3, 4]
        .map(|source| at(source, them, None))
        .into_iter()
        .map(|timing| (timing.profile, timing.duration, timing.phases[0].at))
        .collect();
    // The data's bands, weakest first.
    assert_eq!(
        bands,
        [
            (0, 1130.0, 0.132),
            (1, 1330.0, 0.165),
            (2, 2297.0, 0.158),
            (3, 2797.0, 0.173)
        ]
    );
    // The 1-power blocker deals its blow back in the band of the 9-power attacker.
    let attack = strike(4, object(1));
    let back = at(1, object(4), Some(&attack));
    assert!(back.with);
    assert_eq!((back.profile, back.duration), (3, 2797.0));
    // Its effects land with that band's blow.
    let blow = effects_of(&strike(1, object(4)), &table, Some(&attack));
    assert_eq!(blow[0].into, Some(0.238));
}

/// The life a streak of damage or a strike takes from a player goes as it lands on them.
#[test]
fn a_life_total_changes_as_what_hits_it_lands() {
    let burn = streak(
        Some(Subject::Ability { id: 1 }),
        player(Side::Opponent),
        Stream::Damage,
    );
    let timings = beat(&[burn.clone(), opponent_life(17)]);
    assert!(timings[1].with);
    assert_eq!(timings[1].delay, alone(&burn).duration);

    let blow = strike(1, player(Side::Opponent));
    let timings = beat(&[blow.clone(), opponent_life(18)]);
    let data = Conventions::get();
    let hit = data.strike(data.strike_band(2)).hit;
    assert!(timings[1].with);
    assert!((timings[1].delay - hit * alone(&blow).duration).abs() < 1e-9);
    // Another player's life does not wait for it.
    let yours = Act::Count {
        tally: Tally::Life {
            player: Side::You,
            life: 18,
        },
    };
    assert!(!beat(&[blow, yours])[1].with);
}

/// What follows a countered spell waits until it is gone, and the cards of a batch exile
/// leave one at a time, about 0.3 s apart (UI Conventions, "A batch exile").
#[test]
fn a_countered_spell_and_a_batch_exile_hold_up_what_follows() {
    let gone = |why, zone| vanish(object(1), why, Some(card(1, zone, Side::You)));
    let countered = alone(&gone(Why::Counter, ZoneName::Graveyard));
    assert!(countered.duration > 0.0);
    assert_eq!(countered.stagger, countered.duration);
    let exiled = alone(&gone(Why::Exile, ZoneName::Exile));
    assert!((250.0..=350.0).contains(&exiled.stagger), "{exiled:?}");
    let countered_to_exile = alone(&Act::Vanish {
        subject: object(1),
        from: ZoneName::Stack,
        why: Why::Counter,
        object: Some(card(1, ZoneName::Exile, Side::You)),
        at: None,
    });
    assert_eq!(countered_to_exile.case.as_deref(), Some("exiled"));
    assert_eq!(
        countered_to_exile.stagger,
        countered_to_exile.delay + countered_to_exile.duration
    );
}

/// Cards that leave several zones in one beat with no event, as when a subgame begins, leave
/// zone by zone: those of one zone together, the next zone's 0.3 s later (UI Conventions, "A
/// whole table leaving").
#[test]
fn cards_leaving_several_zones_at_once_leave_zone_by_zone() {
    let left = |slot, from| Act::Vanish {
        subject: object(slot),
        from,
        why: Why::StateBased,
        object: None,
        at: None,
    };
    let timings = beat(&[
        left(1, ZoneName::Battlefield),
        left(2, ZoneName::Battlefield),
        left(3, ZoneName::Hand),
        left(4, ZoneName::Graveyard),
    ]);
    let staggers: Vec<f64> = timings.iter().map(|timing| timing.stagger).collect();
    assert_eq!(staggers, [0.0, 300.0, 300.0, 0.0]);
}

/// Cards that come to several zones in one beat, as a subgame's new game does, come zone by
/// zone like the cards that leave (UI Conventions, "A whole table leaving").
#[test]
fn cards_arriving_in_several_zones_at_once_arrive_zone_by_zone() {
    let came = |slot, to| Act::Appear {
        from: ZoneName::Nowhere,
        why: Why::Created,
        object: card(slot, to, Side::You),
        at: None,
        item: None,
    };
    let timings = beat(&[
        came(1, ZoneName::Battlefield),
        came(2, ZoneName::Battlefield),
        came(3, ZoneName::Graveyard),
    ]);
    let staggers: Vec<f64> = timings.iter().map(|timing| timing.stagger).collect();
    assert_eq!(staggers[1], 300.0, "{staggers:?}");
    assert!(staggers[0] < 300.0 && staggers[2] < 300.0, "{staggers:?}");
}

/// A creature's blow bursts on what it strikes and shakes the table as it lands, and a trail
/// follows it as it dashes.
#[test]
fn a_blow_bursts_on_what_it_strikes() {
    let data = Conventions::get();
    let phases = data.strike(data.strike_band(2));
    let opponent = Some(player(Side::Opponent));
    assert_eq!(
        effects(&strike(1, player(Side::Opponent))),
        [
            ("impact".to_owned(), Edge::Start, opponent, Some(phases.hit)),
            ("shake".to_owned(), Edge::Start, opponent, Some(phases.hit)),
            (
                "trail".to_owned(),
                Edge::Start,
                Some(object(1)),
                Some(phases.poise)
            ),
        ]
    );
}

/// A permanent returned to its owner's hand bursts as it lifts away, and keeps the glow a
/// bounced card already had.
#[test]
fn a_bounced_permanent_bursts() {
    let bounced = vanish(
        object(1),
        Why::Return,
        Some(card(1, ZoneName::Hand, Side::You)),
    );
    let names: Vec<_> = effects(&bounced).into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["glow", "bounce"]);
}

/// A spell that lands on the stack flares as it arrives, and a card that leaves the stack
/// puffs as it goes, whether it flies to the battlefield, is countered or is a resolved instant
/// or sorcery. Each of those keeps the effect it already had (a landing's settle, a counter's
/// dissolve, a resolved spell's dim), since a case's own effects replace the verb's general ones.
#[test]
fn a_card_flares_as_it_arrives_on_the_stack_and_puffs_as_it_leaves() {
    let names = |act: &Act| -> Vec<(String, Edge)> {
        effects(act).into_iter().map(|e| (e.0, e.1)).collect()
    };
    for (from, side) in [
        (ZoneName::Hand, Side::You),
        (ZoneName::Hand, Side::Opponent),
    ] {
        let cast = fly(from, Why::Cast, card(1, ZoneName::Stack, side));
        assert_eq!(names(&cast), [("stack-enter".to_owned(), Edge::End)]);
    }
    let to_battlefield = fly(
        ZoneName::Stack,
        Why::Resolve,
        card(1, ZoneName::Battlefield, Side::You),
    );
    assert_eq!(
        names(&to_battlefield),
        [
            ("settle".to_owned(), Edge::End),
            ("stack-exit".to_owned(), Edge::Start),
        ]
    );
    let gone = || Some(card(1, ZoneName::Graveyard, Side::You));
    let countered = vanish(object(1), Why::Counter, gone());
    assert_eq!(
        names(&countered),
        [
            ("dissolve".to_owned(), Edge::Start),
            ("death".to_owned(), Edge::Start),
            ("stack-exit".to_owned(), Edge::Start),
        ]
    );
    let spent = vanish(object(1), Why::Resolve, gone());
    assert_eq!(
        names(&spent),
        [
            ("dim".to_owned(), Edge::Start),
            ("stack-exit".to_owned(), Edge::Start),
        ]
    );
    // A destroyed permanent never was on the stack.
    let destroyed = vanish(object(1), Why::Destroy, gone());
    assert_eq!(
        names(&destroyed),
        [
            ("dissolve".to_owned(), Edge::Start),
            ("death".to_owned(), Edge::Start),
        ]
    );
}

/// Mana bursts out of its source as it leaves and flares on what it pays for as it lands, and
/// damage glows where it leaves and strikes where it lands. A pool can be either end of a
/// mana streak. Mana from nowhere has no source burst.
#[test]
fn a_streak_bursts_where_it_leaves_and_flares_where_it_lands() {
    let names = |act: &Act| -> Vec<(String, Edge, Option<Subject>)> {
        effects(act)
            .into_iter()
            .map(|(name, when, on, _)| (name, when, on))
            .collect()
    };
    let paid = streak(Some(object(1)), object(2), mana());
    assert_eq!(
        names(&paid),
        [
            ("mana-birth".to_owned(), Edge::Start, Some(object(1))),
            ("mana-hit".to_owned(), Edge::End, Some(object(2))),
        ]
    );
    let burn = streak(
        Some(Subject::Ability { id: 1 }),
        player(Side::Opponent),
        Stream::Damage,
    );
    assert_eq!(
        names(&burn),
        [
            (
                "glow".to_owned(),
                Edge::Start,
                Some(Subject::Ability { id: 1 })
            ),
            ("impact".to_owned(), Edge::End, Some(player(Side::Opponent))),
        ]
    );
    let pool = player(Side::You);
    for (from, to) in [(pool, object(2)), (object(1), pool)] {
        assert_eq!(
            names(&streak(Some(from), to, mana())),
            [
                ("mana-birth".to_owned(), Edge::Start, Some(from)),
                ("mana-hit".to_owned(), Edge::End, Some(to)),
            ]
        );
    }
    assert_eq!(
        names(&streak(None, object(2), mana())),
        [("mana-hit".to_owned(), Edge::End, Some(object(2)))]
    );
}

/// A land played is quicker than a spell, as Arena's (data/arena-motion.json, fly), and lands
/// with no flash. A permanent that resolves settles as it lands and flares as it leaves the
/// stack, which a land never was on.
#[test]
fn a_land_played_is_quick_and_lands_with_no_flash() {
    let land = |controller| {
        fly(
            ZoneName::Hand,
            Why::Play,
            card(1, ZoneName::Battlefield, controller),
        )
    };
    let resolved = fly(
        ZoneName::Stack,
        Why::Resolve,
        card(1, ZoneName::Battlefield, Side::You),
    );
    assert_eq!(alone(&land(Side::You)).duration, 333.0);
    assert_eq!(alone(&land(Side::Opponent)).duration, 833.0);
    assert!(effects(&land(Side::You)).is_empty());
    assert!(effects(&land(Side::Opponent)).is_empty());
    let names: Vec<_> = effects(&resolved).into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["settle", "stack-exit"]);
    assert_eq!(alone(&resolved).duration, 571.0);
    assert_eq!(
        alone(&fly(
            ZoneName::Hand,
            Why::Cast,
            card(1, ZoneName::Stack, Side::You)
        ))
        .duration,
        500.0
    );
    assert_eq!(
        alone(&fly(
            ZoneName::Hand,
            Why::Cast,
            card(1, ZoneName::Stack, Side::Opponent)
        ))
        .duration,
        625.0
    );
}

/// A spell or ability is left a moment to be read, and the table longer as the game ends; a
/// card's record changing is no case.
#[test]
fn the_end_of_a_game_is_left_longer_than_a_spell_to_be_read() {
    let read = alone(&Act::Dwell {
        subject: object(1),
        loss: None,
    });
    let ended = alone(&Act::Dwell {
        subject: player(Side::You),
        loss: None,
    });
    assert!(read.duration > 0.0);
    assert!(ended.duration > read.duration);
    let changed = Act::Set {
        fact: Fact::Object {
            object: card(1, ZoneName::Battlefield, Side::You),
        },
    };
    assert_eq!(case_of(&changed, &Table::empty(20), &[&changed]), None);
}

/// Beginning-phase draws play at Arena's slower 0.7x speed (1429 ms), non-beginning draws play at
/// 1.0x (1000 ms), opponent draws play at 1.2x (833 ms), and batches over 6 cards compress their
/// stagger so total stagger time stays within 1500 ms.
#[test]
fn draw_timing_splits_by_phase_and_compresses_large_batch_stagger() {
    use crate::protocol::Step as TurnStep;
    let mut beginning = Table::empty(20);
    beginning.turn.step = TurnStep::Draw;
    let main = Table::empty(20);

    let drawn = fly(
        ZoneName::Library,
        Why::Draw,
        card(1, ZoneName::Hand, Side::You),
    );
    let opp_drawn = fly(
        ZoneName::Library,
        Why::Draw,
        ObjectView::hidden(ObjectId(1), ZoneName::Hand, Side::Opponent, Side::Opponent),
    );

    assert_eq!(
        timing_of(&drawn, &beginning, None, &[&drawn]).duration,
        1429.0
    );
    assert_eq!(timing_of(&drawn, &main, None, &[&drawn]).duration, 1000.0);
    assert_eq!(
        timing_of(&opp_drawn, &beginning, None, &[&opp_drawn]).duration,
        833.0
    );

    let batch_three: Vec<Act> = (1..=3)
        .map(|slot| {
            fly(
                ZoneName::Library,
                Why::Draw,
                card(slot, ZoneName::Hand, Side::You),
            )
        })
        .collect();
    let refs_three: Vec<&Act> = batch_three.iter().collect();
    assert_eq!(
        timing_of(&batch_three[0], &main, None, &refs_three).stagger,
        250.0
    );

    let batch_ten: Vec<Act> = (1..=10)
        .map(|slot| {
            fly(
                ZoneName::Library,
                Why::Draw,
                card(slot, ZoneName::Hand, Side::You),
            )
        })
        .collect();
    let refs_ten: Vec<&Act> = batch_ten.iter().collect();
    assert_eq!(
        timing_of(&batch_ten[0], &main, None, &refs_ten).stagger,
        150.0
    );
}

/// An opponent's discard takes longer than the player's own quick hop to their adjacent
/// graveyard, including in a shared-deck game where the graveyard card carries a fixed side.
#[test]
fn opponent_discard_uses_its_own_duration_including_in_shared_games() {
    let own = fly(
        ZoneName::Hand,
        Why::Discard,
        card(1, ZoneName::Graveyard, Side::You),
    );
    let opp = fly(
        ZoneName::Hand,
        Why::Discard,
        card(2, ZoneName::Graveyard, Side::Opponent),
    );
    assert_eq!(alone(&own).case.as_deref(), Some("discard"));
    assert_eq!(alone(&own).duration, 165.0);
    assert_eq!(alone(&opp).case.as_deref(), Some("opponent discard"));
    assert_eq!(alone(&opp).duration, 475.0);

    // In a shared-deck game, a card in the opponent's hand loses its owner on entering the
    // shared graveyard (`owner == Side::You`), so timing reads the hand it left from `found`.
    let mut shared = Table::empty(20);
    shared.objects.insert(
        ObjectId(3),
        ObjectView::hidden(ObjectId(3), ZoneName::Hand, Side::Opponent, Side::Opponent),
    );
    let shared_discard = fly(
        ZoneName::Hand,
        Why::Discard,
        card(3, ZoneName::Graveyard, Side::You),
    );
    let timing = timing_of(&shared_discard, &shared, None, &[&shared_discard]);
    assert_eq!(timing.case.as_deref(), Some("opponent discard"));
    assert_eq!(timing.duration, 475.0);
}

/// A batch of cards flying to a library in one beat, as Day's Undoing shuffles hands and
/// graveyards away, staggers no longer than a batch of draws: 58 cards one every 0.33 s took
/// about 19 s.
#[test]
fn a_large_batch_of_flights_compresses_its_stagger() {
    let main = Table::empty(20);
    let batch: Vec<Act> = (1..=58)
        .map(|slot| {
            fly(
                ZoneName::Graveyard,
                Why::Effect,
                ObjectView::hidden(ObjectId(slot), ZoneName::Library, Side::You, Side::You),
            )
        })
        .collect();
    let refs: Vec<&Act> = batch.iter().collect();
    let staggers: f64 = refs
        .iter()
        .map(|act| timing_of(act, &main, None, &refs).stagger)
        .sum();
    assert!(staggers <= 1500.0 + 1e-6, "{staggers}");
}

/// The timing of a permanent in slot 1 destroyed with `cause`, on a table whose stack holds the
/// spell in slot 2 and, if `ability`, ability 7.
fn destroyed_by(cause: Option<Subject>, why: Why) -> StepTiming {
    let mut table = Table::empty(20);
    table
        .objects
        .insert(ObjectId(1), card(1, ZoneName::Battlefield, Side::Opponent));
    table
        .objects
        .insert(ObjectId(2), card(2, ZoneName::Stack, Side::You));
    table.stack.push(Entry {
        item: StackItem::Spell {
            slot: ObjectId(2),
            targets: Vec::new(),
            x: 0,
            paid: Vec::new(),
            count: 1,
        },
        id: None,
    });
    let script = Script {
        reset: None,
        beats: vec![vec![Step {
            act: vanish(
                object(1),
                why,
                Some(card(1, ZoneName::Graveyard, Side::Opponent)),
            ),
            cause,
        }]],
        timing: Vec::new(),
    };
    time_script(&script, &table).remove(0)
}

/// A permanent that a spell on the stack destroys is struck by a bolt from the spell first
/// (Arena, `TbrYIs2juCw 20:07.67`): its step lasts the bolt's flight and then the destroyed
/// case's own time, names where the bolt leaves and lands, flashes the spell as the bolt leaves
/// and the permanent, in the spell's colors, as it lands, and the permanent breaks up from then
/// to the step's end.
#[test]
fn a_permanent_a_spell_destroys_is_struck_by_its_bolt_first() {
    let data = Conventions::get();
    let spell = object(2);
    let timing = destroyed_by(Some(spell), Why::Destroy);
    let destroyed = data.timing(Verb::Vanish, Some("destroyed"));
    assert_eq!(timing.case.as_deref(), Some("destroyed by spell"));
    let lands = data.lands();
    assert!(
        (timing.duration * (1.0 - lands) - destroyed.duration).abs() < 5.0,
        "the permanent goes for as long as a destroyed one: {} of {}",
        timing.duration * (1.0 - lands),
        destroyed.duration
    );
    let phases: Vec<_> = timing
        .phases
        .iter()
        .map(|phase| (phase.name.as_str(), phase.at))
        .collect();
    assert_eq!(phases, [("launch", 0.0), ("hit", lands)]);
    let effects: Vec<_> = timing
        .effects
        .iter()
        .map(|e| (e.name.as_str(), e.on, e.tint, e.into))
        .collect();
    assert_eq!(
        effects,
        [
            ("bolt-birth", Some(spell), None, None),
            ("bolt-hit", None, Some(spell), Some(lands)),
            ("dissolve", None, None, Some(lands)),
            ("death", None, None, Some(lands)),
        ]
    );
    let dissolve = &timing.effects[2];
    assert_eq!(
        dissolve.duration,
        Some(timing.duration * (1.0 - lands)),
        "the permanent breaks up until the step ends"
    );
}

/// A card that is destroyed, sacrificed or countered burns away as it breaks up. A card that
/// leaves for any other reason, such as one an effect puts into its owner's library, breaks up
/// without the burst.
#[test]
fn only_a_card_that_dies_burns_away() {
    let names = |act: &Act| -> Vec<String> { effects(act).into_iter().map(|e| e.0).collect() };
    let gone = || Some(card(1, ZoneName::Graveyard, Side::You));
    for why in [Why::Destroy, Why::StateBased, Why::Sacrifice, Why::Counter] {
        let names = names(&vanish(object(1), why, gone()));
        assert!(names.iter().any(|n| n == "dissolve"), "{why:?}: {names:?}");
        assert!(names.iter().any(|n| n == "death"), "{why:?}: {names:?}");
    }
    let put_back = vanish(
        object(1),
        Why::Effect,
        Some(card(1, ZoneName::Library, Side::You)),
    );
    assert_eq!(names(&put_back), ["dissolve"]);
}

/// No bolt strikes a permanent that the rules of the game destroy, one destroyed by something
/// no longer on the stack, or one sacrificed to a spell.
#[test]
fn no_bolt_strikes_what_no_spell_on_the_stack_destroys() {
    for (cause, why, case) in [
        (None, Why::StateBased, "destroyed"),
        (None, Why::Destroy, "destroyed"),
        (Some(object(3)), Why::Destroy, "destroyed"),
        (Some(Subject::Ability { id: 7 }), Why::Destroy, "destroyed"),
        (Some(object(2)), Why::Sacrifice, "sacrificed"),
    ] {
        let timing = destroyed_by(cause, why);
        assert_eq!(timing.case.as_deref(), Some(case), "{cause:?} {why:?}");
        assert!(timing.phases.is_empty());
    }
}
