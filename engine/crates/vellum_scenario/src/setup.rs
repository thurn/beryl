//! A scenario's starting position (architecture §17.1): every card starts in its owner's
//! library, in slots numbered as [`Slots`] says, and moves to its zone.

use vellum_engine::card::{CardShape, FaceIx};
use vellum_engine::rng::SplitMix64;
use vellum_engine::state::LinkKind;
use vellum_engine::state::{CounterKind, Memo, Tracker};
use vellum_engine::table::Capability;
use vellum_engine::{
    CardId, CardTable, Choice, DecisionKind, Format, GameTable, Large, LargeCardIx, Layout, Opt,
    Profile, Replay, Scratch, Seat, State, Step, Zone, apply, next,
};
use vellum_scenario_types::{FILLER_LIBRARY, PlayerSetup};

use crate::{Failure, Scenario};

/// How a scenario's setup numbers each deck's slots. Slot numbers are public handles that
/// say nothing about a card (architecture §13), so a scenario must play out the same under
/// every numbering: a rule that reads one is an engine bug (docs/bugs.md has several).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slots {
    /// As [`State::new`] deals them.
    #[default]
    Dealt,
    /// Last first.
    Reversed,
    /// Shuffled, by a fixed seed.
    Shuffled,
}

impl Slots {
    pub const ALL: [Slots; 3] = [Slots::Dealt, Slots::Reversed, Slots::Shuffled];

    /// Renumbers the deck slots of a game that has yet to begin.
    fn apply<L: Layout>(self, s: &mut State<L>) {
        match self {
            Slots::Dealt => {}
            Slots::Reversed => s.board().reverse_deck_slots(),
            Slots::Shuffled => {
                let mut rng = SplitMix64::new(0x510f_5eed);
                s.board().renumber_deck_slots(|slots| rng.shuffle(slots));
            }
        }
    }
}

/// A scenario's starting position and the table it is played on, for tests that drive the
/// engine themselves from a hand-built position, such as the agents'. Its actions are not
/// run.
pub fn position(
    cards: &'static CardTable,
    scenario: &Scenario,
) -> Result<(GameTable, State), Failure> {
    setup(cards, scenario, Slots::Dealt)
}

/// A scenario's starting position as [`position`] gives it, with its slots numbered as
/// `slots` says.
pub(crate) fn setup(
    cards: &'static CardTable,
    scenario: &Scenario,
    slots: Slots,
) -> Result<(GameTable, State), Failure> {
    let t = table(cards, scenario)?;
    let s = State::new(&t, scenario.setup.seed, Profile::EXACT)
        .map_err(|error| setup_failure(scenario, error.to_string()))?;
    let s = arrange(&t, s, scenario, slots)?;
    Ok((t, s))
}

/// Starts in Small if the deal fits, the cards cannot start a subgame and none records the mana
/// spent on an ability's X, which only Large holds ([`Capability::SpentOnX`]). A game in a
/// session widens into Large as it runs out of room; a scenario starts there, so it can inspect
/// decisions in a subgame or after an activation that records mana.
pub fn with_layout<T, Context>(
    cards: &'static CardTable,
    scenario: &Scenario,
    slots: Slots,
    context: Context,
    small: impl FnOnce(GameTable, State, Context) -> Result<T, Failure>,
    large: impl FnOnce(GameTable, State<Large>, Context) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let t = table(cards, scenario)?;
    let seed = scenario.setup.seed;
    if !has_subgame_card(&t)
        && !t.can(Capability::SpentOnX)
        && let Ok(s) = State::new(&t, seed, Profile::EXACT)
    {
        let s = arrange(&t, s, scenario, slots)?;
        small(t, s, context)
    } else {
        let s = State::<Large>::deal(&t, seed, Profile::EXACT)
            .map_err(|error| setup_failure(scenario, error.to_string()))?;
        let s = arrange(&t, s, scenario, slots)?;
        large(t, s, context)
    }
}

fn has_subgame_card(table: &GameTable) -> bool {
    table.indices::<LargeCardIx>().any(|card| {
        table.def(card).faces.iter().any(|face| {
            face.abilities
                .iter()
                .any(vellum_engine::card::Ability::starts_subgame)
        })
    })
}

fn setup_failure(scenario: &Scenario, message: String) -> Failure {
    Failure {
        scenario: scenario.name,
        action: None,
        message,
    }
}

fn table(cards: &'static CardTable, scenario: &Scenario) -> Result<GameTable, Failure> {
    let (format, decks) = if let Some(shared) = scenario.setup.shared {
        for p in &scenario.setup.players {
            if !p.graveyard.is_empty() || p.library != FILLER_LIBRARY {
                return Err(setup_failure(
                    scenario,
                    "a shared setup leaves each player's library and graveyard unset".to_owned(),
                ));
            }
        }
        let shared_deck = player_owned_cards(&scenario.setup.players[0])
            .chain(player_owned_cards(&scenario.setup.players[1]))
            .chain(shared.library.iter().copied())
            .chain(shared.graveyard.iter().copied())
            .map(|name| (1, name))
            .collect();
        (Format::SHARED_DECK, [shared_deck, Vec::new()])
    } else {
        (Format::CONSTRUCTED, decks(scenario))
    };
    let sideboards = scenario.setup.players.map(|p| {
        p.sideboard
            .iter()
            .map(|&name| (1, name))
            .collect::<Vec<_>>()
    });
    let mut table = GameTable::with_sideboards(
        format,
        cards,
        decks.each_ref().map(Vec::as_slice),
        sideboards.each_ref().map(Vec::as_slice),
    )
    .map_err(|error| setup_failure(scenario, format!("{error:?}")))?;
    if scenario
        .setup
        .players
        .iter()
        .any(|p| !p.counters.is_empty())
    {
        table.enable_starting_player_counters();
    }
    Ok(table)
}

fn player_owned_cards(p: &PlayerSetup) -> impl Iterator<Item = &'static str> + '_ {
    p.hand
        .iter()
        .chain(p.battlefield)
        .chain(p.permanents.iter().filter(|b| !b.token).map(|b| &b.card))
        .chain(p.permanents.iter().flat_map(|b| b.exiled_with))
        .chain(p.exile)
        .copied()
}

fn player_cards(p: &PlayerSetup) -> impl Iterator<Item = &'static str> + '_ {
    player_owned_cards(p)
        .chain(p.graveyard.iter().copied())
        .chain(p.library.iter().copied())
}

/// Every card the setup names, by owner: the decks the game is built from.
fn decks(scenario: &Scenario) -> [Vec<(u8, &'static str)>; 2] {
    scenario
        .setup
        .players
        .map(|p| player_cards(&p).map(|name| (1, name)).collect())
}

/// The setup's position: every card starts in its owner's library and moves to its zone.
fn arrange<L: Layout>(
    t: &GameTable,
    mut s: State<L>,
    scenario: &Scenario,
    slots: Slots,
) -> Result<State<L>, Failure> {
    let setup = &scenario.setup;
    let shared = setup.shared.is_some();
    slots.apply(&mut s);
    if setup.turn > 0 {
        s.board().begin_at(setup.turn, setup.active, setup.step);
        if t.can(vellum_engine::table::Capability::TurnStructure) {
            s.plan_from_current_step(t.format()).map_err(|_| {
                setup_failure(scenario, "the initial turn plan is full".to_string())
            })?;
        }
    }
    let full = |_| setup_failure(scenario, "a zone is full".to_string());
    for (p, player) in Seat::BOTH.into_iter().zip(&setup.players) {
        s.board().set_life(p, L::Life::from(player.life));
        for counter in player.counters {
            s.add_player_counters(p, counter.kind, L::Count::from(counter.count))
                .map_err(|_| {
                    setup_failure(scenario, "starting player counters do not fit".into())
                })?;
        }
        for &name in player.hand {
            let slot = library_slot(&s, t, p, name);
            if shared {
                s.claim(slot, p);
            }
            s.board().place(slot, Zone::Hand).map_err(full)?;
        }
        for b in player.all_permanents() {
            place_permanent(&mut s, t, scenario, p, b, shared)?;
        }
        // Top first: the last placed is on top.
        if !shared {
            for &name in player.graveyard.iter().rev() {
                let slot = library_slot(&s, t, p, name);
                s.board().place(slot, Zone::Graveyard).map_err(full)?;
            }
        }
        for &name in player.exile {
            let slot = library_slot(&s, t, p, name);
            if shared {
                s.claim(slot, p);
            }
            s.board().place(slot, Zone::Exile).map_err(full)?;
        }
        if !shared {
            order_library_from(&mut s, t, p, player.library);
        }
        if let Some(card) = player.companion {
            let index = s
                .companion_choices(t, p)
                .find(|&(_, c)| t.def(c).name == card)
                .map(|(index, _)| index)
                .ok_or_else(|| {
                    setup_failure(
                        scenario,
                        format!(
                            "{card} is not a companion this deck may reveal: it must be in the \
                             sideboard, and the deck must fulfill its companion condition"
                        ),
                    )
                })?;
            s.reveal_companion(p, index);
        }
    }
    if let Some(shared_setup) = setup.shared {
        // Top first: the last placed is on top.
        for &name in shared_setup.graveyard.iter().rev() {
            let slot = library_slot(&s, t, Seat::P0, name);
            s.board().place(slot, Zone::Graveyard).map_err(full)?;
        }
        order_library_from(&mut s, t, Seat::P0, shared_setup.library);
    }
    if setup.turn == 0 {
        s.board().set_flip_winner(setup.active);
        let mut x = Scratch::new();
        let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) else {
            return Err(setup_failure(
                scenario,
                "pregame setup expected PlayOrDraw decision".to_owned(),
            ));
        };
        debug_assert_eq!(d.kind, DecisionKind::PlayOrDraw);
        let play = (0..d.len())
            .map(|i| Choice(u16::try_from(i).expect("choice fits in u16")))
            .find(|&c| d.candidates.option(c) == Some(Opt::Play))
            .expect("PlayOrDraw offers Play");
        apply(&mut s, t, &mut x, &mut Replay, play);
    }
    Ok(s)
}

fn place_permanent<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    scenario: &Scenario,
    p: Seat,
    b: vellum_scenario_types::Permanent,
    shared: bool,
) -> Result<(), Failure> {
    let full = |_| setup_failure(scenario, "a zone is full".to_string());
    let slot = if b.token {
        s.board()
            .place_token(
                p,
                token_index(t, b.card).map_err(|message| setup_failure(scenario, message))?,
                b.face,
                &[],
            )
            .map_err(full)?
    } else {
        let slot = library_slot(s, t, p, b.card);
        if shared {
            s.claim(slot, p);
        }
        s.board().place(slot, Zone::Battlefield).map_err(full)?;
        s.board().set_face(slot, b.face);
        slot
    };
    if b.face == FaceIx::BACK && s.copiable(slot).shape(t) == CardShape::Flip {
        let permanent = s.permanent_at(slot).expect("a permanent in the scenario");
        s.flip_permanent(permanent, true);
    }
    s.board().set_tapped(slot, b.tapped);
    s.board().set_sick(slot, b.sick);
    // A scenario's permanents entered the battlefield the turn it begins in, as its
    // setup has always had them: a permanent whose abilities are faster that turn
    // may use them so, and the scripts recorded from scenarios stop where it may.
    let permanent = s.permanent_at(slot).expect("a permanent in the scenario");
    s.track(t, Tracker::EnteredThisTurn, permanent);
    // CR 306.5b: a planeswalker "enters with a number of loyalty counters on it equal
    // to its printed loyalty number."
    let printed = s.copiable(slot).turned(t, b.face).face(t).loyalty;
    let counters = b
        .counters
        .map(|c| (c.kind, c.count))
        .or(printed.map(|n| (CounterKind::Loyalty, n)));
    if let Some((kind, n)) = counters {
        s.board()
            .set_counters(slot, kind, L::Count::from(n))
            .map_err(full)?;
    }
    for &name in b.exiled_with {
        let card = library_slot(s, t, p, name);
        if shared {
            s.claim(card, p);
        }
        s.board().place(card, Zone::Exile).map_err(full)?;
        let with = Memo::linked(LinkKind::ExiledWith, s.object_ref(slot));
        s.board().remember(card, with).map_err(full)?;
    }
    Ok(())
}

fn order_library_from<L: Layout>(s: &mut State<L>, t: &GameTable, player: Seat, names: &[&str]) {
    let mut order = Vec::new();
    for &name in names {
        let slot = s
            .library(player)
            .iter()
            .copied()
            .find(|&slot| matches_name(s, t, slot, name) && !order.contains(&slot))
            .expect("the library holds the cards it lists");
        order.push(slot);
    }
    s.board().order_library(player, &order);
}

/// The game index of the token named `name`: one a card of the decks creates.
fn token_index<C: CardId>(t: &GameTable, name: &str) -> Result<C, String> {
    t.index_named(name)
        .ok_or_else(|| format!("no card of the setup creates a {name}"))
}

/// A slot in `player`'s library holding the card `name`. The decks are built from the setup,
/// so there is always one.
fn library_slot<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, name: &str) -> L::Slot {
    s.library(player)
        .iter()
        .copied()
        .find(|&slot| matches_name(s, t, slot, name))
        .expect("the deck holds every card the setup names")
}

/// Setup accepts the registry name as well as the card's name in the game.
fn matches_name<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot, name: &str) -> bool {
    s.definition_name(t, slot) == name || s.name(t, slot) == name
}
