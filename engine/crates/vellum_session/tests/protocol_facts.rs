//! Protocol facts that the presentation depends on and only the session produces: a player's
//! protection, the energy streaks, a Saga's chapters and a crewed Vehicle's change. Client
//! fixtures and the corpus show these as pictures, so a regression here would otherwise
//! surface late.

use crate::common::english;
use vellum_cards::{names, props::Prop};
use vellum_engine::Seat;
use vellum_scenario::Permanent;
use vellum_scenario::prelude::{
    CounterKind, DecisionKind, ME, P0, P1, Pick, Resolve, Scenario, THEM, TurnStep, advance_to,
};
use vellum_session::protocol::{
    CardType, ConditionProgress, GameEvent, ObjectId, PlayerDesignation, PlayerState, PlayerView,
    Side, StackItem, ZoneName,
};
use vellum_session::script::{Act, Cause, Script, Subject, Table, Tally, replay, time_script};

use crate::common;

/// Whether each seat's view says its own player, or its opponent, is protected from everything:
/// `[you, opponent]` for the first player's view and then for the second's.
fn protected(views: &[PlayerView; 2]) -> [[bool; 2]; 2] {
    let has = |state: &PlayerState| {
        state
            .designations
            .contains(&PlayerDesignation::ProtectionFromEverything)
    };
    views.each_ref().map(|view| {
        [
            has(view.players.you()),
            has(view.players.at(Side::OPPONENT)),
        ]
    })
}

/// The One Ring gives its caster protection from everything until their next turn. Both seats
/// see the caster protected once the Ring has entered, each as "you" or "the opponent", and no
/// one is protected after the caster's next turn begins.
#[test]
fn both_seats_see_the_casters_protection_until_their_next_turn() {
    const SCENARIO: Scenario = Scenario::new("The One Ring is cast")
        .hand(P0, &[names::THE_ONE_RING])
        .battlefield(P0, &[names::ISLAND; 4])
        .library(P0, &[names::ISLAND; 8])
        .library(P1, &[names::ISLAND; 8])
        .actions(&[
            ME.casts(names::THE_ONE_RING),
            Resolve,
            Resolve,
            advance_to(2, TurnStep::Upkeep),
            advance_to(3, TurnStep::Upkeep),
        ]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    let seen: Vec<_> = views.iter().map(protected).collect();
    // The caster is the first player: protected "you" in their view, protected opponent in
    // the other's.
    assert_eq!(seen[0], [[false; 2]; 2], "the Ring is still in hand");
    assert_eq!(seen[2], [[false; 2]; 2], "the Ring is still on the stack");
    assert_eq!(
        seen[3],
        [[true, false], [false, true]],
        "both seats see the caster protected on the Ring's entering"
    );
    assert_eq!(
        seen[4],
        [[true, false], [false, true]],
        "the opponent's turn does not end it"
    );
    assert_eq!(seen[5], [[false; 2]; 2], "the caster's next turn ends it");
}

/// Guide of Souls' scenario: three creatures cast under it give it three energy, and an
/// attack pays them for its second ability.
const GUIDE: Scenario = Scenario::new("Guide of Souls gains and pays energy")
    .battlefield(
        P0,
        &[
            names::GUIDE_OF_SOULS,
            names::PLAINS,
            names::PLAINS,
            names::PLAINS,
        ],
    )
    .battlefield(P1, &[Prop::Vanilla])
    .hand(
        P0,
        &[
            names::MOTHER_OF_RUNES,
            names::SAVANNAH_LIONS,
            names::SUNTAIL_HAWK,
        ],
    )
    .actions(&[
        ME.casts(names::MOTHER_OF_RUNES),
        Resolve,
        Resolve,
        ME.casts(names::SAVANNAH_LIONS),
        Resolve,
        Resolve,
        ME.casts(names::SUNTAIL_HAWK),
        Resolve,
        Resolve,
        advance_to(1, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.done_attacking(),
        advance_to(2, TurnStep::BeginningOfCombat),
        THEM.passes(),
        THEM.done_attacking(),
        advance_to(3, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.attacks_with(names::SAVANNAH_LIONS),
        ME.done_attacking(),
        Resolve,
        ME.yes(),
        ME.player_counters(CounterKind::Energy, 0),
    ]);

/// The lines of `scripts` (the scripts of one seat, in order) that stream energy.
fn energy_streaks(scripts: &[String]) -> Vec<&str> {
    scripts
        .iter()
        .flat_map(|script| script.lines())
        .filter(|line| line.contains("streak") && line.contains("energy"))
        .collect()
}

/// An energy counter that a resolving ability gives its controller streams from the ability
/// to their counters, and the energy it takes streams back to the ability, in both seats'
/// scripts. A change with no spell or ability on the stack to name as its source makes no
/// streak, though the count still changes. The streak finds the counter by the name
/// "energy".
#[test]
fn energy_streams_from_and_to_the_ability_that_changes_it() {
    let scripts = common::scripts(&GUIDE);
    for (seat, you) in [(0, "you"), (1, "opponent")] {
        let own: Vec<String> = scripts.iter().map(|seats| seats[seat].clone()).collect();
        let expected = [
            format!("streak a1 > {you} energy 1 <- a1"),
            format!("streak a2 > {you} energy 1 <- a2"),
            format!("streak a3 > {you} energy 1 <- a3"),
            format!("streak {you} > a4 energy 3 <- a4"),
        ];
        assert_eq!(energy_streaks(&own), expected, "seat {seat}");
    }
}

/// An energy change whose source is not on the stack streams nowhere. The first gain of energy
/// is heard as a player's own doing, naming an ability that never arrived, as an opponent's
/// activation is heard while its cost is paid: the count changes and no streak is drawn for
/// it, while the others still are.
#[test]
fn an_energy_change_with_no_source_on_the_stack_makes_no_streak() {
    let views = common::views_hearing(
        &GUIDE,
        |_, _, _| {},
        |n, seat, view, heard| {
            let index = (view.events.iter())
                .position(|event| matches!(event, GameEvent::PlayerCounters { .. }));
            if let (0, 3, Some(index)) = (seat, n, index) {
                heard.causes[index] = Cause::Player {
                    player: Side::YOU,
                    entry: Some(Subject::Ability { id: 99 }),
                };
            }
        },
    );
    let scripts: Vec<String> = views
        .iter()
        .map(|seats| seats[0].0.script.as_ref().expect("a script").to_string())
        .collect();
    let streaks = energy_streaks(&scripts);
    assert_eq!(
        streaks,
        [
            "streak a2 > you energy 1 <- a2",
            "streak a3 > you energy 1 <- a3",
            "streak you > a4 energy 3 <- a4",
        ]
    );
    assert!(
        scripts
            .iter()
            .any(|s| s.contains("count you counters energy 1 <- you")),
        "the count still changes: {scripts:?}"
    );
}

/// A Saga with two lore counters says it has three chapters, and the chapter II trigger on the
/// stack says it is chapter II, `chapter: Some(2)`, with its text lacking the chapter's number
/// and dash, which the stack plate's badge supplies.
#[test]
fn a_saga_says_its_chapters_and_its_chapter_on_the_stack() {
    const SCENARIO: Scenario = Scenario::new("Fable of the Mirror-Breaker's second chapter")
        .permanents(
            P0,
            &[Permanent::new(names::FABLE_OF_THE_MIRROR_BREAKER).counters(CounterKind::Lore, 1)],
        )
        .hand(P0, &[names::MOUNTAIN, names::PLAINS])
        .library(P0, &[names::ISLAND; 4])
        .at(3, P0, TurnStep::Draw)
        .actions(&[advance_to(3, TurnStep::PrecombatMain)]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    for view in views.last().expect("a view") {
        let [fable] = (view.objects.iter())
            .filter(|o| o.name.as_deref() == Some(names::FABLE_OF_THE_MIRROR_BREAKER))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one Fable");
        };
        assert_eq!(fable.saga_chapters, Some(3));
        let lore: Vec<_> = fable.counters.iter().map(|c| (c.kind, c.count)).collect();
        assert_eq!(lore, [(CounterKind::Lore.into(), 2)]);
        let [StackItem::Ability { chapter, text, .. }] = view.stack.as_slice() else {
            panic!("the chapter's ability alone: {:?}", view.stack);
        };
        assert_eq!(*chapter, Some(2));
        assert_eq!(
            text.as_deref(),
            Some("You may discard up to two cards. If you do, draw that many cards.")
        );
    }
}

/// The attack and end-step triggers both show the Mobilize keyword and its printed count.
#[test]
fn both_mobilize_triggers_show_the_same_label() {
    const VOICE: &str = names::VOICE_OF_VICTORY;
    const SCENARIO: Scenario = Scenario::new("Voice of Victory attacks")
        .battlefield(P0, &[VOICE])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(VOICE),
            Resolve,
            advance_to(1, TurnStep::End),
            Resolve,
        ]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    for seat in [0, 1] {
        for index in [0, 2] {
            let trigger = views
                .iter()
                .flat_map(|pair| &pair[seat].events)
                .filter_map(|event| match event {
                    GameEvent::Ability { item, .. } => Some(item),
                    _ => None,
                })
                .find(|item| {
                    matches!(item, StackItem::Ability { name, ability, .. }
                    if name == VOICE && *ability == index)
                });
            let Some(StackItem::Ability { text, .. }) = trigger else {
                panic!("seat {seat} never saw ability {index}");
            };
            assert_eq!(text.as_deref(), Some("Mobilize 2"));
        }
    }
}

/// Crewing Smuggler's Copter: when the ability resolves, the script's crew effect is on the
/// Vehicle, and the one step that makes the Vehicle a creature, the change of its row, also
/// changes its types and its power and toughness.
#[test]
fn a_crewed_vehicle_gets_the_crew_effect_and_changes_in_one_step() {
    const SCENARIO: Scenario = Scenario::new("Smuggler's Copter is crewed")
        .battlefield(P0, &[names::SMUGGLERS_COPTER, names::SOUL_WARDEN])
        .library(P0, &[names::ISLAND; 4])
        .library(P1, &[names::ISLAND; 4])
        .actions(&[ME.activates(names::SMUGGLERS_COPTER, 2), Resolve]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    let copter: ObjectId = views[0][0]
        .objects
        .iter()
        .find(|o| o.name.as_deref() == Some(names::SMUGGLERS_COPTER))
        .expect("the Copter")
        .slot;
    let is_creature = |table: &Table| table.objects[&copter].types.contains(&CardType::Creature);

    // Play each of the seat's scripts over the table the one before left.
    let mut table = Table::of(&views[0][0]);
    let mut crewed = false;
    let mut made_creature = false;
    for seats in &views {
        let script = seats[0].script.as_ref().expect("a script");
        let timings = time_script(script, &table);
        let steps: Vec<_> = script.beats.iter().flatten().collect();
        assert_eq!(steps.len(), timings.len());
        for (step, timing) in steps.iter().zip(&timings) {
            let crew_effect = (timing.effects.iter())
                .find(|effect| effect.name == "crew")
                .map(|effect| effect.on);
            if matches!(
                step.act,
                Act::Vanish {
                    subject: Subject::Ability { .. },
                    ..
                }
            ) {
                crewed = true;
                assert_eq!(
                    crew_effect,
                    Some(Some(Subject::Object { slot: copter })),
                    "the crew effect is on the Vehicle: {step}"
                );
            } else {
                assert_eq!(crew_effect, None, "only crew resolving has it: {step}");
            }
        }
        // The first step after which the Vehicle is a creature.
        let reset = Script {
            reset: script.reset.clone(),
            ..Script::default()
        };
        let mut before = replay(table.clone(), &reset).expect("the reset applies");
        let mut changed = None;
        for step in &steps {
            let was = is_creature(&before);
            before.apply(&step.act).expect("the step plays");
            if !was && is_creature(&before) {
                changed = Some(*step);
            }
        }
        if let Some(step) = changed {
            made_creature = true;
            let Act::Count {
                tally: Tally::Stats { object },
            } = &step.act
            else {
                panic!("the row changes in the step of its power and toughness: {step}");
            };
            assert_eq!(object.slot, copter);
            assert!(object.types.contains(&CardType::Creature));
            let pt = object.pt.expect("a creature has power and toughness");
            assert_eq!((pt.power, pt.toughness), (3, 3));
        }
        table = replay(table, script).expect("the script plays");
    }
    assert!(crewed, "the crew ability resolved");
    assert!(made_creature, "the Vehicle became a creature");
    assert!(is_creature(&table));
}

/// The progress toward a condition that `viewer` is told of the permanent named `card`, in the
/// position `scenario` sets up.
fn progress(scenario: &Scenario, card: &str, viewer: Seat) -> Vec<ConditionProgress> {
    let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, scenario).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    let view = vellum_session::protocol::player_view(
        &table,
        vellum_engine::Observation::new(&state, viewer),
        vellum_session::protocol::Moment::Playing,
        vellum_session::StopsSetting::SMART,
        &[],
    );
    let [object] = (view.objects.iter())
        .filter(|o| o.name.as_deref() == Some(card))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one {card}");
    };
    object.condition_progress.clone()
}

/// Skyknight Squire with two +1/+1 counters is two counters short of "three or more +1/+1
/// counters on it": both seats read 2 of 3.
#[test]
fn counters_on_the_permanent_count_toward_its_condition() {
    const SCENARIO: Scenario = Scenario::new("a Squire with two counters").permanents(
        P0,
        &[Permanent::new(names::SKYKNIGHT_SQUIRE).counters(CounterKind::PlusOne, 2)],
    );
    for viewer in [Seat::P0, Seat::P1] {
        let facts = progress(&SCENARIO, names::SKYKNIGHT_SQUIRE, viewer);
        let [fact] = facts.as_slice() else {
            panic!("one progress entry");
        };
        assert_eq!((fact.count, fact.of), (2, 3));
        assert!(english(&fact.label).contains("+1/+1"), "{:?}", fact.label);
    }
}

/// Wild Nacatl's two bonuses each turn on with one more permanent of a kind: with a Mountain and
/// no Plains, one reads 1 of 1 and the other 0 of 1.
#[test]
fn a_battlefield_count_counts_the_permanents_that_match() {
    const SCENARIO: Scenario = Scenario::new("a Nacatl with a Mountain")
        .battlefield(P0, &[names::WILD_NACATL, names::MOUNTAIN])
        .battlefield(P1, &[names::PLAINS]);
    for viewer in [Seat::P0, Seat::P1] {
        let mut counts: Vec<_> = progress(&SCENARIO, names::WILD_NACATL, viewer)
            .iter()
            .map(|fact| (fact.count, fact.of))
            .collect();
        counts.sort_unstable();
        assert_eq!(counts, [(0, 1), (1, 1)], "{viewer:?}");
    }
}

/// Crypt Feaster's threshold, "seven or more cards in your graveyard", counts only its
/// controller's graveyard, and both seats read 5 of 7, each naming the graveyard as theirs or the opponent's.
#[test]
fn a_zone_count_counts_the_cards_in_the_controllers_zone() {
    const SCENARIO: Scenario = Scenario::new("a Feaster over five cards")
        .battlefield(P0, &[names::CRYPT_FEASTER])
        .graveyard(P0, &[names::ISLAND; 5])
        .graveyard(P1, &[names::ISLAND; 4]);
    for viewer in [Seat::P0, Seat::P1] {
        let facts = progress(&SCENARIO, names::CRYPT_FEASTER, viewer);
        let [fact] = facts.as_slice() else {
            panic!("one progress entry");
        };
        let place = if viewer == Seat::P0 { "your" } else { "their" };
        assert_eq!(english(&fact.label), format!("Cards in {place} graveyard"));
        assert_eq!((fact.count, fact.of), (5, 7));
    }
}

/// Each seat's view of the first player: "you" in theirs, "opponent" in the other's.
fn venturer(seats: &[PlayerView; 2]) -> [&PlayerState; 2] {
    [seats[0].players.you(), seats[1].players.at(Side::OPPONENT)]
}

/// The Undercity's scenario through Forge, Trap!, Archives and the Throne of the Dead Three:
/// both seats see the venturer's dungeon and the room their marker is on while it is in the
/// command zone, and the count of dungeons they have completed once it has left.
#[test]
fn both_seats_see_the_dungeon_and_the_count_of_completed_ones() {
    const ADVENTURER: &str = names::CAVES_OF_CHAOS_ADVENTURER;
    const SCENARIO: Scenario = Scenario::new("the Undercity is completed")
        .hand(P0, &[ADVENTURER])
        .battlefield(P0, &[names::MOUNTAIN; 4])
        .library(
            P0,
            &[
                names::FOREST,
                names::ISLAND,
                Prop::Vanilla,
                Prop::Vanilla,
                Prop::Vanilla,
                Prop::Vanilla,
                Prop::Vanilla,
                Prop::Vanilla,
            ],
        )
        .sideboard(P0, &[names::UNDERCITY])
        .library(P1, &[names::ISLAND; 8])
        .actions(&[
            ME.casts(ADVENTURER),
            Resolve,
            Resolve,
            Resolve,
            Resolve,
            ME.picks_up_to(names::FOREST),
            advance_to(3, TurnStep::Upkeep),
            Resolve,
            // Forge, then Trap!, Archives and the Throne of the Dead Three.
            // The Adventurer is the only creature, so Forge targets it without asking.
            ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
            Resolve,
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(5, TurnStep::Upkeep),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
            ME.targets_player(THEM),
            Resolve,
            advance_to(5, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(7, TurnStep::Upkeep),
            Resolve,
            Resolve,
            advance_to(7, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(9, TurnStep::Upkeep),
            Resolve,
            Resolve,
            ME.controls(Prop::Vanilla, 1),
            advance_to(9, TurnStep::PrecombatMain),
        ]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    let rooms: Vec<[Option<u8>; 2]> = (views.iter())
        .map(|seats| venturer(seats).map(|state| state.dungeon.as_ref().map(|d| d.room)))
        .collect();
    assert!(
        rooms.iter().all(|[mine, theirs]| mine == theirs),
        "both seats see the same room"
    );
    for room in [0, 1, 3, 6, 8] {
        assert!(
            rooms.contains(&[Some(room); 2]),
            "the marker is seen on room {room}: {rooms:?}"
        );
    }
    let dungeon = (views.iter())
        .find_map(|seats| seats[1].players.at(Side::OPPONENT).dungeon.clone())
        .expect("the other seat sees the dungeon");
    assert_eq!(dungeon.name, names::UNDERCITY);
    assert_eq!(dungeon.rooms.len(), 9, "{:?}", dungeon.rooms);
    let last = views.last().expect("views");
    assert_eq!(
        venturer(last).map(|state| (state.dungeon.is_none(), state.completed_dungeons)),
        [(true, 1); 2],
        "the completed dungeon has left, and both seats count it"
    );
    assert_eq!(last[0].players.at(Side::OPPONENT).completed_dungeons, 0);
    assert_eq!(
        venturer(last).map(|state| state.completed_dungeon_names.clone()),
        [
            vec![names::UNDERCITY.to_owned()],
            vec![names::UNDERCITY.to_owned()]
        ],
        "both seats name the completed dungeon"
    );
    assert!(
        last[0]
            .players
            .at(Side::OPPONENT)
            .completed_dungeon_names
            .is_empty()
    );
}

/// Mox Opal's mana ability is activated only with three or more artifacts. Beside one other
/// artifact (and the opponent's, which does not count), both seats read "Metalcraft 2/3".
#[test]
fn a_mana_abilitys_condition_counts_toward_its_ability_word() {
    const SCENARIO: Scenario = Scenario::new("a Mox Opal beside one artifact")
        .battlefield(P0, &[names::MOX_OPAL, Prop::Artifact])
        .battlefield(P1, &[Prop::Artifact]);
    for viewer in [Seat::P0, Seat::P1] {
        let facts = progress(&SCENARIO, names::MOX_OPAL, viewer);
        let [fact] = facts.as_slice() else {
            panic!("one progress entry: {facts:?}");
        };
        assert_eq!(english(&fact.label), "Metalcraft");
        assert_eq!((fact.count, fact.of), (2, 3));
    }
}

/// Thought Monitor costs {6}{U} less {1} for each artifact its owner controls. With two
/// artifacts its owner is told it costs {4}{U}; the opponent, who cannot see the card, is told
/// no cost, and neither is told one for a card whose cost nothing changes.
#[test]
fn a_reduced_cost_is_told_to_the_cards_owner_only() {
    const SCENARIO: Scenario = Scenario::new("a Thought Monitor beside two artifacts")
        .battlefield(P0, &[Prop::Artifact, Prop::Artifact])
        .battlefield(P1, &[Prop::Artifact])
        .hand(P0, &[names::THOUGHT_MONITOR, names::ISLAND]);
    let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, &SCENARIO).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    for viewer in [Seat::P0, Seat::P1] {
        let view = vellum_session::protocol::player_view(
            &table,
            vellum_engine::Observation::new(&state, viewer),
            vellum_session::protocol::Moment::Playing,
            vellum_session::StopsSetting::SMART,
            &[],
        );
        let costs: Vec<_> = (view.objects.iter())
            .filter_map(|object| object.cost.as_deref())
            .collect();
        let expected: &[&str] = if viewer == Seat::P0 { &["{4}{U}"] } else { &[] };
        assert_eq!(costs, expected, "{viewer:?}");
    }
}

/// A creature card whose power and toughness its own ability defines shows the numbers that
/// ability makes now wherever the viewer can see it: Nethergoyf in a graveyard counts the
/// four card types there, and the card in the other player's hand, which a viewer cannot see,
/// is told no numbers. The opponent sees the graveyard card's numbers too.
#[test]
fn a_card_with_defined_power_and_toughness_shows_them_in_public_zones_only() {
    const SCENARIO: Scenario = Scenario::new("Nethergoyf lies in a graveyard")
        .graveyard(
            P0,
            &[
                names::NETHERGOYF,
                names::ISLAND,
                Prop::Instant,
                Prop::Sorcery,
            ],
        )
        .hand(P1, &[names::NETHERGOYF]);
    let views = common::views(&SCENARIO, |_, _, _| {});
    let view = &views.last().expect("a view")[0];
    let pt = |side: &PlayerView, zone: ZoneName, owner: Side| {
        let goyfs: Vec<_> = side
            .objects
            .iter()
            .filter(|o| {
                o.zone == zone && o.owner == owner && o.name.as_deref() == Some(names::NETHERGOYF)
            })
            .collect();
        assert_eq!(goyfs.len(), 1, "one Nethergoyf in {zone:?}");
        goyfs[0].pt
    };
    let numbers = pt(view, ZoneName::Graveyard, Side::YOU).map(|pt| (pt.power, pt.toughness));
    assert_eq!(
        numbers,
        Some((4, 5)),
        "land, instant, sorcery and its own creature type"
    );
    let opponent = &views.last().expect("a view")[1];
    let seen = pt(opponent, ZoneName::Graveyard, Side::OPPONENT).map(|pt| (pt.power, pt.toughness));
    assert_eq!(seen, Some((4, 5)));
    let hidden = view
        .objects
        .iter()
        .find(|o| o.zone == ZoneName::Hand && o.owner == Side::OPPONENT)
        .expect("the opponent's card in hand");
    assert_eq!(hidden.name, None, "the viewer cannot see it");
    assert_eq!(hidden.pt, None, "so it is told no numbers");
}

#[test]
fn a_planeswalkers_off_battlefield_power_and_toughness_follow_card_visibility() {
    use vellum_card::card;
    use vellum_card::prelude::{
        Ability, Amount, CardDef, Condition, Face, LayerSpec, Modification, Objects, Types,
    };
    use vellum_engine::{CardTable, Observation, rederive};
    use vellum_session::StopsSetting;
    use vellum_session::protocol::{Moment, player_view};

    const WALKER_NAME: &str = "Test Walker";
    const LAND_NAME: &str = "Test Land";
    static WALKER: CardDef = card(
        WALKER_NAME,
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::PLANESWALKER)
            .loyalty(3)
            .abilities(&[Ability::static_ability(&LayerSpec {
                affected: Objects::This,
                condition: Some(Condition::Not(&Condition::OnBattlefield(Objects::This))),
                modifications: &[
                    Modification::AddTypes(Types::CREATURE),
                    Modification::SetBasePt(&Amount::Fixed(1), &Amount::Fixed(1)),
                ],
            })])],
    );
    static LAND: CardDef = card(LAND_NAME, &[Face::EMPTY.types(Types::LAND)]);
    static CARDS: CardTable = CardTable::new(&[&WALKER, &LAND]);
    const SCENARIO: Scenario = Scenario::new("View a walker in different zones")
        .hand(P0, &[WALKER_NAME])
        .graveyard(P0, &[WALKER_NAME])
        .exile(P0, &[WALKER_NAME])
        .battlefield(P0, &[WALKER_NAME])
        .library(P0, &[LAND_NAME])
        .library(P1, &[LAND_NAME]);
    let (table, mut state) = vellum_scenario::position(&CARDS, &SCENARIO).unwrap();
    rederive(&mut state, &table).unwrap();
    for seat in [P0, P1] {
        let view = player_view(
            &table,
            Observation::new(&state, seat),
            Moment::Playing,
            StopsSetting::SMART,
            &[],
        );
        for zone in [
            ZoneName::Hand,
            ZoneName::Graveyard,
            ZoneName::Exile,
            ZoneName::Battlefield,
        ] {
            let object = view
                .objects
                .iter()
                .find(|object| object.zone == zone)
                .unwrap();
            let visible = zone != ZoneName::Hand || seat == P0;
            assert_eq!(object.name.is_some(), visible, "{seat:?} {zone:?}");
            assert_eq!(
                object.pt.map(|pt| (pt.power, pt.toughness)),
                (visible && zone != ZoneName::Battlefield).then_some((1, 1)),
                "{seat:?} {zone:?}",
            );
        }
    }
}
