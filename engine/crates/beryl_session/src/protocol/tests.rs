//! The protocol's unit tests.

use super::{candidates::cost_text, mana_text};
use beryl_engine::card::{Cost, CostPart, ManaCost};
use beryl_engine::state::CounterKind;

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
    let loyalty = Cost::loyalty(-1);
    assert_eq!(cost_text(&loyalty), "\u{2212}1");
    let map = Cost::of(mana(1, [0; 6], 0), &[CostPart::TAP, CostPart::SACRIFICE]);
    assert_eq!(cost_text(&map), "{1}, {T}, Sacrifice this");
    let staff = Cost::of(mana(0, [1, 0, 0, 0, 0, 0], 0), STAFF);
    assert_eq!(cost_text(&staff), "{W}, {T}, Remove a story counter");
    assert_eq!(mana_text(mana(0, [0; 6], 1)), "{X}");
    assert_eq!(mana_text(mana(2, [0, 2, 0, 0, 0, 0], 0)), "{2}{U}{U}");
    let hybrid = beryl_engine::card::mana("{2}{W/B}{W/B}{U}");
    assert_eq!(mana_text(hybrid), "{2}{W/B}{W/B}{U}");
    assert_eq!(mana_text(beryl_engine::card::mana("{B/W}")), "{W/B}");
}

#[test]
fn a_neutral_view_round_trips_without_manual_defaults_on_the_wire() {
    use super::{ObjectId, ObjectView, PlayerState, PlayerView, Side, Status, ZoneName};

    let mut view = PlayerView::neutral(PlayerState::neutral(20), PlayerState::neutral(20));
    view.objects.push(ObjectView::hidden(
        ObjectId(1),
        ZoneName::Sideboard,
        Side::Opponent,
        Side::Opponent,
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

fn counter_game() -> (beryl_engine::GameTable, beryl_engine::State) {
    use beryl_card::definition::Shape;
    use beryl_engine::card::{Ability, Amount, CardDef, Cost, Effect, Face, Players, Types};
    use beryl_engine::{CardTable, Decklist, Format, GameTable, Profile, State};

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
    use beryl_engine::event::Event;
    use beryl_engine::{Observation, Seat};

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
    for viewer in Seat::BOTH {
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
            (2, 3, Side::You)
        } else {
            (3, 2, Side::Opponent)
        };
        for (player, expected) in [(&view.players.you, you), (&view.players.opponent, opponent)] {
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
    use beryl_engine::Seat;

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
