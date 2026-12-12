//! Checks the facts a scenario asserts at an open decision or at the end of the game.

use vellum_engine::card::{FaceIx, Types};
use vellum_engine::{Layout, Outcome, Seat, Step, Zone, ZoneKey, view};

use super::Runner;
use crate::{Assertion, Ending, StackItem};

impl<L: Layout> Runner<L> {
    /// The actual and expected counts of [`Assertion::TappedMana`].
    fn tapped_mana(
        &self,
        position: &Step<L>,
        player: Seat,
        count: u8,
    ) -> Result<(String, String), String> {
        if let Step::Over(o) = position {
            return Err(format!("no permanents to read: the game is over ({o:?})"));
        }
        let tapped = self.mana_sources(player);
        let n: usize = tapped
            .filter(|&(slot, _)| self.s.object(slot).is_tapped())
            .map(|(slot, _)| usize::try_from(self.s.multiplicity(slot)).unwrap_or(usize::MAX))
            .sum();
        Ok((n.to_string(), count.to_string()))
    }

    /// Total multiplicity of permanents named `card` controlled by `player` that satisfy `keep`.
    fn permanent_count(&self, player: Seat, card: &str, keep: impl Fn(L::Slot) -> bool) -> usize {
        self.permanents(player, card)
            .filter(|&slot| keep(slot))
            .map(|slot| usize::try_from(self.s.multiplicity(slot)).unwrap_or(usize::MAX))
            .sum()
    }

    /// The actual and expected values of an assertion about permanents.
    fn permanent_fact(&self, assertion: Assertion) -> Result<(String, String), String> {
        let s = &self.s;
        let tally = |found: usize, expected: u8| (found.to_string(), expected.to_string());
        Ok(match assertion {
            Assertion::Tapped {
                player,
                card,
                count,
            } => tally(
                self.permanent_count(player, card, |slot| s.object(slot).is_tapped()),
                count,
            ),
            Assertion::Controls {
                player,
                card,
                count,
            } => tally(self.permanent_count(player, card, |_| true), count),
            Assertion::FaceDown {
                player,
                card,
                count,
            } => tally(
                self.permanent_count(player, card, |slot| s.object(slot).face() == FaceIx::DOWN),
                count,
            ),
            Assertion::Attacking {
                player,
                card,
                count,
            } => tally(
                self.permanent_count(player, card, |slot| s.object(slot).is_attacking()),
                count,
            ),
            Assertion::Pt {
                player,
                card,
                token,
                power,
                toughness,
            } => {
                let slot = self
                    .permanents(player, card)
                    .find(|&slot| s.object(slot).is_token() == token)
                    .ok_or_else(|| {
                        let what = if token { "token" } else { "card" };
                        format!("player {player} controls no {card} {what}")
                    })?;
                let d = s.derived(slot);
                let (p, t) = (d.power, d.toughness);
                (format!("{p}/{t}"), format!("{power}/{toughness}"))
            }
            Assertion::Creature {
                player,
                card,
                creature,
            } => {
                let d = s.derived(self.permanent(player, card)?);
                let is = d.types.contains(Types::CREATURE);
                (is.to_string(), creature.to_string())
            }
            Assertion::Monstrous {
                player,
                card,
                monstrous,
            } => {
                let slot = self.permanent(player, card)?;
                (s.is_monstrous(slot).to_string(), monstrous.to_string())
            }
            Assertion::Subtype {
                player,
                card,
                subtype,
                has,
            } => {
                let mut named = self.permanents(player, card).peekable();
                if named.peek().is_none() {
                    return Err(format!("player {player} controls no {card}"));
                }
                let is = named.any(|slot| s.has_subtype(&self.t, slot, subtype));
                (is.to_string(), has.to_string())
            }
            Assertion::Counters {
                player,
                card,
                kind,
                count,
            } => {
                let slot = self.permanent(player, card)?;
                let n = s.counters_of(slot, kind);
                (n.to_string(), count.to_string())
            }
            Assertion::PermanentState { object, state } => {
                let actual = self.permanent_state(self.snapshot_permanent(object)?);
                (format!("{actual:?}"), format!("{state:?}"))
            }
            Assertion::ManaValue { object, value } => {
                let slot = self.snapshot_permanent(object)?;
                (s.mana_value(&self.t, slot).to_string(), value.to_string())
            }
            _ => unreachable!("an assertion about permanents"),
        })
    }

    /// What an assertion about a card's characteristics in a zone reads, and what it expects:
    /// its colors, or its power and toughness.
    fn characteristic_in(
        &self,
        position: &Step<L>,
        assertion: Assertion,
    ) -> Result<(String, String), String> {
        let s = &self.s;
        if let Step::Over(o) = position {
            return Err(format!(
                "no characteristics to read: the game is over ({o:?})"
            ));
        }
        Ok(match assertion {
            Assertion::Colors {
                player,
                zone,
                card,
                colors,
            } => {
                let slot = self.object_in(player, zone, card)?;
                (
                    format!("{:?}", s.colors(&self.t, slot)),
                    format!("{colors:?}"),
                )
            }
            Assertion::PtIn {
                player,
                zone,
                card,
                power,
                toughness,
            } => {
                let slot = self.object_in(player, zone, card)?;
                let (p, t) = (s.power(&self.t, slot), s.toughness(&self.t, slot));
                (format!("{p}/{t}"), format!("{power}/{toughness}"))
            }
            _ => unreachable!("an assertion about characteristics in a zone"),
        })
    }

    fn stack_fact(&self, assertion: Assertion) -> (String, String) {
        match assertion {
            Assertion::StackObject {
                depth,
                name,
                spell,
                controller,
            } => {
                let item = self.stack_items().rev().nth(usize::from(depth));
                let expected = StackItem {
                    name,
                    spell,
                    controller,
                };
                (format!("{item:?}"), format!("{:?}", Some(expected)))
            }
            Assertion::Stack { count } => (self.s.stack().len().to_string(), count.to_string()),
            _ => unreachable!("an assertion about the stack"),
        }
    }

    fn check_decision(&self, position: &Step<L>, assertion: Assertion) -> Result<(), String> {
        if let Assertion::Decision {
            player,
            kind,
            candidates,
        } = assertion
        {
            if matches!(position, Step::Decide(d)
                if d.decider == player && d.kind == kind && d.len() == usize::from(candidates))
            {
                return Ok(());
            }
            let actual = match position {
                Step::Decide(d) => self.describe(d),
                Step::Over(o) => format!("the game over ({o:?})"),
            };
            return Err(format!(
                "{assertion:?}: expected player {player} {kind:?} among {candidates} candidates, found {actual}"
            ));
        }
        if let Assertion::ActivationAvailable {
            player,
            card,
            available,
        } = assertion
        {
            return self.check_activation(position, player, card, available);
        }
        let Assertion::CastAvailable {
            player,
            zone,
            card,
            available,
        } = assertion
        else {
            unreachable!("an assertion about a decision");
        };
        let Step::Decide(d) = position else {
            return Err("a cast availability assertion requires priority".to_owned());
        };
        if d.player != player || d.kind != vellum_engine::DecisionKind::Priority {
            return Err(format!(
                "a cast availability assertion requires player {player}'s priority"
            ));
        }
        let offered = (0..d.len()).any(|i| {
            matches!(d.candidates.option(vellum_engine::Choice(u16::try_from(i).unwrap())),
                Some(vellum_engine::Opt::Cast { slot, .. })
                    if self.s.object(slot).zone() == zone && self.name(slot) == card)
        });
        if offered == available {
            Ok(())
        } else {
            Err(format!(
                "{assertion:?}: expected {card} cast available: {available}, found {card} cast available: {offered}"
            ))
        }
    }

    /// [`Assertion::ActivationAvailable`]: whether `player`'s priority offers an activated
    /// ability, not a mana ability, of a permanent named `card` they control.
    fn check_activation(
        &self,
        position: &Step<L>,
        player: Seat,
        card: &'static str,
        available: bool,
    ) -> Result<(), String> {
        let Step::Decide(d) = position else {
            return Err("an activation availability assertion requires priority".to_owned());
        };
        if d.player != player || d.kind != vellum_engine::DecisionKind::Priority {
            return Err(format!(
                "an activation availability assertion requires player {player}'s priority"
            ));
        }
        let offered = (0..d.len()).any(|i| {
            matches!(d.candidates.option(vellum_engine::Choice(u16::try_from(i).unwrap())),
            Some(vellum_engine::Opt::Activate { slot, ability })
                if self.s.object(slot).zone() == vellum_engine::Zone::Battlefield
                    && self.s.controller(slot) == player
                    && self.name(slot) == card
                    && self.s.abilities(&self.t, slot).any(|(id, a)| {
                        id == ability && a.kind() != vellum_card::AbilityKind::Mana
                    }))
        });
        if offered == available {
            Ok(())
        } else {
            Err(format!(
                "expected {card} activation available: {available}, found {offered}"
            ))
        }
    }

    /// The actual and expected counts of [`Assertion::Count`].
    fn count_fact(
        &mut self,
        player: Seat,
        zone: Zone,
        card: Option<&'static str>,
        count: u8,
    ) -> Result<(String, String), String> {
        if matches!(zone, Zone::Stack | Zone::Nowhere) {
            return Err(format!("no owned {zone:?} to count"));
        }
        // A cast offer can follow a move inside the enclosing resolution.
        // Count cards where they are at the question the script will answer.
        let shown = view(&self.s, &self.t, &mut self.x);
        // The command zone is one zone for the whole game, not kept by owner: the
        // cards in it that `player` owns.
        let cards = if zone == Zone::Command {
            shown
                .command_zone()
                .filter(|slot| shown.object(slot).owner() == Some(player))
        } else {
            shown.zone(ZoneKey::Of(player, zone))
        };
        let n: usize = cards
            .filter(|slot| card.is_none_or(|c| shown.name(&self.t, slot) == c))
            .sum(|slot| usize::try_from(shown.multiplicity(slot)).unwrap_or(usize::MAX));
        Ok((n.to_string(), count.to_string()))
    }

    #[allow(clippy::too_many_lines)] // One arm per assertion, each a line or few.
    pub(super) fn check(&mut self, position: &Step<L>, assertion: Assertion) -> Result<(), String> {
        let s = &self.s;
        let (actual, expected) = match assertion {
            Assertion::Life { player, life } => shown(&s.player(player).life(), &life),
            Assertion::Speed { player, speed } => shown(&s.speed(player), &speed),
            Assertion::RingLevel { player, level } => shown(&s.ring_level(&self.t, player), &level),
            Assertion::RingBearer { player, card } => (
                format!(
                    "{:?}",
                    s.ring_bearer(player).map(|slot| s.name(&self.t, slot))
                ),
                format!("{card:?}"),
            ),
            Assertion::DayNight { time } => (
                format!("{:?}", s.day_night()),
                format!("{:?}", crate::setup::day_night(time)),
            ),
            Assertion::Designation {
                player,
                designation,
                held,
            } => (
                s.holds_designation(player, designation).to_string(),
                held.to_string(),
            ),
            Assertion::PlayerCounters {
                player,
                kind,
                count,
            } => (
                s.player_counters_of(player, kind).to_string(),
                count.to_string(),
            ),
            Assertion::CommanderDamage {
                victim,
                commander,
                damage,
            } => {
                let dealt = s
                    .commanders_of(commander)
                    .sole()
                    .map_or(0, |slot| s.commander_damage(victim, slot));
                (dealt.to_string(), damage.to_string())
            }
            Assertion::Count {
                player,
                zone,
                card,
                count,
            } => self.count_fact(player, zone, card, count)?,
            Assertion::Tapped { .. }
            | Assertion::Controls { .. }
            | Assertion::FaceDown { .. }
            | Assertion::Attacking { .. }
            | Assertion::Pt { .. }
            | Assertion::Creature { .. }
            | Assertion::Monstrous { .. }
            | Assertion::Subtype { .. }
            | Assertion::Counters { .. }
            | Assertion::PermanentState { .. }
            | Assertion::ManaValue { .. } => {
                // Control and characteristics are layer results, up to date only at an open
                // decision.
                if let Step::Over(o) = position {
                    return Err(format!("no permanents to read: the game is over ({o:?})"));
                }
                self.permanent_fact(assertion)?
            }
            Assertion::TappedMana { player, count } => self.tapped_mana(position, player, count)?,
            Assertion::Colors { .. } | Assertion::PtIn { .. } => {
                self.characteristic_in(position, assertion)?
            }
            Assertion::Stack { .. } | Assertion::StackObject { .. } => self.stack_fact(assertion),
            Assertion::Library { player, top } => {
                let library = s.library(player).iter().rev().take(top.len());
                let actual: Vec<&str> = library.map(|&slot| self.name(slot)).collect();
                (format!("{actual:?}"), format!("{top:?}"))
            }
            Assertion::ManaPool { player, amounts } => {
                let actual = s.player(player).mana().amounts();
                (format!("{actual:?}"), format!("{amounts:?}"))
            }
            Assertion::Mana {
                player: p,
                color,
                amount,
            } => (s.player(p).mana()[color].to_string(), amount.to_string()),
            Assertion::Decision { .. }
            | Assertion::CastAvailable { .. }
            | Assertion::ActivationAvailable { .. } => {
                return self.check_decision(position, assertion);
            }
            Assertion::Outcome { outcome } => {
                let actual = match position {
                    Step::Decide(_) => Ending::InProgress,
                    Step::Over(Outcome::Win(player)) => Ending::Win { player: *player },
                    Step::Over(Outcome::Draw) => Ending::Draw,
                    Step::Over(o @ Outcome::Stalled(_)) => {
                        return Err(format!("the game stalled: {o:?}"));
                    }
                };
                (format!("{actual:?}"), format!("{outcome:?}"))
            }
        };
        if actual == expected {
            return Ok(());
        }
        Err(format!(
            "{assertion:?}: expected {expected}, found {actual}"
        ))
    }
}

/// What an assertion found and what it expected, as the failure message prints them.
fn shown(actual: &impl ToString, expected: &impl ToString) -> (String, String) {
    (actual.to_string(), expected.to_string())
}
