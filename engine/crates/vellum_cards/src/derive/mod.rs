//! Generated scenarios for the cards built only from library effects: "Library
//! effects carry hand-written scenarios; a card built only from them gets generated
//! scenarios."
//!
//! A card's are read from its definition and played, never written, and no seed decides what
//! they cover. Each starts from one of a few positions built from basic lands, the designated
//! props ([`crate::props`]) and the card itself ([`position`]): the card in its owner's hand,
//! on the battlefield (either face up), in the graveyard, or as the mana that pays for a prop.
//! From each, every way the card can be played at its owner's first priority in the main phase
//! opens a scenario (cast with each set of its casting options, played as a land, each ability
//! activated), as does each of those in response to a spell where it had none, and each event
//! its triggered abilities wait for that the position can bring about: an attack, a step, a
//! spell cast ([`play`]). Event recipes add just the hand or battlefield cards they need.
//! They can take actions on either player's turn, including drawing, discarding, and
//! interacting with a source on the battlefield, in a graveyard or in exile ([`recipe`]).
//!
//! Every question asked on the way (a target, a mode, a "may", an "unless", a payment, an
//! attacker or a blocker) gets each answer the scenario vocabulary can give it: the first run
//! of an opening takes each question's first answer, and each answer a run passed over is
//! taken by a later run that follows it to that question, unless an earlier run gave the same
//! question that answer. So every answer of every question is taken once, in the context that
//! asked it, with no product of them all.
//!
//! The runs are played through [`Live`](vellum_scenario::Live), so each script replays as
//! written in the strict runner; the dump adds each one's final snapshot for the oracles to
//! compare (architecture §17.2). A card with a Rust body gets none: [`custom`] lists them.

use std::collections::{BTreeSet, VecDeque};
use std::sync::OnceLock;

use vellum_engine::card::{Behavior, CardDef};
use vellum_engine::{CardTable, DecisionKind};
use vellum_scenario::{Action, Counters, Scenario};

use crate::CARDS;

mod dice;
mod play;
mod position;
mod recipe;
mod touch;
mod witness;

use play::{Answers, Walk, openings, walk};
use position::{
    Place, early, preamble, start, with_filter_partners, with_graveyard_payment,
    with_object_payment,
};
use witness::{Witness, witnesses};

/// What every generated scenario's name starts with, which the oracles' report marks them by.
pub const PREFIX: &str = "generated";

/// The most runs one opening plays, a bound on what a card with many questions adds to the
/// tests and the oracle lane. The queued answers past it count toward [`Generated::cut`].
const MOST_RUNS: usize = 16;

/// One card's generated scenarios.
pub struct Generated {
    pub scenarios: Vec<Scenario>,
    /// The runs that could not be played, each with why: a bug in the generator or the
    /// runner.
    pub failures: Vec<String>,
    /// How many answers [`MOST_RUNS`] left untaken.
    pub cut: usize,
}

/// Every card with a Rust body anywhere on its faces or its tokens: none of these gets
/// generated scenarios, as nothing can read what its body does.
pub fn custom() -> Vec<&'static str> {
    CARDS
        .cards()
        .iter()
        .filter(|def| has_custom_body(def))
        .map(|def| def.name)
        .collect()
}

fn has_custom_body(def: &CardDef) -> bool {
    std::iter::once(def)
        .chain(def.tokens.iter().copied())
        .flat_map(|d| d.faces)
        .flat_map(|face| face.abilities.iter().chain(face.grants))
        .any(|a| matches!(a.body(), Behavior::Custom(_)))
}

/// Every card's generated scenarios but those of [`custom`], by card name, in the order of
/// [`CARDS`], generated once, the cards shared among threads. It refuses a card a run of
/// which could not be played.
pub fn all() -> &'static [(&'static str, &'static [Scenario])] {
    static ALL: OnceLock<Vec<(&'static str, &'static [Scenario])>> = OnceLock::new();
    ALL.get_or_init(|| {
        let defs: Vec<&'static CardDef> = CARDS
            .cards()
            .iter()
            .copied()
            .filter(|def| !has_custom_body(def))
            .collect();
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let chunk = defs.len().div_ceil(threads).max(1);
        let generated: Vec<(&'static CardDef, Generated)> = std::thread::scope(|scope| {
            let handles: Vec<_> = defs
                .chunks(chunk)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|&def| (def, for_card(def)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().expect("generation panicked"))
                .collect()
        });
        generated
            .into_iter()
            .map(|(def, generated)| {
                assert!(
                    generated.failures.is_empty(),
                    "{}: generated runs that could not be played:\n{}",
                    def.name,
                    generated.failures.join("\n")
                );
                (def.name, &*Vec::leak(generated.scenarios))
            })
            .collect()
    })
}

/// Where the scenarios of `def` start: each place of [`Place::of`], and each place the card is
/// played from again with each of its witnesses. A witness's prelude is played in the main
/// phase, so a place whose scenarios start before it, or where the card pays for another
/// spell, gets none, and neither does a witness that names the card itself.
fn positions(
    def: &'static CardDef,
    witnesses: &[&'static Witness],
) -> Vec<(Place, Option<&'static Witness>)> {
    let mut out = Vec::new();
    for place in Place::of(def) {
        out.push((place, None));
        if matches!(place, Place::Mana(..)) || early(def, place) {
            continue;
        }
        for &witness in witnesses {
            let names_card = witness.hand.contains(&def.name)
                || witness.theirs_graveyard.contains(&def.name)
                || witness
                    .mine
                    .iter()
                    .chain(witness.theirs)
                    .any(|p| p.card == def.name);
            if !names_card {
                out.push((place, Some(witness)));
            }
        }
    }
    out
}

/// `def`'s generated scenarios.
pub fn for_card(def: &'static CardDef) -> Generated {
    for_card_with(&CARDS, def)
}

pub(super) fn for_card_with(cards: &'static CardTable, def: &'static CardDef) -> Generated {
    let mut generated = Generated {
        scenarios: Vec::new(),
        failures: Vec::new(),
        cut: 0,
    };
    let mut generator = Generator {
        cards,
        def,
        counters: recipe::counter_payment_setup(def),
        generated: &mut generated,
    };
    if def
        .faces
        .first()
        .is_some_and(|face| face.types.contains(vellum_card::Types::DUNGEON))
    {
        generator.dungeon();
        return generated;
    }
    let witnesses = witnesses(def);
    for (place, witness, rolled) in dice::with_rolls(def, positions(def, &witnesses)) {
        // Playing the same actions from a witness can exercise a different ability.
        let mut seen = BTreeSet::new();
        let start = dice::rolling(&start(def, place, witness), rolled);
        let preamble = preamble(def, place);
        let prelude = witness.map_or(&[][..], |w| w.prelude);
        let mut words = match witness {
            Some(w) => format!("{} {}", place.words(), w.words),
            None => place.words(),
        };
        if let Some(result) = rolled {
            words = format!("{words} rolling {result}");
        }
        for (label, stimuli) in openings(cards, def, place, &start, prelude, &preamble) {
            let label = format!("{label} {words}");
            if generator.opening(place, &start, prelude, &label, &stimuli, &mut seen) {
                break;
            }
        }
    }
    for opening in &recipe::openings(def) {
        generator.play_recipe(opening);
    }
    for place in Place::of(def) {
        let base = start(def, place, None);
        let payment = with_graveyard_payment(def, place, &base);
        let filtered = with_filter_partners(def, place, payment.as_ref().unwrap_or(&base));
        for (start, detail) in [
            (
                with_object_payment(def, place, payment.as_ref().unwrap_or(&base)),
                "object payment",
            ),
            (payment, "graveyard payment"),
            (filtered, "filter partners"),
        ] {
            if let Some(start) = start {
                let mut seen = BTreeSet::new();
                for (label, stimuli) in
                    openings(cards, def, place, &start, &[], &preamble(def, place))
                {
                    let label = format!("{label} {} with {detail}", place.words());
                    generator.opening(place, &start, &[], &label, &stimuli, &mut seen);
                }
            }
        }
    }
    // Oracle exporter gaps refer to existing generated scenarios by number.
    for opening in recipe::stack_openings(def)
        .into_iter()
        .chain(recipe::spent_mana_openings(def))
        .chain(recipe::priced_mana_openings(def))
    {
        generator.play_recipe(&opening);
    }
    generated
}

struct Generator<'a> {
    cards: &'static CardTable,
    def: &'static CardDef,
    counters: [&'static [Counters]; 2],
    generated: &'a mut Generated,
}

impl Generator<'_> {
    /// Play a dungeon's rooms from the cards that venture into it. A dungeon is never in a
    /// hand or on the stack: a player brings it into the command zone from outside the game
    /// by venturing into it (CR 309.2a), so no scenario can cast or play it.
    /// Each card that lists the dungeon among the cards it creates is played instead, from
    /// each of its own places and openings, with the dungeon in its owner's sideboard as a
    /// real game has it. A run is kept only where one of the dungeon's rooms went on the
    /// stack.
    fn dungeon(&mut self) {
        let dungeon = self.def;
        let venturers = self.cards.cards().iter().copied().filter(|card| {
            card.tokens.iter().any(|&t| std::ptr::eq(t, dungeon)) && !has_custom_body(card)
        });
        for venturer in venturers {
            for place in Place::of(venturer) {
                if matches!(place, Place::Mana(..)) {
                    continue;
                }
                let mut start = start(venturer, place, None);
                start.setup.players[0].sideboard = Vec::leak(vec![dungeon.name]);
                let start = start.interaction(Vec::leak(
                    start
                        .interaction
                        .iter()
                        .copied()
                        .chain([venturer.name])
                        .collect(),
                ));
                let mut seen = BTreeSet::new();
                let preamble = preamble(venturer, place);
                for (label, stimuli) in
                    openings(self.cards, venturer, place, &start, &[], &preamble)
                {
                    let label = format!("{label} {} by {}", place.words(), venturer.name);
                    self.opening(place, &start, &[], &label, &stimuli, &mut seen);
                }
            }
        }
    }

    fn play_recipe(&mut self, opening: &recipe::Opening) {
        self.opening(
            opening.place,
            &opening.start,
            &[],
            &opening.label,
            &opening.stimuli,
            &mut BTreeSet::new(),
        );
    }

    /// Play one opening and its alternate answers. Return whether a mana opening has
    /// already shown the source paying for a spell.
    fn opening(
        &mut self,
        place: Place,
        start: &Scenario,
        prelude: &[Action],
        label: &str,
        stimuli: &[play::Stimulus],
        seen: &mut BTreeSet<String>,
    ) -> bool {
        if self.play_opening(place, start, prelude, label, stimuli, seen) {
            return true;
        }
        if matches!(place, Place::Mana(..)) || self.counters.iter().all(|c| c.is_empty()) {
            return false;
        }
        let mut start = *start;
        for (setup, counters) in start.setup.players.iter_mut().zip(self.counters) {
            setup.counters = counters;
        }
        self.play_opening(
            place,
            &start,
            prelude,
            &format!("{label} with player counters"),
            stimuli,
            seen,
        )
    }

    fn play_opening(
        &mut self,
        place: Place,
        start: &Scenario,
        prelude: &[Action],
        label: &str,
        stimuli: &[play::Stimulus],
        seen: &mut BTreeSet<String>,
    ) -> bool {
        // The runs still to play, each a walk to go on with and the answer it is to give
        // the question it stopped at, and the answers some run gave or will give.
        let mut pending: VecDeque<(Walk, Option<usize>)> = VecDeque::new();
        match Walk::new(self.cards, start, prelude) {
            Ok(first) => pending.push_back((first, None)),
            Err(e) => self.generated.failures.push(format!("{label}: {e}")),
        }
        let mut taken = Answers::new();
        let mut runs = 0;
        while let Some((from, answer)) = pending.pop_front() {
            if runs == MOST_RUNS {
                self.generated.cut += pending.len() + 1;
                break;
            }
            runs += 1;
            let mut branches = Vec::new();
            let run = match walk(self.def, stimuli, from, answer, &mut taken, &mut branches) {
                Ok(walked) => walked.finish(self.def, place),
                Err(e) => {
                    self.generated.failures.push(format!("{label}: {e}"));
                    break;
                }
            };
            if !matches!(place, Place::Mana(..)) {
                pending.extend(branches.into_iter().map(|(w, answer)| (w, Some(answer))));
            }
            // A block among several attackers, which neither oracle's exporter can say,
            // leaves the run out, as does a question after indistinguishable triggers.
            let block = |a: &Action| matches!(a, Action::Answer { kind, .. } if *kind == DecisionKind::BlockTarget);
            if run.unavailable || run.unordered || run.actions.iter().any(block) {
                continue;
            }
            if !run.touched || !seen.insert(format!("{:?}", run.actions)) {
                continue;
            }
            let name = String::leak(format!(
                "{PREFIX} {}: {label}",
                self.generated.scenarios.len() + 1,
            ));
            let scenario = Scenario {
                name,
                actions: Vec::leak(run.actions),
                ..*start
            };
            self.generated.scenarios.push(scenario);
            if let Place::Mana(..) = place {
                // As mana, the card's part is the same whatever the spell asks: one run
                // of the first spell it pays for is enough.
                return true;
            }
        }
        false
    }
}
