use vellum_cards::CARDS;
use vellum_cards::names::*;
use vellum_engine::card::{Castings, Colors, FaceIx, Subtype};
use vellum_scenario::prelude::*;

const MARIT_LAGE: &str = "Marit Lage";

fn prove(scenario: &Scenario) {
    vellum_scenario::run(&CARDS, scenario).unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn legacy_lands_icetill_replays_wasteland_twice_and_mills_for_three_land_plays() {
    const REPLAY: Scenario = Scenario::new("Explorer and Exploration replay Wasteland twice")
        .battlefield(P0, &[ICETILL_EXPLORER, EXPLORATION])
        .battlefield(P1, &[TAIGA])
        .hand(P0, &[FOREST, MOUNTAIN])
        .graveyard(P0, &[WASTELAND])
        .library(P0, &[ISLAND, PLAINS, SWAMP, FOREST])
        .actions(&[
            ME.plays(FOREST),
            Resolve,
            ME.has_cards(Zone::Graveyard, 2),
            ME.plays(WASTELAND),
            Resolve,
            ME.has_cards(Zone::Graveyard, 2),
            ME.activates(WASTELAND, 1),
            ME.targets(TAIGA),
            Resolve,
            THEM.has(Zone::Graveyard, TAIGA, 1),
            ME.plays(WASTELAND),
            Resolve,
            ME.controls(WASTELAND, 1),
            ME.has_cards(Zone::Graveyard, 3),
            ME.library_top(&[FOREST]),
            ME.deciding(DecisionKind::Priority, 2),
        ]);
    prove(&REPLAY);
}

#[test]
fn legacy_lands_talon_gates_phases_out_a_blocker_or_fizzles_after_discard() {
    const PHASE_BLOCKER: Scenario = Scenario::new("The Gates phase out a blocker during combat")
        .at(2, P0, TurnStep::BeginningOfCombat)
        .battlefield(P0, &[PLAINS, PLAINS, PLAINS, PLAINS, ELVISH_RECLAIMER])
        .battlefield(P1, &[FENCING_ACE])
        .hand(P0, &[TALON_GATES_OF_MADARA])
        .actions(&[
            ME.passes(),
            ME.attacks_with(ELVISH_RECLAIMER),
            ME.activates(TALON_GATES_OF_MADARA, 3),
            Resolve,
            ME.target_count(1),
            ME.targets(FENCING_ACE),
            Resolve,
            THEM.controls(FENCING_ACE, 0),
            advance_to(2, TurnStep::EndOfCombat),
            THEM.life(19),
        ]);
    const PROTECT_TOKEN: Scenario =
        Scenario::new("The Gates protect Marit Lage from Swords to Plowshares")
            .permanents(
                P0,
                &[Permanent::new(DARK_DEPTHS).counters(CounterKind::Ice, 1)],
            )
            .battlefield(P0, &[ISLAND; 7])
            .battlefield(P1, &[PLAINS])
            .hand(P0, &[TALON_GATES_OF_MADARA])
            .hand(P1, &[SWORDS_TO_PLOWSHARES])
            .actions(&[
                ME.activates(DARK_DEPTHS, 1),
                Resolve,
                Resolve,
                ME.token_pt(MARIT_LAGE, 20, 20),
                ME.passes(),
                THEM.casts(SWORDS_TO_PLOWSHARES),
                ME.activates(TALON_GATES_OF_MADARA, 3),
                Resolve,
                ME.target_count(1),
                Resolve,
                ME.controls(MARIT_LAGE, 0),
                ME.life(20),
                advance_to(3, TurnStep::Upkeep),
                ME.token_pt(MARIT_LAGE, 20, 20),
            ]);
    const DISCARD: Scenario = Scenario::new("The Gates cannot enter after leaving the hand")
        .battlefield(P0, &[PLAINS, PLAINS, PLAINS, PLAINS, LIONS_EYE_DIAMOND])
        .hand(P0, &[TALON_GATES_OF_MADARA])
        .actions(&[
            ME.activates(TALON_GATES_OF_MADARA, 3),
            ME.activates(LIONS_EYE_DIAMOND, 0),
            ME.chooses_color(Colors::BLUE),
            Resolve,
            ME.has(Zone::Graveyard, TALON_GATES_OF_MADARA, 1),
            ME.controls(TALON_GATES_OF_MADARA, 0),
            stack(0),
        ]);

    prove(&PHASE_BLOCKER);
    prove(&PROTECT_TOKEN);
    prove(&DISCARD);
}

#[test]
fn legacy_lands_maze_untaps_after_damage_and_can_prevent_both_strikes() {
    const UNTAP: Scenario = Scenario::new("Maze untaps Reclaimer after it deals damage")
        .at(2, P0, TurnStep::BeginningOfCombat)
        .battlefield(P0, &[MAZE_OF_ITH, ELVISH_RECLAIMER])
        .actions(&[
            ME.attacks_with(ELVISH_RECLAIMER),
            advance_to(2, TurnStep::EndOfCombat),
            THEM.life(19),
            ME.activates(MAZE_OF_ITH, 0),
            Resolve,
            ME.tapped(ELVISH_RECLAIMER, 0),
            ME.attacking(ELVISH_RECLAIMER, 1),
            THEM.life(19),
        ]);
    const PREVENT: Scenario =
        Scenario::new("Maze prevents both strikes without removing the attacker")
            .at(2, P1, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[MAZE_OF_ITH])
            .battlefield(P1, &[FENCING_ACE])
            .actions(&[
                THEM.attacks_with(FENCING_ACE),
                ME.activates(MAZE_OF_ITH, 0),
                THEM.attacking(FENCING_ACE, 1),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]);

    prove(&UNTAP);
    prove(&PREVENT);
}

#[test]
fn legacy_lands_yavimaya_grants_green_mana_on_the_battlefield_only() {
    const GREEN_MANA: Scenario = Scenario::new("Four utility lands pay for Icetill Explorer")
        .permanents(
            P0,
            &[
                Permanent::new(YAVIMAYA_CRADLE_OF_GROWTH).tapped(),
                Permanent::new(DARK_DEPTHS).counters(CounterKind::Ice, 10),
                Permanent::new(THE_TABERNACLE_AT_PENDRELL_VALE),
                Permanent::new(MAZE_OF_ITH),
                Permanent::new(GLACIAL_CHASM),
            ],
        )
        .hand(P0, &[ICETILL_EXPLORER])
        .actions(&[
            ME.has_subtype(DARK_DEPTHS, Subtype::Forest, true),
            ME.has_subtype(THE_TABERNACLE_AT_PENDRELL_VALE, Subtype::Forest, true),
            ME.has_subtype(MAZE_OF_ITH, Subtype::Forest, true),
            ME.has_subtype(GLACIAL_CHASM, Subtype::Forest, true),
            ME.casts(ICETILL_EXPLORER),
            Resolve,
            ME.controls(ICETILL_EXPLORER, 1),
            ME.tapped(DARK_DEPTHS, 1),
            ME.tapped(THE_TABERNACLE_AT_PENDRELL_VALE, 1),
            ME.tapped(MAZE_OF_ITH, 1),
            ME.tapped(GLACIAL_CHASM, 1),
        ]);
    prove(&GREEN_MANA);
    let live = vellum_scenario::Live::new(
        &CARDS,
        &Scenario::new("Yavimaya leaves lands in other zones alone")
            .battlefield(P0, &[YAVIMAYA_CRADLE_OF_GROWTH])
            .library(P0, &[DARK_DEPTHS])
            .graveyard(P0, &[MAZE_OF_ITH]),
    )
    .unwrap();
    let state = live.state();
    for &slot in state.library(P0).iter().chain(state.graveyard(P0).iter()) {
        assert!(!state.has_subtype(live.table(), slot, Subtype::Forest));
    }
}

#[test]
fn legacy_lands_cage_blocks_casts_and_creature_entry_but_allows_land_plays() {
    const CAGE: Scenario =
        Scenario::new("Cage stops Hogaak and Zenith but allows Explorer to replay a land")
            .battlefield(P0, &[ICETILL_EXPLORER, ELVISH_RECLAIMER, FOREST, FOREST])
            .battlefield(P1, &[GRAFDIGGERS_CAGE])
            .hand(P0, &[GREEN_SUNS_ZENITH])
            .graveyard(
                P0,
                &[
                    HOGAAK_ARISEN_NECROPOLIS,
                    WASTELAND,
                    PLAINS,
                    ISLAND,
                    SWAMP,
                    MOUNTAIN,
                ],
            )
            .library(P0, &[ISLAND, DRYAD_ARBOR])
            .actions(&[
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: HOGAAK_ARISEN_NECROPOLIS,
                    available: false,
                }),
                ME.plays(WASTELAND),
                Resolve,
                ME.controls(WASTELAND, 1),
                ME.casts(GREEN_SUNS_ZENITH),
                ME.x(0),
                Resolve,
                ME.picks_up_to(DRYAD_ARBOR),
                ME.controls(DRYAD_ARBOR, 0),
                ME.has(Zone::Library, DRYAD_ARBOR, 1),
            ]);
    const CAST_FROM_LIBRARY: Scenario =
        Scenario::new("Cage removes Panglacial Wurm's cast option during a search")
            .battlefield(P0, &[FOREST; 8])
            .battlefield(P1, &[GRAFDIGGERS_CAGE])
            .hand(P0, &[CROP_ROTATION])
            .library(P0, &[PANGLACIAL_WURM, ISLAND])
            .actions(&[
                ME.casts(CROP_ROTATION),
                ME.picks(FOREST),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 2),
                ME.picks_up_to(ISLAND),
                ME.controls(ISLAND, 1),
                ME.has(Zone::Library, PANGLACIAL_WURM, 1),
            ]);

    prove(&CAGE);
    prove(&CAST_FROM_LIBRARY);
}

#[test]
fn legacy_lands_endurance_tucks_before_the_evoke_sacrifice() {
    const SCENARIO: Scenario =
        Scenario::new("Endurance tucks three cards beneath the library before sacrifice")
            .hand(P0, &[ENDURANCE, LIFE_FROM_THE_LOAM])
            .graveyard(P0, &[PLAINS, SWAMP, MOUNTAIN])
            .library(P0, &[ISLAND, FOREST])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: ENDURANCE,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.has(Zone::Exile, LIFE_FROM_THE_LOAM, 1),
                Resolve,
                Action::order_trigger(P0, ENDURANCE, 1),
                ME.target_count(1),
                ME.targets_player(ME),
                Resolve,
                ME.library_top(&[ISLAND, FOREST]),
                ME.has_cards(Zone::Library, 5),
                ME.has_cards(Zone::Graveyard, 0),
                ME.controls(ENDURANCE, 1),
                Resolve,
                ME.has(Zone::Graveyard, ENDURANCE, 1),
            ]);

    prove(&SCENARIO);
    let mut orders = std::collections::BTreeSet::new();
    for seed in 0..8 {
        let scenario = SCENARIO.seed(seed);
        let live = vellum_scenario::Live::new(&CARDS, &scenario).unwrap();
        let mut bottom = Vec::new();
        vellum_scenario::watch(&CARDS, &scenario, |state, _| {
            let library = state.library(P0);
            if library.len() == 5 {
                bottom = library[..3]
                    .iter()
                    .map(|&slot| state.definition_name(live.table(), slot))
                    .collect();
            }
        })
        .unwrap();
        // The original top two were checked by the script. The bottom three must be a
        // permutation of the old graveyard, and changing the seed must change that order.
        let mut cards = bottom.clone();
        cards.sort_unstable();
        assert_eq!(cards, [MOUNTAIN, PLAINS, SWAMP]);
        orders.insert(bottom);
    }
    assert!(orders.len() > 1);
}

#[test]
fn legacy_lands_ghost_quarter_still_searches_when_destruction_fails() {
    const INDESTRUCTIBLE: Scenario =
        Scenario::new("Ghost Quarter cannot destroy Citadel but its controller searches")
            .battlefield(P0, &[GHOST_QUARTER])
            .hand(P0, &[PLAINS])
            .battlefield(P1, &[DARKSTEEL_CITADEL])
            .library(P1, &[ISLAND])
            .actions(&[
                ME.activates(GHOST_QUARTER, 1),
                ME.targets(DARKSTEEL_CITADEL),
                Resolve,
                THEM.controls(DARKSTEEL_CITADEL, 1),
                THEM.yes(),
                THEM.picks_up_to(ISLAND),
                THEM.controls(ISLAND, 1),
                ME.has(Zone::Graveyard, GHOST_QUARTER, 1),
            ]);
    prove(&INDESTRUCTIBLE);
}

#[test]
fn legacy_lands_saga_fetches_skateboard_and_gives_marit_lage_haste() {
    const EQUIP: Scenario =
        Scenario::new("Saga finds Skateboard and a new Marit Lage attacks for 21")
            .at(5, P0, TurnStep::Upkeep)
            .permanents(
                P0,
                &[
                    Permanent::new(URZAS_SAGA).counters(CounterKind::Lore, 2),
                    Permanent::new(DARK_DEPTHS).counters(CounterKind::Ice, 1),
                ],
            )
            .battlefield(P0, &[ISLAND; 4])
            .battlefield(P1, &[FENCING_ACE])
            .life(P1, 30)
            .library(P0, &[PLAINS, SKATEBOARD, MOX_DIAMOND, ISLAND])
            .actions(&[
                advance_to(5, TurnStep::PrecombatMain),
                Resolve,
                ME.picks_up_to(SKATEBOARD),
                ME.targets(FENCING_ACE),
                Resolve,
                THEM.tapped(FENCING_ACE, 1),
                ME.has(Zone::Graveyard, URZAS_SAGA, 1),
                ME.activates(DARK_DEPTHS, 1),
                Resolve,
                Resolve,
                ME.activates(SKATEBOARD, 2),
                Resolve,
                ME.token_pt(MARIT_LAGE, 21, 20),
                advance_to(5, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(MARIT_LAGE),
                advance_to(5, TurnStep::EndOfCombat),
                THEM.life(9),
            ]);
    prove(&EQUIP);
}

/// Under Yavimaya, Cradle of Growth, Talon Gates of Madara makes the {U} only with "{1}, {T}: Add
/// one mana of any color", and Ancient Tomb, the Gates and Wastes pay {2}{U} only with the
/// Tomb's {C}{C}. The payment's search for plans that spend a priced mana ability taps the Tomb
/// for its larger amount only where no plan pays with the smaller, so this payment needs that
/// fallback, and the payability check must count the Tomb as either amount. The oracles cannot
/// replay a priced mana ability that an automatic payment activates, so this is no card scenario.
#[test]
fn legacy_lands_tomb_and_talon_gates_pay_together_under_yavimaya() {
    const PAY: Scenario = Scenario::new("Ancient Tomb's two mana and the Gates' blue pay together")
        .battlefield(P0, &[ANCIENT_TOMB, TALON_GATES_OF_MADARA, WASTES])
        .battlefield(P1, &[YAVIMAYA_CRADLE_OF_GROWTH])
        .hand(P0, &[PROPAGANDA])
        .actions(&[
            ME.casts(PROPAGANDA),
            ME.tapped(ANCIENT_TOMB, 1),
            ME.tapped(TALON_GATES_OF_MADARA, 1),
            ME.tapped(WASTES, 1),
            ME.life(18),
            Resolve,
            ME.controls(PROPAGANDA, 1),
        ]);
    prove(&PAY);
}
