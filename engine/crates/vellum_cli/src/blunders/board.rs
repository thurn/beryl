//! Rebuilding a game's board from a [`Board`] record, where the incident's replay no longer
//! reproduces its game.

use std::collections::BTreeMap;

use vellum_engine::card::FaceIx;
use vellum_engine::state::{CounterKind, Link, LinkKind, Memo};
use vellum_engine::{CardIx, Format, GameTable, Profile, Seat, Slot, State, TurnStep, Zone};
use vellum_session::with_stops;

use super::entries::Board;
use crate::Catalog;
use crate::game;

pub(super) fn seat(p: u8) -> Result<Seat, String> {
    Seat::try_new(p).ok_or_else(|| format!("no seat {p}"))
}

fn step_named(name: &str) -> Result<TurnStep, String> {
    use TurnStep::{
        BeginningOfCombat, CombatDamage, DeclareAttackers, DeclareBlockers, Draw, End, EndOfCombat,
        FirstStrikeDamage, PostcombatMain, PrecombatMain, Upkeep,
    };
    [
        Upkeep,
        Draw,
        PrecombatMain,
        BeginningOfCombat,
        DeclareAttackers,
        DeclareBlockers,
        FirstStrikeDamage,
        CombatDamage,
        EndOfCombat,
        PostcombatMain,
        End,
    ]
    .into_iter()
    .find(|s| format!("{s:?}") == name)
    .ok_or_else(|| format!("no step {name:?} with priority"))
}

fn counter_named(name: &str) -> Result<CounterKind, String> {
    CounterKind::ALL
        .iter()
        .copied()
        .find(|k| format!("{k:?}") == name)
        .ok_or_else(|| format!("no counter {name:?}"))
}

/// The table of the game `b` was cut from, built from the cards the board names: each
/// player's deck is the cards they own anywhere on it, battlefield, hand, graveyard, exile and
/// library, so a board needs no deck of the game's own to be replayed. A token is made, not
/// drawn, so it is no part of a deck.
pub fn table(catalog: &Catalog, b: &Board) -> Result<GameTable, String> {
    let mut decks: [BTreeMap<&'static str, u8>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut add = |owner: u8, name: &str| {
        let def = catalog
            .cards
            .get(name)
            .ok_or_else(|| format!("no card is named {name:?}"))?;
        let deck = decks
            .get_mut(usize::from(owner))
            .ok_or_else(|| format!("no seat {owner}"))?;
        *deck.entry(def.name).or_default() += 1;
        Ok::<(), String>(())
    };
    for m in b.battlefield.iter().filter(|m| !m.token) {
        add(m.owner, &m.card)?;
    }
    for (owner, side) in (0..).zip(&b.players) {
        let hand = side.hand.iter().map(|h| &h.card);
        let exile = side.exile.iter().map(|x| &x.card);
        for name in hand
            .chain(&side.graveyard)
            .chain(exile)
            .chain(&side.library)
        {
            add(owner, name)?;
        }
    }
    let [first, second] =
        decks.map(|d| d.into_iter().map(|(name, n)| (n, name)).collect::<Vec<_>>());
    GameTable::new(
        Format::CONSTRUCTED,
        catalog.cards,
        [first.as_slice(), second.as_slice()],
    )
    .map_err(|e| format!("the board's cards make no game: {e:?}"))
}

/// Gives `p` the emblems of the cards named. "An emblem is a marker representing an effect from
/// a source that has no physical form." ([CR 114.1](https://yawgatog.com/resources/magic-rules/#R1141))
fn give_emblems(s: &mut State, t: &GameTable, p: Seat, names: &[String]) -> Result<(), String> {
    for name in names {
        let card: CardIx = t
            .index_named(name)
            .ok_or_else(|| format!("no card makes the emblem {name}"))?;
        s.board()
            .add_emblem(p, card)
            .map_err(|_| "a zone is full".to_owned())?;
    }
    Ok(())
}

/// The state `b` describes, in the game of `t`, as `vellum_scenario` arranges its setups:
/// every card starts in its owner's library and moves to its zone.
#[allow(clippy::too_many_lines)] // A few lines per zone of the board, in order.
pub fn arrange(t: &GameTable, b: &Board) -> Result<State, String> {
    let profile = with_stops(Profile::SMART, b.stops, seat(b.human)?);
    let mut s = State::new(t, b.seed, profile).map_err(|e| e.to_string())?;
    s.board()
        .begin_at(b.turn, seat(b.active)?, step_named(&b.step)?);
    let full = |_| "a zone is full".to_owned();
    let from_library = |s: &State, p: Seat, name: &str| {
        s.library(p)
            .iter()
            .copied()
            .find(|&slot| s.name(t, slot) == name)
            .ok_or_else(|| format!("player {}'s deck has no {name} left", p.get()))
    };
    for (p, side) in [Seat::P0, Seat::P1].into_iter().zip(&b.players) {
        s.board().set_life(p, side.life);
        give_emblems(&mut s, t, p, &side.emblems)?;
        for h in &side.hand {
            let slot = from_library(&s, p, &h.card)?;
            s.board().place(slot, Zone::Hand).map_err(full)?;
            s.board().set_known(game::across(t, p)?, slot, h.shown);
        }
    }
    let mut slots: Vec<Slot> = Vec::with_capacity(b.battlefield.len());
    for m in &b.battlefield {
        let owner = seat(m.owner)?;
        let face = match m.face {
            0 => FaceIx::FRONT,
            1 => FaceIx::BACK,
            255 => FaceIx::DOWN,
            f => return Err(format!("no face {f}")),
        };
        let slot = if m.token {
            let card: CardIx = t
                .index_named(&m.card)
                .ok_or_else(|| format!("no card makes a {}", m.card))?;
            let token = s.board().place_token(owner, card, face, &[]);
            token.map_err(full)?
        } else {
            let slot = from_library(&s, owner, &m.card)?;
            s.board().place(slot, Zone::Battlefield).map_err(full)?;
            s.board().set_face(slot, face);
            slot
        };
        s.board().set_controller(slot, seat(m.controller)?);
        s.board().set_tapped(slot, m.tapped);
        s.board().set_sick(slot, m.sick);
        s.board().set_damage(slot, m.damage);
        for (kind, n) in &m.counters {
            let kind = counter_named(kind)?;
            s.board().set_counters(slot, kind, *n).map_err(full)?;
        }
        slots.push(slot);
    }
    let permanent = |i: u16| {
        slots
            .get(usize::from(i))
            .copied()
            .ok_or_else(|| format!("no permanent {i}"))
    };
    for (m, &slot) in b.battlefield.iter().zip(&slots) {
        if let Some(i) = m.attached_to {
            s.board().attach(slot, permanent(i)?);
        }
    }
    for (p, side) in [Seat::P0, Seat::P1].into_iter().zip(&b.players) {
        // Top first: the last placed is on top.
        for name in side.graveyard.iter().rev() {
            let slot = from_library(&s, p, name)?;
            s.board().place(slot, Zone::Graveyard).map_err(full)?;
        }
        for x in &side.exile {
            let slot = from_library(&s, p, &x.card)?;
            s.board().place(slot, Zone::Exile).map_err(full)?;
            if let Some(i) = x.with {
                let with = Memo::linked(LinkKind::ExiledWith, s.object_ref(permanent(i)?));
                s.board().remember(slot, with).map_err(full)?;
            }
            if let Some(i) = x.until {
                let until = Memo::ExiledUntil(Link::to(s.object_ref(permanent(i)?)));
                s.board().remember(slot, until).map_err(full)?;
            }
        }
        let mut order: Vec<Slot> = Vec::with_capacity(side.library.len());
        for name in &side.library {
            let slot = s
                .library(p)
                .iter()
                .copied()
                .find(|&slot| s.name(t, slot) == *name && !order.contains(&slot))
                .ok_or_else(|| format!("player {}'s library holds no more {name}", p.get()))?;
            order.push(slot);
        }
        if order.len() != s.library(p).len() {
            return Err(format!(
                "player {}'s library lists {} cards of {}",
                p.get(),
                order.len(),
                s.library(p).len()
            ));
        }
        s.board().order_library(p, &order);
    }
    Ok(s)
}
