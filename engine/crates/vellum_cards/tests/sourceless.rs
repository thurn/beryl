//! End-to-end verification of every sourceless ability in [`CARDS`]: every room of every
//! dungeon, every ability of every emblem, and every ability of every player designation.
//!
//! Dungeon rooms, emblems, and designations have no source object on the battlefield or stack,
//! so resolving them calls [`Resolution::source`] with `None` and triggers the debug assertion
//! in `Resolution::needed_source` if any instruction requires a source object. Generated card
//! scenarios only venture into a dungeon once (reaching only its topmost room) and do not check
//! coverage of created emblems or designations, so this test walks every room and exercises
//! every emblem and designation ability automatically as the card pool grows.

use std::collections::{BTreeSet, VecDeque};

use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    become_monarch, gain_life, get_emblem, take_initiative, venture, venture_into_undercity, you,
};
use vellum_card::{
    Ability, CardDef, Face, Keywords, LayerSpec, Modification, Objects, PlayerDesignation, Purpose,
    Subtype, Subtypes, Supertypes, TriggerEvent, Types, Words,
};
use vellum_cards::CARDS;
use vellum_engine::coverage::{self, address};
use vellum_engine::ids::Seat;
use vellum_engine::{
    CardTable, Choice, Decision, DecisionKind, Format, GameTable, Opt, Profile, Replay, Scratch,
    State, Step, TurnStep, Zone, apply, next, rederive, view,
};
use vellum_exhaust::invariants;

/// A basic Plains so library searches for basic lands find a card.
static BASIC_LAND: CardDef = vellum_card::definition::card(
    "Sourceless Test Plains",
    &[Face::EMPTY
        .supertypes(Supertypes::BASIC)
        .types(Types::LAND)
        .subtypes(Subtypes::of(&[Subtype::Plains]))],
);

/// A zero-mana creature with every creature type so combat, creature targets, and
/// subtype-filtered emblem static abilities all have a legal creature on either side of the table.
static CREATURE: CardDef = vellum_card::definition::card(
    "Sourceless Test Shapeshifter",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .keywords(Keywords::CHANGELING)
        .power_toughness(2, 2)
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::AddEveryCreatureType],
        })])],
);

/// A zero-mana instant so either player can cast a spell on demand (exercising cast triggers
/// and holding priority).
static INSTANT: CardDef = vellum_card::definition::card(
    "Sourceless Test Instant",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&gain_life(you(), 1))])],
);

/// A test game with the helper cards plus `extra`, started at P0's precombat main phase.
struct Harness {
    table: GameTable,
    state: State,
    scratch: Scratch,
}

impl Harness {
    fn new(
        driver: &'static CardDef,
        extra_cards: &[&'static CardDef],
        sideboard: &[&'static str],
    ) -> Harness {
        let mut all_cards = vec![&BASIC_LAND, &CREATURE, &INSTANT, driver];
        all_cards.extend_from_slice(extra_cards);
        let cards: &'static [&'static CardDef] = Box::leak(all_cards.into_boxed_slice());
        let card_table: &'static CardTable = Box::leak(Box::new(CardTable::new(cards)));
        let deck: &'static [(u8, &'static str)] = Box::leak(
            vec![
                (16, BASIC_LAND.name),
                (16, CREATURE.name),
                (8, INSTANT.name),
                (12, driver.name),
            ]
            .into_boxed_slice(),
        );
        let sb: Vec<(u8, &'static str)> = sideboard.iter().map(|&n| (1, n)).collect();
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            card_table,
            [deck, deck],
            [sb.as_slice(), &[]],
        )
        .expect("sourceless harness table builds");
        let mut state = State::deal(&table, 1, Profile::EXACT).expect("harness deals");
        let mut scratch = Scratch::new();
        loop {
            match next(&mut state, &table, &mut scratch, &mut Replay) {
                Step::Decide(d)
                    if d.kind == DecisionKind::Priority
                        && d.player == Seat::P0
                        && state.turn().active() == Seat::P0
                        && state.turn().step() == TurnStep::PrecombatMain =>
                {
                    break;
                }
                Step::Decide(_) => apply(&mut state, &table, &mut scratch, &mut Replay, Choice(0)),
                Step::Over(o) => panic!("harness game ended during setup: {o:?}"),
            }
        }
        let mut harness = Harness {
            table,
            state,
            scratch,
        };
        harness.seed_board();
        harness
    }

    /// Put a basic land and a Changeling creature on each player's battlefield so creature
    /// targets, permanent targets, combat, and emblem static abilities always have objects.
    fn seed_board(&mut self) {
        for seat in [Seat::P0, Seat::P1] {
            self.give(seat, BASIC_LAND.name, Zone::Battlefield);
            self.give(seat, CREATURE.name, Zone::Battlefield);
        }
        rederive(&mut self.state, &self.table).expect("rederive initial board");
        self.check("initial board");
    }

    fn give(&mut self, owner: Seat, name: &str, to: Zone) -> vellum_engine::ids::Slot {
        let slot = self
            .state
            .library(owner)
            .iter()
            .copied()
            .find(|&slot| self.state.definition_name(&self.table, slot) == name)
            .unwrap_or_else(|| panic!("{owner:?} has no {name} left in library"));
        if self.state.object(slot).zone() != to {
            self.state
                .board()
                .place(slot, to)
                .expect("moving harness card fits");
        }
        slot
    }

    fn check(&self, context: &str) {
        invariants(&self.table, &self.state)
            .unwrap_or_else(|e| panic!("invariants failed ({context}): {e}"));
    }

    fn decide(&mut self) -> Decision {
        match next(&mut self.state, &self.table, &mut self.scratch, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }

    fn choose(&mut self, choice: Choice) {
        apply(
            &mut self.state,
            &self.table,
            &mut self.scratch,
            &mut Replay,
            choice,
        );
    }

    fn pick(&mut self, d: &Decision, pred: impl FnMut(Opt) -> bool, what: &str) {
        let idx = d.candidates.options().position(pred).unwrap_or_else(|| {
            let opts: Vec<_> = d.candidates.options().collect();
            panic!(
                "no option for {what} in {:?} ({:?}): {opts:?}",
                d.kind, d.prompt.purpose
            )
        });
        self.choose(Choice(idx as u16));
    }

    /// Answer any open non-priority decision (choosing `next_room` when a dungeon branches,
    /// and otherwise picking a legal first option), and pass priority until the stack and
    /// pending triggers are empty.
    fn resolve_all(&mut self, next_room: Option<u8>, context: &str) {
        let mut steps = 0usize;
        while !self.state.stack().is_empty() || !self.state.triggers().is_empty() {
            steps += 1;
            assert!(steps < 200, "stuck resolving stack ({context})");
            let d = self.decide();
            match d.kind {
                DecisionKind::Priority => {
                    self.pick(&d, |opt| matches!(opt, Opt::Pass), "pass priority");
                }
                _ if d.prompt.purpose == Purpose::Room => {
                    if let Some(room) = next_room {
                        self.pick(&d, |opt| opt == Opt::Number(room), "planned room");
                    } else {
                        self.choose(Choice(0));
                    }
                }
                _ => self.choose(Choice(0)),
            }
        }
        self.check(context);
    }

    /// Cast `card_name` from `seat`'s hand (moving a copy from library to hand if needed) and
    /// resolve the resulting stack completely.
    fn cast_and_resolve(&mut self, seat: Seat, card_name: &str, next_room: Option<u8>) {
        let already_in_hand = self
            .state
            .hand_by_definition(seat)
            .as_slice()
            .iter()
            .any(|&slot| self.state.definition_name(&self.table, slot) == card_name);
        if !already_in_hand {
            self.give(seat, card_name, Zone::Hand);
        }
        let d = self.decide();
        assert_eq!(d.kind, DecisionKind::Priority);
        assert_eq!(d.player, seat);
        let idx = d
            .candidates
            .options()
            .position(|opt| {
                matches!(
                    opt,
                    Opt::Cast { slot, .. } if self.state.definition_name(&self.table, slot) == card_name
                )
            })
            .unwrap_or_else(|| {
                let opts: Vec<_> = d.candidates.options().collect();
                panic!("no cast option for {card_name} in Priority: {opts:?}")
            });
        self.choose(Choice(idx as u16));
        self.resolve_all(next_room, card_name);
    }

    /// Advance the game until `active`'s `step` (with an empty stack and priority for `active`),
    /// attacking for `attack_for` during the declare attackers step if requested and never
    /// blocking.
    fn advance_to(&mut self, active: Seat, step: TurnStep, attack_for: Option<Seat>) {
        let mut steps = 0usize;
        loop {
            steps += 1;
            assert!(
                steps < 400,
                "stuck advancing to {active:?} {step:?} (now {:?} {:?})",
                self.state.turn().active(),
                self.state.turn().step()
            );
            let d = self.decide();
            if d.kind == DecisionKind::Priority
                && d.player == active
                && self.state.turn().active() == active
                && self.state.turn().step() == step
                && self.state.stack().is_empty()
            {
                self.check("reached step");
                return;
            }
            match d.kind {
                DecisionKind::Priority => {
                    self.pick(&d, |opt| matches!(opt, Opt::Pass), "pass");
                }
                DecisionKind::Attacker if attack_for == Some(d.player) => {
                    // Pick the first attacker option if one is offered, then Done.
                    if let Some(idx) = d
                        .candidates
                        .options()
                        .position(|opt| matches!(opt, Opt::Attack { .. }))
                    {
                        self.choose(Choice(idx as u16));
                    } else if let Some(idx) = d
                        .candidates
                        .options()
                        .position(|opt| matches!(opt, Opt::Done))
                    {
                        self.choose(Choice(idx as u16));
                    } else {
                        self.choose(Choice(0));
                    }
                }
                DecisionKind::Attacker | DecisionKind::Blocker => {
                    if let Some(idx) = d
                        .candidates
                        .options()
                        .position(|opt| matches!(opt, Opt::Done))
                    {
                        self.choose(Choice(idx as u16));
                    } else {
                        self.choose(Choice(0));
                    }
                }
                _ => self.choose(Choice(0)),
            }
        }
    }
}

/// Shortest room-index paths from room 0 that together visit every room of `dungeon`.
/// Any path that is a prefix of a longer path is dropped so each branch is played once.
fn dungeon_paths(dungeon: &'static CardDef) -> Vec<Vec<u8>> {
    let abilities = dungeon.front().abilities;
    let mut rooms: Vec<(&'static str, &'static [&'static str])> = Vec::new();
    for (i, ability) in abilities.iter().enumerate() {
        let Some(trigger) = ability.trigger() else {
            panic!("{}: ability {i} has no trigger", dungeon.name);
        };
        let TriggerEvent::Room(room) = trigger.event else {
            panic!("{}: ability {i} is not a room trigger", dungeon.name);
        };
        rooms.push((room.name, room.leads_to));
    }
    assert!(!rooms.is_empty(), "{}: dungeon has no rooms", dungeon.name);

    let index_of = |name: &str| -> u8 {
        rooms
            .iter()
            .position(|&(n, _)| n == name)
            .unwrap_or_else(|| panic!("{}: unknown room {name}", dungeon.name)) as u8
    };

    let mut shortest: Vec<Option<Vec<u8>>> = vec![None; rooms.len()];
    shortest[0] = Some(vec![0]);
    let mut queue = VecDeque::from([0u8]);
    while let Some(cur) = queue.pop_front() {
        let path = shortest[usize::from(cur)].clone().unwrap();
        for &next_name in rooms[usize::from(cur)].1 {
            let next_ix = index_of(next_name);
            if shortest[usize::from(next_ix)].is_none() {
                let mut next_path = path.clone();
                next_path.push(next_ix);
                shortest[usize::from(next_ix)] = Some(next_path);
                queue.push_back(next_ix);
            }
        }
    }

    let mut paths: Vec<Vec<u8>> = shortest
        .into_iter()
        .enumerate()
        .map(|(i, p)| p.unwrap_or_else(|| panic!("{}: room {i} is unreachable", dungeon.name)))
        .collect();
    // Extend any path that doesn't end at a bottommost room along its first arrow so
    // completion is also exercised, then drop prefixes of longer paths.
    for path in &mut paths {
        while let Some(&first_next) = rooms[usize::from(*path.last().unwrap())].1.first() {
            path.push(index_of(first_next));
        }
    }
    paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut maximal: Vec<Vec<u8>> = Vec::new();
    for path in paths {
        if !maximal.iter().any(|longer| longer.starts_with(&path)) {
            maximal.push(path);
        }
    }
    maximal
}

#[test]
fn every_room_of_every_dungeon_resolves_without_a_source() {
    let dungeons: Vec<&'static CardDef> = CARDS
        .cards()
        .iter()
        .copied()
        .filter(|def| def.front().types.contains(Types::DUNGEON))
        .collect();
    assert!(
        !dungeons.is_empty(),
        "CARDS should contain at least one dungeon"
    );

    for dungeon in dungeons {
        let venture_effect: &'static vellum_card::Effect = if dungeon
            .front()
            .subtypes
            .read(&Words::default())
            .contains(Subtype::Undercity)
        {
            Box::leak(Box::new(venture_into_undercity(you())))
        } else {
            Box::leak(Box::new(venture(you())))
        };
        let abilities: &'static [Ability] =
            Box::leak(vec![Ability::spell().effect(venture_effect)].into_boxed_slice());
        let faces: &'static [Face] = Box::leak(
            vec![
                Face::EMPTY
                    .cost(vellum_card::ManaCost::NONE)
                    .types(Types::SORCERY)
                    .abilities(abilities),
            ]
            .into_boxed_slice(),
        );
        let creating: &'static [&'static CardDef] = Box::leak(vec![dungeon].into_boxed_slice());
        let driver: &'static CardDef = Box::leak(Box::new(
            vellum_card::definition::card("Sourceless Test Venture", faces).creating(creating),
        ));

        coverage::start();
        for path in dungeon_paths(dungeon) {
            let mut harness = Harness::new(driver, &[dungeon], &[dungeon.name]);
            // Keep an instant in hand so P0 retains priority in PrecombatMain between ventures.
            harness.give(Seat::P0, INSTANT.name, Zone::Hand);
            rederive(&mut harness.state, &harness.table).expect("rederive hand");
            // First venture enters room 0; each subsequent venture advances to path[step].
            for (step, &room_ix) in path.iter().enumerate() {
                let planned = (step > 0).then_some(room_ix);
                harness.cast_and_resolve(Seat::P0, driver.name, planned);
            }
            // State-based actions complete the dungeon on the next priority check (CR 704.5t).
            let _ = harness.decide();
            harness.check("dungeon completed");
            assert_eq!(
                harness.state.dungeon_place(Seat::P0).dungeon(),
                0,
                "{}: dungeon should complete at the end of {path:?}",
                dungeon.name
            );
            assert_eq!(
                harness.state.dungeon_place(Seat::P0).completed(),
                1,
                "{}: completed count at the end of {path:?}",
                dungeon.name
            );
            let number = harness.table.dungeon_named(dungeon.name).unwrap();
            assert!(
                harness.state.dungeon_place(Seat::P0).has_completed(number),
                "{}: named dungeon should be completed at the end of {path:?}",
                dungeon.name
            );
        }
        let hits = coverage::take();

        for (i, ability) in dungeon.front().abilities.iter().enumerate() {
            assert!(
                hits.contains(&address(ability)),
                "{}: room ability {i} was not exercised",
                dungeon.name
            );
        }
    }
}

#[test]
fn every_emblem_ability_resolves_without_a_source() {
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut emblems: Vec<&'static CardDef> = Vec::new();
    for &card in CARDS.cards() {
        card.emblems(&mut |emblem| {
            if seen.insert(std::ptr::from_ref(emblem) as usize) {
                emblems.push(emblem);
            }
        });
    }
    assert!(
        !emblems.is_empty(),
        "CARDS should contain at least one emblem"
    );

    for emblem in emblems {
        let effect: &'static vellum_card::Effect = Box::leak(Box::new(get_emblem(you(), emblem)));
        let abilities: &'static [Ability] =
            Box::leak(vec![Ability::spell().effect(effect)].into_boxed_slice());
        let faces: &'static [Face] = Box::leak(
            vec![
                Face::EMPTY
                    .cost(vellum_card::ManaCost::NONE)
                    .types(Types::SORCERY)
                    .abilities(abilities),
            ]
            .into_boxed_slice(),
        );
        let creating: &'static [&'static CardDef] = Box::leak(vec![emblem].into_boxed_slice());
        let driver: &'static CardDef = Box::leak(Box::new(
            vellum_card::definition::card("Sourceless Test Emblem", faces).creating(creating),
        ));

        coverage::start();
        let mut harness = Harness::new(driver, &[], &[]);
        // Give P0 extra cards in hand so cleanup exercises NO_MAXIMUM_HAND_SIZE rule changes.
        for _ in 0..4 {
            harness.give(Seat::P0, BASIC_LAND.name, Zone::Hand);
        }
        rederive(&mut harness.state, &harness.table).expect("rederive hand");
        harness.cast_and_resolve(Seat::P0, driver.name, None);
        assert_eq!(harness.state.player(Seat::P0).emblems().len(), 1);

        // Compute the derived view to exercise emblem static abilities (layers).
        let _ = view(&harness.state, &harness.table, &mut harness.scratch);
        harness.check("emblem view");

        // Cast a spell to exercise cast triggers.
        harness.cast_and_resolve(Seat::P0, INSTANT.name, None);

        // Run through P0's combat, end step, cleanup, P1's turn (with combat damage to P0),
        // and P0's next upkeep/draw/main (exercising draw, step, and combat triggers).
        harness.advance_to(Seat::P1, TurnStep::PrecombatMain, Some(Seat::P0));
        harness.advance_to(Seat::P0, TurnStep::PrecombatMain, Some(Seat::P1));
        let hits = coverage::take();

        for (f, face) in emblem.faces.iter().enumerate() {
            for (i, ability) in face.abilities.iter().enumerate() {
                assert!(
                    hits.contains(&address(ability)),
                    "{}: face {f} ability {i} ({:?}) was not exercised by sourceless.rs",
                    emblem.name,
                    ability.kind()
                );
            }
        }
    }
}

#[test]
fn every_designation_ability_resolves_without_a_source() {
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut designations: Vec<(PlayerDesignation, &'static CardDef)> = Vec::new();
    for &card in CARDS.cards() {
        for &token in card.tokens {
            if let Shape::Designation(designation) = token.shape
                && seen.insert(std::ptr::from_ref(token) as usize)
            {
                designations.push((designation, token));
            }
        }
    }
    assert!(
        !designations.is_empty(),
        "CARDS should contain at least one player designation"
    );

    let undercity = CARDS
        .cards()
        .iter()
        .copied()
        .find(|def| {
            def.front()
                .subtypes
                .read(&Words::default())
                .contains(Subtype::Undercity)
        })
        .expect("Undercity is in CARDS");

    for (designation, def) in designations {
        if def.faces.iter().all(|face| face.abilities.is_empty()) {
            continue;
        }
        let (effect, creating, sideboard): (
            vellum_card::Effect,
            Vec<&'static CardDef>,
            Vec<&'static str>,
        ) = match designation {
            PlayerDesignation::CitysBlessing => unreachable!("no sourceless abilities"),
            PlayerDesignation::Monarch => (become_monarch(you()), vec![def], vec![]),
            PlayerDesignation::Initiative => (
                take_initiative(you()),
                vec![def, undercity],
                vec![undercity.name],
            ),
        };
        let effect: &'static vellum_card::Effect = Box::leak(Box::new(effect));
        let abilities: &'static [Ability] =
            Box::leak(vec![Ability::spell().effect(effect)].into_boxed_slice());
        let faces: &'static [Face] = Box::leak(
            vec![
                Face::EMPTY
                    .cost(vellum_card::ManaCost::NONE)
                    .types(Types::SORCERY)
                    .abilities(abilities),
            ]
            .into_boxed_slice(),
        );
        let creating: &'static [&'static CardDef] = Box::leak(creating.into_boxed_slice());
        let driver: &'static CardDef = Box::leak(Box::new(
            vellum_card::definition::card("Sourceless Test Designation", faces).creating(creating),
        ));

        let extra: Vec<&'static CardDef> = match designation {
            PlayerDesignation::CitysBlessing => unreachable!("no sourceless abilities"),
            PlayerDesignation::Monarch => vec![],
            PlayerDesignation::Initiative => vec![undercity],
        };
        coverage::start();
        let mut harness = Harness::new(driver, &extra, &sideboard);
        harness.cast_and_resolve(Seat::P0, driver.name, None);
        // Advance through P0's end step, P1's turn (P1 attacks P0 to steal the designation),
        // and P0's next precombat main (passing through upkeep).
        harness.advance_to(Seat::P1, TurnStep::PrecombatMain, None);
        harness.advance_to(Seat::P0, TurnStep::PrecombatMain, Some(Seat::P1));
        // Advance one more turn so P1 (who now holds the designation) also hits their upkeep.
        harness.advance_to(Seat::P1, TurnStep::PrecombatMain, None);
        let hits = coverage::take();

        for (f, face) in def.faces.iter().enumerate() {
            for (i, ability) in face.abilities.iter().enumerate() {
                assert!(
                    hits.contains(&address(ability)),
                    "{}: face {f} ability {i} ({:?}) was not exercised by sourceless.rs",
                    def.name,
                    ability.kind()
                );
            }
        }
    }
}
