//! The choice a scripted action names, found among a decision's candidates.

use vellum_engine::card::{ChosenKind, ManaSet, Prompt, Purpose, Types};
use vellum_engine::chosen::ChosenValue;
use vellum_engine::table::{is_sacrificed, is_simple};
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Layout, Opt, Seat, State, Zone, view,
};

use super::Runner;
use crate::{Action, Forced, Pick};

/// The first option of `d` that `pick` accepts.
pub(super) fn option_index<L: Layout>(
    d: &Decision<L>,
    mut pick: impl FnMut(Opt<L>) -> bool,
) -> Option<Choice> {
    (0..d.len() as u16)
        .map(Choice)
        .find(|&c| d.candidates.option(c).is_some_and(&mut pick))
}

/// The choice that answers `d` as `action` would in a scenario, if `d` offers it, for an
/// action that answers one decision: playing a land, casting, activating, turning face up,
/// taking the companion action or an answer. Whose decision it is and of what kind is the
/// caller's to check. For scripts that drive agents in place of the runner, such as the UI
/// fixtures' boards.
pub fn answer<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    action: &Action,
) -> Option<Choice> {
    match *action {
        Action::Answer { pick, .. } => pick_in(t, s, d, pick),
        _ => option_index(d, |o| takes(t, s, action, o)),
    }
}

pub(super) fn cast_from<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    action: &Action,
) -> Option<Zone> {
    if matches!(action, Action::Cast { .. })
        && let Some(Opt::Cast { slot, .. }) = d.candidates.option(answer(t, s, d, action)?)
    {
        return Some(s.object(slot).zone());
    }
    None
}

/// Whether `o` is the priority option `action` takes: playing, casting, activating or turning
/// face up its card.
pub(super) fn takes<L: Layout>(t: &GameTable, s: &State<L>, action: &Action, o: Opt<L>) -> bool {
    let name = |slot| s.name(t, slot);
    match *action {
        Action::PlayLand { card, .. } => matches!(o, Opt::PlayLand(slot) if name(slot) == card),
        Action::Cast {
            card, face, costs, ..
        } => matches!(o, Opt::Cast { slot, face: f, costs: m }
            if name(slot) == card && f == face && m == costs),
        Action::Activate { card, ability, .. } => match o {
            Opt::Activate { slot, ability: a } => name(slot) == card && a == ability,
            // A mana ability activated at priority is offered as the mana it makes
            // (`Profile::taps_mana`): the one kind this ability makes. A source's mana ability
            // that sacrifices it, beside one that costs {T} alone, is offered as
            // `Opt::Activate` instead, and the color names the other.
            Opt::Mana { slot, color } => {
                name(slot) == card
                    && s.abilities(t, slot).any(|(ix, a)| {
                        ix == ability
                            && a.produces().colors == ManaSet::one(color).colors
                            && !(is_sacrificed(a)
                                && s.abilities(t, slot).any(|(_, other)| is_simple(other)))
                    })
            }
            _ => false,
        },
        Action::TurnFaceUp { card, .. } => {
            matches!(o, Opt::TurnFaceUp(slot) if name(slot) == card)
        }
        Action::Companion { .. } => matches!(o, Opt::Companion),
        _ => false,
    }
}

/// What a priority action takes, as a failure names it.
pub(super) fn taking(action: &Action) -> String {
    match *action {
        Action::PlayLand { card, .. } => format!("playing {card}"),
        Action::Cast {
            card, face, costs, ..
        } => format!(
            "casting {card} (face {}, costs {:#b})",
            face.get(),
            costs.bits()
        ),
        Action::Activate { card, ability, .. } => {
            format!("activating {card}'s ability {ability:?}")
        }
        Action::TurnFaceUp { card, .. } => format!("turning {card} face up"),
        Action::Companion { .. } => "putting the companion into hand".to_owned(),
        action => format!("{action:?}"),
    }
}

/// The option of `d` that picks `player`: what an attacker attacks among several defending
/// players (see CR 802.3), or else a player as a target.
fn player_pick<L: Layout>(d: &Decision<L>, player: Seat) -> Option<Choice> {
    option_index(d, |o| matches!(o, Opt::AttackPlayer(p) if p == player))
        .or_else(|| option_index(d, |o| o == Opt::Player(player)))
}

/// The option of `d` that `pick` names.
pub(super) fn pick_in<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    pick: Pick,
) -> Option<Choice> {
    let wanted = match pick {
        // A card name is offered by number, as a catalog lists it.
        Pick::Card { card }
            if matches!(
                d.prompt.purpose,
                Purpose::CardName | Purpose::CardNameOfKind
            ) =>
        {
            return option_index(d, |o| {
                matches!(o, Opt::Number(n) if ChosenValue::<L>::of_number(
                    ChosenKind::CardName,
                    vellum_engine::UnsignedNumber::to_u8_saturating(n),
                )
                    .is_some_and(|value| value.name(t) == card))
            });
        }
        Pick::Card { card } if d.prompt.purpose == Purpose::Wish => {
            return option_index(d, |o| {
                matches!(o, Opt::Number(index) if t.sideboard_card::<L::Card>(
                    d.player,
                    vellum_engine::UnsignedNumber::to_u8_saturating(index),
                )
                    .is_some_and(|found| t.def(found).name == card))
            });
        }
        Pick::Card { card } => {
            return (0..d.len() as u16).map(Choice).find(|&c| {
                d.candidates
                    .object(c)
                    .or_else(|| d.candidates.option(c).and_then(|o| o.object_named(s)))
                    .is_some_and(|slot| s.name(t, slot) == card)
            });
        }
        Pick::Trigger { card, ability } if d.kind == DecisionKind::TriggerOrder => {
            return option_index(d, |o| trigger_identity(t, s, o) == Some((card, ability)));
        }
        Pick::Trigger { .. } => return None,
        Pick::Band { card, first } => {
            return option_index(d, |o| {
                matches!(o, Opt::Attack { slot, band: Some(leader) }
                if s.name(t, slot) == card
                    && first.map_or(slot == leader, |name| {
                        slot != leader && s.name(t, leader) == name
                    }))
            });
        }
        Pick::AttackAll { card } => {
            return option_index(
                d,
                |o| matches!(o, Opt::AttackAll(slot) if s.name(t, slot) == card),
            );
        }
        Pick::Cast { card, face, costs } => {
            return option_index(d, |o| {
                matches!(o, Opt::Cast { slot, face: f, costs: m }
                if s.name(t, slot) == card && f == face && m == costs)
            });
        }
        Pick::Pass => Opt::Pass,
        Pick::Number { n } if matches!(d.candidates, vellum_engine::Candidates::NumberRange(_)) => {
            let choice = Choice::Number(n);
            return d.candidates.option(choice).map(|_| choice);
        }
        Pick::Number { n } => Opt::Number(<L::Count as vellum_engine::Number>::try_from_u64(n)?),
        Pick::Yes => Opt::Yes,
        Pick::No => Opt::No,
        Pick::Keep => Opt::Keep,
        Pick::Mulligan => Opt::Mulligan,
        Pick::FreeMulligan => Opt::FreeMulligan,
        Pick::Done => Opt::Done,
        Pick::Player { player } => return player_pick(d, player),
        Pick::DefendingPlayer => Opt::Defender(None),
        // A plan past what the layout's index names is no option.
        Pick::Plan { i } => Opt::Plan(L::Index::try_from(usize::from(i)).ok()?),
        Pick::Named { name } => {
            if matches!(d.prompt.purpose, Purpose::Dungeon | Purpose::Room) {
                return option_index(d, |o| match o {
                    Opt::Number(n) => {
                        crate::script::value_name(
                            t,
                            s,
                            d,
                            vellum_engine::UnsignedNumber::to_u8_saturating(n),
                        ) == Some(name)
                    }
                    _ => false,
                });
            }
            let kind = ChosenKind::of_purpose(d.prompt.purpose)?;
            return option_index(d, |o| match o {
                Opt::Number(n) => ChosenValue::<L>::of_number(
                    kind,
                    vellum_engine::UnsignedNumber::to_u8_saturating(n),
                )
                .is_some_and(|v| v.name(t) == *name),
                _ => false,
            });
        }
    };
    option_index(d, |o| o == wanted)
}

/// The face and ability that define the trigger, even if its source has since changed.
pub(crate) fn trigger_identity<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    option: Opt<L>,
) -> Option<(&'static str, u8)> {
    let Opt::Trigger(i) = option else {
        return None;
    };
    let of = s.triggers().get(Into::<usize>::into(i))?.of;
    Some((t.def(of.card).face_name(of.face), of.ability.number()))
}

/// A decision as a scenario author reads it.
pub fn describe<L: Layout>(t: &GameTable, s: &State<L>, d: &Decision<L>) -> String {
    let candidates: Vec<String> = (0..d.len() as u16)
        .map(|i| {
            let c = Choice(i);
            match (d.candidates.object(c), d.candidates.option(c)) {
                (Some(slot), _) => s.name(t, slot).to_string(),
                (_, Some(Opt::Number(index))) if d.prompt.purpose == Purpose::Wish => t
                    .sideboard_card::<L::Card>(
                        d.player,
                        vellum_engine::UnsignedNumber::to_u8_saturating(index),
                    )
                    .map_or_else(
                        || format!("Number({index})"),
                        |card| t.def(card).name.to_owned(),
                    ),
                (_, Some(o)) => match o.object_named(s) {
                    Some(slot) => format!("{o:?} ({})", s.name(t, slot)),
                    None => format!("{o:?}"),
                },
                (None, None) => unreachable!("a choice within the candidates"),
            }
        })
        .collect();
    let turn = s.turn();
    let whose = if d.decider == d.player {
        String::new()
    } else {
        format!(" for player {}", d.player)
    };
    format!(
        "player {}{whose} {:?} ({}) in turn {} {:?}, among [{}]",
        d.decider,
        d.kind,
        d.prompt.purpose.name(),
        turn.number(),
        turn.step(),
        candidates.join(", ")
    )
}

/// The mode's symbols let an oracle pre-float the right colors before choosing the mode.
pub(super) fn mode_costs<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    purpose: Option<Purpose>,
) -> impl Iterator<Item = String> + use<L> {
    purpose
        .filter(|&purpose| purpose == Purpose::Modes)
        .and_then(|_| s.stack().last())
        .and_then(|entry| entry.ability_in(t))
        .and_then(vellum_engine::card::Ability::modes)
        .filter(|modal| modal.has_mode_costs())
        .into_iter()
        .flat_map(|modal| modal.modes)
        .map(|mode| vellum_card::render::mana_text(mode.cost))
}

/// The number of picks still going to hand before the library arrangement switches piles.
pub(super) fn hand_picks_remaining(prompt: &vellum_card::Prompt) -> Option<u16> {
    (prompt.purpose == Purpose::Arrange
        && prompt.part == vellum_card::Part::First
        && prompt.places[0] == vellum_card::Place::Hand)
        .then_some(prompt.most)
}

impl<L: Layout> Runner<L> {
    pub(super) fn record_forced(&mut self, d: &Decision<L>, pick: Pick) {
        let turn = self.s.turn();
        let mode_cost = match pick {
            Pick::Number { n } if d.prompt.purpose == Purpose::Modes => mode_costs(
                view(&self.s, &self.t, &mut self.x),
                &self.t,
                Some(d.prompt.purpose),
            )
            .nth(usize::try_from(n).unwrap_or(usize::MAX)),
            _ => None,
        };
        let keep_by_type_source = if d.prompt.purpose == Purpose::KeepByType {
            self.stack_items().next_back().map(|entry| entry.name)
        } else {
            None
        };
        let answer = Forced {
            turn: turn.number(),
            step: turn.step(),
            purpose: d.prompt.purpose,
            convoke_color: super::convoke_color(d, Choice(0)),
            convoke_pair: super::convoke_pair(d, Choice(0)),
            enter_as_copy: self.enter_as_copy,
            mode_max: (d.prompt.purpose == Purpose::Modes)
                .then(|| u8::try_from(d.prompt.count).unwrap_or(u8::MAX)),
            mode_cost,
            keep_by_type_source,
            decides_for: (d.player != d.decider).then_some(d.player),
            answer: Action::answer(d.decider, d.kind, pick),
        };
        self.forced.push((self.x.events.len(), answer));
    }
}

/// The type names an oracle can use to identify the category being offered.
pub(super) fn kept_category(prompt: Option<&Prompt>) -> Vec<&'static str> {
    let Some(prompt) = prompt.filter(|p| p.purpose == Purpose::KeepByType) else {
        return Vec::new();
    };
    Types::NAMED
        .iter()
        .filter_map(|&(kind, name)| Types(prompt.count).contains(kind).then_some(name))
        .collect()
}
