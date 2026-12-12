//! The facts about a position that a scenario's own assertions may leave out.

use vellum_card::{Ability, Behavior, CostPart, Effect, Players};
use vellum_engine::card::{AbilityKind, FaceIx, ObjectAbility, Subtypes, Types};
use vellum_engine::chance::Chance;
use vellum_engine::chosen::ANOTHER;
use vellum_engine::event::Event;
use vellum_engine::state::Flag;
use vellum_engine::{
    CardTable, Choice, Decision, GameTable, Large, Layout, Seat, Small, State, Step,
    UnsignedNumber, Zone, ZoneKey,
};
use vellum_scenario_types::{PermanentState, SnapshotRef};

use super::{Runner, answer, upcoming};
use crate::setup::{Slots, with_layout};
use crate::{Action, Assertion, Failure, Scenario, StackItem, script};

/// Runs a scenario like [`super::run`], and returns its final snapshot: the facts about the position
/// after its last action (§17.2), empty after the game ends. Two definitions of a card that
/// pass the same scenario still differ when their snapshots do.
pub fn outcome(cards: &'static CardTable, scenario: &Scenario) -> Result<Vec<Assertion>, Failure> {
    outcome_with(cards, scenario, |_, _| {}, |_, _| {})
}

/// The final snapshot, with each scripted decision and its state available for comparisons
/// that can use Vellum-specific information, such as the mana left after a scripted payment.
pub fn outcome_with(
    cards: &'static CardTable,
    scenario: &Scenario,
    small: impl FnMut(&State<Small>, &Step<Small>),
    large: impl FnMut(&State<Large>, &Step<Large>),
) -> Result<Vec<Assertion>, Failure> {
    outcome_for(cards, scenario, false, small, large)
}

/// The final snapshot for engines that make their own random discards.
pub(crate) fn oracle_outcome(
    cards: &'static CardTable,
    scenario: &Scenario,
) -> Result<Vec<Assertion>, Failure> {
    outcome_for(cards, scenario, true, |_, _| {}, |_, _| {})
}

fn outcome_for(
    cards: &'static CardTable,
    scenario: &Scenario,
    oracle: bool,
    small: impl FnMut(&State<Small>, &Step<Small>),
    large: impl FnMut(&State<Large>, &Step<Large>),
) -> Result<Vec<Assertion>, Failure> {
    with_layout(
        cards,
        scenario,
        Slots::Dealt,
        scenario,
        |t, s, scenario| snapshot_from(Runner::from_position(t, s), scenario, oracle, small),
        |t, s, scenario| snapshot_from(Runner::from_position(t, s), scenario, oracle, large),
    )
}

pub(super) fn snapshot_from<L: Layout>(
    mut runner: Runner<L>,
    scenario: &Scenario,
    oracle: bool,
    mut observe: impl FnMut(&State<L>, &Step<L>),
) -> Result<Vec<Assertion>, Failure> {
    if oracle {
        runner
            .x
            .events
            .set_chance(Some(Chance::tracking_discard_candidates()));
    }
    runner.fix_rolls(scenario);
    let failed = |action, message| Failure {
        scenario: scenario.name,
        action,
        message,
    };
    for (i, &action) in scenario.actions.iter().enumerate() {
        runner.upcoming = upcoming(&scenario.actions[i..]);
        let fail = |message| failed(Some(i), message);
        let step = runner.position().map_err(fail)?;
        observe(&runner.s, &step);
        runner.act(action).map_err(fail)?;
    }
    runner.upcoming = None;
    let fail = |message| failed(None, message);
    let snapshot = runner.snapshot().map_err(fail)?;
    let step = runner.position().map_err(fail)?;
    observe(&runner.s, &step);
    Ok(snapshot)
}

impl<L: Layout> Runner<L> {
    /// The Ring's level and Ring-bearer of `player`, in a game with a card that makes the Ring
    /// tempt (CR 701.54).
    fn ring(&self, player: Seat) -> Vec<Assertion> {
        if self.t.ring_level::<L::Card>(1).is_none() {
            return Vec::new();
        }
        let s = &self.s;
        let bearer = s
            .ring_bearer(player)
            .map(|slot| s.definition(slot).name(&self.t));
        vec![
            Assertion::RingLevel {
                player,
                level: s.ring_level(&self.t, player),
            },
            Assertion::RingBearer {
                player,
                card: bearer,
            },
        ]
    }

    /// The number of cards in each player's hand, graveyard, exile and library as `shown`, and
    /// how many of each name where every player knows them, for [`Self::snapshot`].
    fn zone_counts(&self, shown: &State<L>, out: &mut Vec<Assertion>) {
        let discard_candidates = self
            .x
            .events
            .chance
            .as_deref()
            .and_then(Chance::discard_candidates);
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        for player in shown.seated().in_seat_order() {
            for zone in [Zone::Hand, Zone::Graveyard, Zone::Exile, Zone::Library] {
                let cards = shown.zone(ZoneKey::Of(player, zone));
                let names = cards.sorted(|slot| shown.name(&self.t, slot));
                out.push(Assertion::Count {
                    player,
                    zone,
                    card: None,
                    count: count(names.len()),
                });
                if zone == Zone::Library {
                    continue;
                }
                let shared = zone == Zone::Graveyard && shown.shares_zones();
                for card in distinct(&names) {
                    // A partial random discard can leave different names in hand or move
                    // them to the graveyard or exile. The total count is still compared.
                    if discard_candidates.is_some_and(|candidates| {
                        if shared {
                            shown
                                .seated()
                                .in_seat_order()
                                .any(|seat| candidates.contains(&(seat, card)))
                        } else {
                            candidates.contains(&(player, card))
                        }
                    }) {
                        continue;
                    }
                    // A card only its owner knows was drawn or searched for, and an oracle may
                    // have found another.
                    let known = |slot| shown.seated().in_seat_order().all(|p| shown.knows(p, slot));
                    let public = cards.all(|slot| shown.name(&self.t, slot) != card || known(slot));
                    if !public || card.is_empty() {
                        continue;
                    }
                    out.push(Assertion::Count {
                        player,
                        zone,
                        card: Some(card),
                        count: count(names.iter().filter(|&&n| n == card).count()),
                    });
                }
            }
        }
    }

    /// Facts about the final public position, while there is an open decision. The oracle
    /// exporters compare these at the positions their harnesses can reach. The snapshot
    /// leaves out the identity of cards drawn in secret and which mana sources paid: it counts
    /// a player's tapped mana sources only where each makes one mana
    /// ([`Assertion::TappedMana`]), so that the count is the same whichever paid. It includes
    /// each counter kind a player has at least one of.
    pub(super) fn snapshot(&mut self) -> Result<Vec<Assertion>, String> {
        if !matches!(self.position()?, Step::Decide(_)) {
            return Ok(Vec::new());
        }
        let payments_may_differ = self.payments_may_differ();
        // Cards are counted where the open question shows them, as [`Assertion::Count`] counts
        // them: a resolution paused at a question has moved cards that the committed state,
        // from before it began, still has where they were.
        let shown = vellum_engine::view(&self.s, &self.t, &mut self.x).clone();
        let s = &self.s;
        let mut out = Vec::new();
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        if self.t.can(vellum_engine::table::Capability::DayNight) {
            out.push(Assertion::DayNight {
                time: crate::setup::time_of_day(s.day_night()),
            });
        }
        for player in s.seated().in_seat_order() {
            out.push(Assertion::Life {
                player,
                life: vellum_engine::SignedNumber::to_i16_saturating(s.player(player).life()),
            });
            out.extend(self.marks(player));
            out.extend(
                s.player_counters(player)
                    .map(|(kind, count)| Assertion::PlayerCounters {
                        player,
                        kind,
                        count: u32::try_from(count.to_u64()).unwrap_or(u32::MAX),
                    }),
            );
        }
        self.zone_counts(&shown, &mut out);
        for player in s.seated().in_seat_order() {
            self.battlefield_facts(player, &mut out);
            if let Some(count) = self
                .tapped_mana_sources(player)
                .filter(|_| !payments_may_differ)
            {
                out.push(Assertion::TappedMana { player, count });
            }
            out.push(Assertion::ManaPool {
                player,
                amounts: s.player(player).mana().amounts_u8(),
            });
        }
        if !s.stack().is_empty() {
            out.push(Assertion::Stack {
                count: count(s.stack().len()),
            });
            out.extend(self.stack_items().rev().enumerate().map(|(depth, item)| {
                Assertion::StackObject {
                    depth: u16::try_from(depth).expect("a stack index fits in u16"),
                    name: item.name,
                    spell: item.spell,
                    controller: item.controller,
                }
            }));
        }
        Ok(out)
    }

    /// `player`'s speed, city's blessing, Ring level and Ring-bearer, in a game with a card that
    /// can give them.
    fn marks(&self, player: Seat) -> impl Iterator<Item = Assertion> {
        let marks = self.speed(player).into_iter().chain(self.blessing(player));
        marks.chain(self.ring(player))
    }

    fn speed(&self, player: Seat) -> Option<Assertion> {
        self.t
            .can(vellum_engine::table::Capability::Speed)
            .then(|| Assertion::Speed {
                player,
                speed: self.s.speed(player),
            })
    }

    fn blessing(&self, player: Seat) -> Option<Assertion> {
        let designation = vellum_card::PlayerDesignation::CitysBlessing;
        self.t
            .can(vellum_engine::table::Capability::Ascend)
            .then(|| Assertion::Designation {
                player,
                designation,
                held: self.s.holds_designation(player, designation),
            })
    }

    /// The snapshot's facts about the permanents `player` controls.
    fn battlefield_facts(&self, player: Seat, out: &mut Vec<Assertion>) {
        let s = &self.s;
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        let mine: Vec<L::Slot> = s
            .battlefield()
            .iter()
            .copied()
            .filter(|&slot| s.controller(slot) == player)
            .collect();
        // A token stack of N is N permanents to a player, so it gets N facts, numbered on from
        // the stack's first index as `snapshot_permanent` reads them back.
        for &slot in &mine {
            let first = self.snapshot_ref(slot);
            let state = self.permanent_state(slot);
            let tokens = u16::try_from(s.multiplicity(slot)).unwrap_or(u16::MAX);
            out.extend((0..tokens).map(|k| Assertion::PermanentState {
                object: SnapshotRef {
                    index: first.index.saturating_add(k),
                    ..first
                },
                state,
            }));
        }
        let (down, up): (Vec<L::Slot>, Vec<L::Slot>) = mine
            .into_iter()
            .partition(|&slot| s.object(slot).face() == FaceIx::DOWN);
        let up_names: Vec<&'static str> = up.iter().map(|&slot| self.name(slot)).collect();
        let down_names: Vec<&'static str> = down.iter().map(|&slot| self.name(slot)).collect();
        // A nameless permanent, as a face-down copy, has nothing an oracle could name it by;
        // nor has a name a face-down permanent of the same player's card also has, which one
        // oracle counts with the face-up ones and the other does not
        // ([CR 708.2](https://yawgatog.com/resources/magic-rules/#R7082): a face-down
        // permanent has no name).
        let named_alone = |c: &&str| !c.is_empty() && !down_names.contains(c);
        for card in distinct(&up_names).into_iter().filter(named_alone) {
            let named: Vec<L::Slot> = up
                .iter()
                .copied()
                .filter(|&slot| self.name(slot) == card)
                .collect();
            let flag = |slot: L::Slot, f: Flag| s.object(slot).flags().has(f);
            let mult = |slot: L::Slot| usize::try_from(s.multiplicity(slot)).unwrap_or(usize::MAX);
            out.push(Assertion::Controls {
                player,
                card,
                count: count(named.iter().copied().map(mult).sum()),
            });
            let makes_mana = named.iter().any(|&slot| {
                let face = s.copiable(slot).face(&self.t);
                face.abilities.iter().any(|a| a.kind() == AbilityKind::Mana)
            });
            if !makes_mana {
                out.push(Assertion::Tapped {
                    player,
                    card,
                    count: count(
                        named
                            .iter()
                            .copied()
                            .filter(|&slot| flag(slot, Flag::Tapped))
                            .map(mult)
                            .sum(),
                    ),
                });
            }
            if let [slot] = named[..] {
                // Each kind it has a counter of, in the order of the vocabulary's list.
                for (kind, count) in s.counters(slot).iter() {
                    out.push(Assertion::Counters {
                        player,
                        card,
                        kind,
                        count: vellum_engine::UnsignedNumber::to_u8_saturating(count),
                    });
                }
            }
        }
        for card in distinct(&down_names) {
            out.push(Assertion::FaceDown {
                player,
                card,
                count: count(down_names.iter().filter(|&&n| n == card).count()),
            });
        }
    }

    /// The permanents `player` controls that have a mana ability, each with whether it pays
    /// as any other of them would: every mana ability it has makes one mana for tapping it
    /// and nothing else, and it is a noncreature permanent whose printed mana abilities no
    /// effect changed. A land creature can be tapped by other means, as by regenerating, and
    /// an oracle may not give a land that Urborg made a Swamp the same mana abilities.
    pub(super) fn mana_sources(&self, player: Seat) -> impl Iterator<Item = (L::Slot, bool)> {
        let s = &self.s;
        s.battlefield()
            .iter()
            .copied()
            .filter(move |&slot| s.controller(slot) == player)
            .filter_map(move |slot| {
                let intrinsic = s.intrinsic_mana(&self.t, slot) != 0;
                let mut abilities = s
                    .abilities(&self.t, slot)
                    .map(|(_, a)| a)
                    .filter(|a| a.kind() == AbilityKind::Mana)
                    .peekable();
                if !intrinsic && abilities.peek().is_none() {
                    return None;
                }
                let plain = !s.derived(slot).types.contains(Types::CREATURE)
                    && s.makes_card_mana(&self.t, slot)
                    && !s.has_mana_changes();
                Some((slot, plain && abilities.all(makes_one_mana_for_a_tap)))
            })
    }

    /// How many of the permanents `player` controls that have a mana ability are tapped,
    /// where each of them pays as any other would ([`Runner::mana_sources`]): then a cost
    /// paid with any of them taps as many, and an oracle that pays from other sources than
    /// Vellum agrees. None where one makes more, or costs more than a tap, as a Sol Ring or a
    /// Treasure, or is a creature, and none where `player` controls a copy.
    fn tapped_mana_sources(&self, player: Seat) -> Option<u8> {
        // A copy or a merged permanent, as a creature mutated onto Dryad Arbor, may have mana
        // abilities in an oracle that it lacks in Vellum, where its copiable values say.
        let copies = self.s.battlefield().iter().any(|&slot| {
            self.s.controller(slot) == player && self.s.object(slot).flags().has(Flag::Copy)
        });
        if copies {
            return None;
        }
        let mut count = 0u8;
        for (slot, one) in self.mana_sources(player) {
            if !one {
                return None;
            }
            if self.s.object(slot).flags().has(Flag::Tapped) {
                let mult = u8::try_from(self.s.multiplicity(slot)).unwrap_or(u8::MAX);
                count = count.saturating_add(mult);
            }
        }
        Some(count)
    }

    /// The player whose next action activates a mana ability at priority
    /// ([`mana_activation`]), whom the profile names until the action is done.
    pub(super) fn activates_mana(&self) -> Option<Seat> {
        self.upcoming
            .and_then(|action| mana_activation(&self.t, &self.s, &action))
    }

    /// Notes, from the events recorded since the last call, each permanent that made mana
    /// ([`Runner::made_mana`]) and whether a copy was tapped ([`Runner::copy_tapped`]).
    pub(super) fn note_mana_sources(&mut self) {
        for event in &self.x.events.events()[self.events_read..] {
            match *event {
                Event::Mana {
                    source: Some(object),
                    ..
                } if !self.made_mana.contains(&object) => self.made_mana.push(object),
                Event::Tap { object } if self.s.is_current(object) => {
                    self.copy_tapped |= self.s.object(object.slot).flags().has(Flag::Copy);
                }
                _ => {}
            }
        }
        self.events_read = self.x.events.events().len();
    }

    /// Whether the payments of the game may have tapped other sources in an oracle, in a way
    /// that the count of tapped mana sources shows: a permanent that made mana has left the
    /// battlefield, or a copy was tapped.
    pub(super) fn payments_may_differ(&self) -> bool {
        self.copy_tapped
            || self
                .made_mana
                .iter()
                .any(|&object| !self.s.is_current(object))
    }

    fn public_name(&self, slot: L::Slot) -> Option<&'static str> {
        (self.s.object(slot).face() != FaceIx::DOWN).then(|| self.name(slot))
    }

    fn matching_permanents(
        &self,
        controller: Seat,
        name: Option<&str>,
    ) -> impl Iterator<Item = L::Slot> {
        self.s.battlefield().iter().copied().filter(move |&slot| {
            self.s.controller(slot) == controller && self.public_name(slot) == name
        })
    }

    fn snapshot_ref(&self, slot: L::Slot) -> SnapshotRef {
        let object = self.s.object(slot);
        let zone = object.zone();
        let name = self.public_name(slot);
        let (player, index) = if zone == Zone::Battlefield {
            let controller = self.s.controller(slot);
            let mut index = 0usize;
            let mut found = false;
            for other in self.matching_permanents(controller, name) {
                if other == slot {
                    found = true;
                    break;
                }
                index = index.saturating_add(
                    usize::try_from(self.s.multiplicity(other)).unwrap_or(usize::MAX),
                );
            }
            (controller, found.then_some(index))
        } else {
            debug_assert_eq!(zone, Zone::Graveyard);
            // A shared graveyard is every player's: the first seat's names it.
            let owner = object.owner().unwrap_or(Seat::P0);
            let index = self
                .s
                .graveyard(owner)
                .iter()
                .copied()
                .filter(|&other| self.public_name(other) == name)
                .position(|other| other == slot);
            (owner, index)
        };
        SnapshotRef {
            zone,
            player,
            name,
            index: u16::try_from(index.expect("a snapshot object appears in its zone list"))
                .expect("a zone index fits in u16"),
        }
    }

    pub(super) fn snapshot_permanent(&self, object: SnapshotRef) -> Result<L::Slot, String> {
        if object.zone != Zone::Battlefield {
            return Err(format!("not a battlefield reference: {object:?}"));
        }
        let mut remaining = usize::from(object.index);
        for slot in self.matching_permanents(object.player, object.name) {
            let mult = usize::try_from(self.s.multiplicity(slot)).unwrap_or(usize::MAX);
            if remaining < mult {
                return Ok(slot);
            }
            remaining -= mult;
        }
        Err(format!("no permanent matches {object:?}"))
    }

    pub(super) fn permanent_state(&self, slot: L::Slot) -> PermanentState {
        let object = self.s.object(slot);
        let derived = self.s.derived(slot);
        let all_creature_types = derived.subtypes.has_creature_type(ANOTHER);
        let subtypes = derived
            .subtypes
            .iter(self.t.subtypes())
            .filter(|subtype| {
                !all_creature_types
                    || !subtype
                        .card_type()
                        .intersects(Types::CREATURE.union(Types::KINDRED))
            })
            .fold(Subtypes::NONE, Subtypes::with);
        PermanentState {
            colors: derived.colors,
            types: derived.types,
            subtypes,
            all_creature_types,
            keywords: derived.keywords,
            damage: vellum_engine::UnsignedNumber::to_u8_saturating(object.damage()),
            attached_to: object.attached_to().map(|host| self.snapshot_ref(host)),
            enchanted_player: object.enchanted_player(),
            pt: derived.types.contains(Types::CREATURE).then_some((
                vellum_engine::SignedNumber::to_i8_saturating(derived.power),
                vellum_engine::SignedNumber::to_i8_saturating(derived.toughness),
            )),
        }
    }

    /// The stack in the engine's order, bottom first.
    pub(super) fn stack_items(&self) -> impl DoubleEndedIterator<Item = StackItem> + '_ {
        self.s.stack().iter().map(|entry| StackItem {
            name: self.t.def(entry.card()).face_name(entry.face()),
            spell: entry.spell().is_some(),
            controller: entry.controller(),
        })
    }

    /// The candidates of `d` that an action of the scenario vocabulary takes, each with that
    /// action: one the runner, given the action, would answer `d` with.
    pub(super) fn picks(&self, d: &Decision<L>) -> Vec<(Choice, Action)> {
        (0..d.len() as u16)
            .map(Choice)
            .filter_map(|c| Some((c, script(&self.t, &self.s, d, c)?)))
            .filter(|(c, action)| answer(&self.t, &self.s, d, action) == Some(*c))
            .collect()
    }
}

/// Whether the mana ability `a` adds one mana for its controller, its whole cost a tap of its
/// source, as a basic land's does.
fn makes_one_mana_for_a_tap(a: &Ability) -> bool {
    let cost = a.cost();
    let one = matches!(
        a.body(),
        Behavior::Data(&Effect::AddMana {
            player: Players::You,
            mana,
        }) if mana.amount == 1
    );
    one && cost.mana.is_zero() && cost.parts() == [CostPart::TAP]
}

/// The distinct names among `names`, in their first order.
fn distinct(names: &[&'static str]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for &n in names {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// The player who activates a mana ability of a permanent at priority with `action`, as a
/// player may whenever they have priority
/// ([CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a)): "A player may activate an
/// activated mana ability whenever they have priority". The exact profile offers no such
/// activation, since a payment taps for itself, so a caller that is about to take `action`
/// names this player in its profile ([`vellum_engine::Profile::taps_mana`]). A scenario stops
/// with that mana in the pool, where the oracles compare its color and amount. It reads each
/// permanent's face, not its layer results, which may be stale before the next decision.
pub fn mana_activation<L: Layout>(t: &GameTable, s: &State<L>, action: &Action) -> Option<Seat> {
    let Action::Activate {
        player,
        card,
        ability: ObjectAbility::Own(i),
    } = *action
    else {
        return None;
    };
    s.battlefield()
        .iter()
        .any(|&slot| {
            let face = s.definition(slot).face(t);
            face.name == card
                && (face.abilities.get(i.index())).is_some_and(|a| a.kind() == AbilityKind::Mana)
        })
        .then_some(player)
}

#[cfg(test)]
mod tests {
    use vellum_card::effect::build::{create_tokens, you};
    use vellum_engine::card::{Ability, CardDef, Face, Types};
    use vellum_engine::{CardTable, TurnStep, Zone};

    use super::outcome;
    use crate::prelude::ME;
    use crate::{Action, Assertion, P0, P1, Scenario};

    #[test]
    fn stacked_tokens_count_by_multiplicity_in_snapshots_and_assertions() {
        static TOKEN: CardDef =
            vellum_card::card("Test Token", &[Face::EMPTY.types(Types::ARTIFACT)]);
        static SPELL: CardDef = vellum_card::card(
            "Make Two",
            &[Face::EMPTY
                .cost(vellum_card::ManaCost::NONE)
                .types(Types::SORCERY)
                .abilities(&[Ability::spell().effect(&create_tokens(you(), &TOKEN, 2))])],
        )
        .creating(&[&TOKEN]);
        static CARDS: CardTable = CardTable::new(&[&SPELL, &TOKEN]);

        let scenario = Scenario::new("stacked tokens")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &["Make Two"])
            .library(P0, &["Make Two"])
            .library(P1, &["Make Two"])
            .actions(
                const {
                    &[
                        ME.casts("Make Two"),
                        Action::Resolve,
                        ME.has(Zone::Battlefield, "Test Token", 2),
                        Action::Assert {
                            assertion: Assertion::Controls {
                                player: P0,
                                card: "Test Token",
                                count: 2,
                            },
                        },
                    ]
                },
            );
        let snapshot = outcome(&CARDS, &scenario).expect("scenario with stacked tokens passes");
        assert!(snapshot.iter().any(|a| matches!(
            a,
            Assertion::Controls {
                player: P0,
                card: "Test Token",
                count: 2,
            }
        )));
        assert!(snapshot.iter().any(|a| matches!(
            a,
            Assertion::Tapped {
                player: P0,
                card: "Test Token",
                count: 0,
            }
        )));
    }
}
