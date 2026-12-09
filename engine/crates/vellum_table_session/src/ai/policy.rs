//! Deterministic choices from the AI seat's visible cards and public turn facts.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use vellum_card_store::facts;
use vellum_table::action::{
    Adjustment, ComputedDestination, Destination, Position, SeenObject, Selection, Target,
};
use vellum_table::helpers::counter;
use vellum_table::state::{ArrowKind, ArrowTarget, Face, ObjectId, Zone};
use vellum_table::{Action, Seat, Table};

use super::mana::{self, Source};
use super::oracle::{Effect, Printed, Spell, Target as DamageTarget};
use super::{AI, HUMAN};

pub(super) struct PositionView {
    hand: Vec<HandCard>,
    battlefield: Vec<Permanent>,
    opponent_life: i32,
    life: i32,
    library_size: usize,
    attacks: Vec<(ObjectId, ArrowTarget)>,
    already_blocked: BTreeSet<ObjectId>,
}

impl PositionView {
    /// Build only from the AI seat's redacted table. The policy sees its hand,
    /// both battlefields, arrows, life totals and its own library size.
    pub(super) fn from_redacted(view: &Table, new_control: &BTreeSet<ObjectId>) -> Self {
        let hand = view.zones[1]
            .hand
            .iter()
            .filter_map(|id| {
                let card = Printed::new(&view.objects[id])?;
                let spell = card.spell();
                Some(HandCard {
                    id: *id,
                    card,
                    spell,
                })
            })
            .collect();
        let battlefield = view
            .battlefield
            .iter()
            .filter_map(|id| Permanent::new(&view.objects[id], new_control.contains(id)))
            .collect();
        Self {
            hand,
            battlefield,
            life: view.players[1].life,
            opponent_life: view.players[0].life,
            library_size: view.zones[1].library.len(),
            attacks: view
                .arrows
                .iter()
                .filter(|arrow| arrow.kind == ArrowKind::Attack)
                .map(|arrow| (arrow.from, arrow.to))
                .collect(),
            already_blocked: view
                .arrows
                .iter()
                .filter(|arrow| arrow.kind == ArrowKind::Block)
                .map(|arrow| arrow.from)
                .collect(),
        }
    }

    pub(super) fn main(&self, land_played: bool) -> Option<Action> {
        let sources = self.sources();
        if !land_played && let Some(land) = self.land(&sources) {
            return Some(move_card(
                land.id,
                Zone::Hand(AI),
                Destination::Computed(ComputedDestination::Play),
                Some(land.card.enters_tapped()),
            ));
        }
        let (card, payment, effect, _) = self
            .hand
            .iter()
            .enumerate()
            .filter_map(|(at, card)| {
                let spell = self.playable_spell(card)?;
                let payment = spell.cost.pay(&sources)?;
                let (effect, rank) = self.effect(spell)?;
                Some((card, payment, effect, (rank, Reverse(at))))
            })
            .max_by_key(|(_, _, _, rank)| *rank)?;
        let mut actions = Vec::new();
        if !payment.is_empty() {
            actions.push(tap(payment, true));
        }
        actions.push(move_card(
            card.id,
            Zone::Hand(AI),
            Destination::Computed(ComputedDestination::Play),
            None,
        ));
        actions.push(move_card(
            card.id,
            Zone::Stack,
            Destination::Computed(ComputedDestination::Resolve),
            None,
        ));
        actions.extend(effect);
        Some(Action::Batch { actions })
    }

    fn playable_spell<'a>(&self, card: &'a HandCard) -> Option<&'a Spell> {
        let spell = card.spell.as_ref()?;
        // The manual table leaves the legend choice to the player. The AI
        // keeps its existing permanent when it holds a duplicate.
        let face = card.card.face();
        let duplicate_legend = facts::is_legendary_type_line(&face.type_line)
            && self.battlefield.iter().any(|permanent| {
                permanent.controller == AI
                    && permanent
                        .printed
                        .as_ref()
                        .is_some_and(|printed| printed.face().name == face.name)
            });
        (!duplicate_legend).then_some(spell)
    }

    fn land(&self, sources: &[Source]) -> Option<&HandCard> {
        let mut with_land = sources.to_vec();
        self.hand
            .iter()
            .enumerate()
            .filter(|(_, card)| card.card.land_allowed())
            .map(|(index, land)| {
                let colors = mana::production(&land.card);
                let usable = !land.card.enters_tapped()
                    && (!facts::is_creature_type_line(&land.card.face().type_line)
                        || land.card.has("Haste"));
                if colors != 0 && usable {
                    with_land.push(Source {
                        id: land.id,
                        colors,
                    });
                }
                let payable = self
                    .hand
                    .iter()
                    .filter_map(|card| self.playable_spell(card))
                    .filter(|spell| {
                        spell.cost.pay(&with_land).is_some() && self.effect(spell).is_some()
                    })
                    .count();
                with_land.truncate(sources.len());
                (
                    land,
                    (payable, (colors & 0b1_1111).count_ones(), Reverse(index)),
                )
            })
            .max_by_key(|(_, rank)| *rank)
            .map(|(land, _)| land)
    }

    fn sources(&self) -> Vec<Source> {
        self.battlefield
            .iter()
            .filter_map(|card| {
                if card.controller != AI
                    || card.tapped
                    || (card.creature && card.sick && !card.has("Haste"))
                {
                    return None;
                }
                let colors = mana::production(card.printed.as_ref()?);
                (colors != 0).then_some(Source {
                    id: card.id,
                    colors,
                })
            })
            .collect()
    }

    // Lethal, removal, permanents, then other supported effects. Use printed
    // mana value only for the permanent tier, including a permanent's entry effect.
    fn effect(&self, spell: &Spell) -> Option<(Vec<Action>, (u8, i64))> {
        let permanent_rank = || {
            if spell.permanent {
                (2, i64::try_from(spell.cost.value()).unwrap_or(i64::MAX))
            } else {
                (1, 0)
            }
        };
        match spell.effect {
            Effect::None => Some((Vec::new(), permanent_rank())),
            Effect::Draw(count) if usize::from(count) <= self.library_size => {
                Some((vec![Action::Draw { seat: AI, count }], permanent_rank()))
            }
            Effect::Draw(count) => Some((vec![Action::Draw { seat: AI, count }], (0, 0))),
            Effect::DestroyCreature => {
                let target = self.best_target(|card| !card.has("Indestructible"))?;
                Some((vec![target.destroy()], (3, i64::from(target.power()))))
            }
            Effect::Damage(amount, target) => {
                let player = target != DamageTarget::Creature;
                let creature = matches!(target, DamageTarget::Creature | DamageTarget::Any);
                if player && amount >= self.opponent_life {
                    return Some((vec![life_loss(amount)], (4, 0)));
                }
                if creature
                    && let Some(target) = self.best_target(|card| {
                        card.stats.is_some()
                            && !card.has("Indestructible")
                            && card.marked.saturating_add(amount) >= card.toughness()
                    })
                {
                    return Some((
                        vec![target.take_damage(amount), target.destroy()],
                        (3, i64::from(target.power())),
                    ));
                }
                let action = if player {
                    life_loss(amount)
                } else {
                    let target = self.best_target(|_| true)?;
                    target.take_damage(amount)
                };
                Some((vec![action], permanent_rank()))
            }
        }
    }

    fn best_target(&self, eligible: impl Fn(&Permanent) -> bool) -> Option<&Permanent> {
        self.battlefield
            .iter()
            .enumerate()
            .filter(|(_, card)| {
                card.controller == HUMAN
                    && card.creature
                    && !card.has("Hexproof")
                    && !card.has("Shroud")
                    && !card.has("Protection")
                    && !card.has("Ward")
                    && eligible(card)
            })
            .max_by_key(|(at, card)| (card.power(), Reverse(*at)))
            .map(|(_, card)| card)
    }

    pub(super) fn attackers(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        for card in &self.battlefield {
            if card.controller != AI
                || !card.creature
                || card.tapped
                || card.power() <= 0
                || (card.sick && !card.has("Haste"))
                || card
                    .printed
                    .as_ref()
                    .is_some_and(Printed::attack_restricted)
                || self.attacks.iter().any(|(id, _)| *id == card.id)
            {
                continue;
            }
            actions.push(Action::Arrow {
                selection: selection(card.id, Zone::Battlefield),
                to: Target::Player(HUMAN),
            });
            if !card.has("Vigilance") {
                actions.push(tap(vec![card.id], true));
            }
        }
        actions
    }

    pub(super) fn blockers(&self) -> Vec<Action> {
        let mut attacks = self
            .attacks
            .iter()
            .filter_map(|&(id, target)| {
                let card = self.battlefield.iter().find(|card| card.id == id)?;
                (card.controller == HUMAN && card.stats.is_some()).then_some((card, target))
            })
            .collect::<Vec<_>>();
        attacks.sort_by_key(|(card, _)| Reverse(card.power()));
        attacks.dedup_by_key(|(card, _)| card.id);
        let mut available = self
            .battlefield
            .iter()
            .filter(|card| {
                card.controller == AI
                    && card.creature
                    && !card.tapped
                    && card.stats.is_some()
                    && !card.block_restricted(false)
                    && !self.already_blocked.contains(&card.id)
            })
            .collect::<Vec<_>>();
        let mut damage = attacks
            .iter()
            .filter(|(_, target)| *target == ArrowTarget::Player(AI))
            .fold(0_i32, |total, (card, _)| {
                total.saturating_add(card.unblocked_damage())
            });
        let mut remaining = Vec::new();
        let mut actions = Vec::new();
        for (attacker, target) in attacks {
            if attacker.block_restricted(true) || attacker.power() == 0 {
                continue;
            }
            let choice = available.iter().position(|blocker| {
                blocker.can_block(attacker) && favorable_block(attacker, blocker)
            });
            if let Some(index) = choice {
                let blocker = available.remove(index);
                if target == ArrowTarget::Player(AI) {
                    damage = damage.saturating_sub(prevented_damage(attacker, blocker));
                }
                actions.push(block(blocker.id, attacker.id));
            } else if target == ArrowTarget::Player(AI) {
                remaining.push(attacker);
            }
        }
        for attacker in remaining {
            if damage < self.life {
                break;
            }
            let best = available
                .iter()
                .enumerate()
                .filter(|(_, blocker)| blocker.can_block(attacker))
                .map(|(index, blocker)| (index, prevented_damage(attacker, blocker)))
                .filter(|(_, prevented)| *prevented > 0)
                .max_by_key(|(index, prevented)| (*prevented, Reverse(*index)));
            if let Some((index, prevented)) = best {
                damage = damage.saturating_sub(prevented);
                actions.push(block(available.remove(index).id, attacker.id));
            }
        }
        actions
    }
}

struct HandCard {
    id: ObjectId,
    card: Printed,
    spell: Option<Spell>,
}

struct Permanent {
    id: ObjectId,
    controller: Seat,
    owner: Seat,
    tapped: bool,
    creature: bool,
    sick: bool,
    marked: i32,
    stats: Option<(i32, i32)>,
    printed: Option<Printed>,
}

impl Permanent {
    fn new(card: &vellum_table::state::Object, sick: bool) -> Option<Self> {
        if card.face == Face::Down {
            return None;
        }
        let printed = Printed::new(card);
        let (types, stats) =
            if let vellum_table::state::Card::Custom { types, stats, .. } = &card.card {
                (types.as_str(), *stats)
            } else {
                let face = printed.as_ref()?.face();
                (face.type_line.as_str(), facts::printed_stats(face))
            };
        Some(Self {
            id: card.id,
            controller: card.controller,
            owner: card.owner,
            tapped: card.tapped,
            creature: facts::is_creature_type_line(types),
            sick,
            marked: card.damage,
            stats: facts::shown_stats(
                stats,
                card.stats,
                counter(card, "+1/+1"),
                counter(card, "-1/-1"),
            ),
            printed,
        })
    }

    fn has(&self, keyword: &str) -> bool {
        self.printed
            .as_ref()
            .is_some_and(|printed| printed.has(keyword))
    }

    fn power(&self) -> i32 {
        self.stats.map_or(0, |(power, _)| power.max(0))
    }

    fn toughness(&self) -> i32 {
        self.stats.map_or(0, |(_, toughness)| toughness)
    }

    fn take_damage(&self, amount: i32) -> Action {
        Action::Damage {
            selection: selection(self.id, Zone::Battlefield),
            damage: self.marked.saturating_add(amount),
        }
    }

    fn destroy(&self) -> Action {
        // Ownership can differ from control. The manual table's move uses the
        // owner's graveyard, even if the spell targeted a stolen creature.
        move_card(
            self.id,
            Zone::Battlefield,
            Destination::Zone(Zone::Graveyard(self.owner)),
            None,
        )
    }

    fn block_restricted(&self, attacking: bool) -> bool {
        self.printed
            .as_ref()
            .is_some_and(|printed| printed.block_restricted(attacking))
    }

    fn can_block(&self, attacker: &Self) -> bool {
        !attacker.has("Flying") || self.has("Flying") || self.has("Reach")
    }

    fn unblocked_damage(&self) -> i32 {
        if self.has("Double strike") {
            self.power().saturating_mul(2)
        } else {
            self.power()
        }
    }
}

fn favorable_block(attacker: &Permanent, blocker: &Permanent) -> bool {
    let (mut attacker_damage, mut blocker_damage) = (attacker.marked, blocker.marked);
    let mut attacker_dead = false;
    let mut blocker_dead = false;
    for first in [true, false] {
        if attacker_dead || blocker_dead {
            break;
        }
        let on_attacker = strike(blocker, first);
        let on_blocker = strike(attacker, first);
        attacker_damage = attacker_damage.saturating_add(on_attacker);
        blocker_damage = blocker_damage.saturating_add(on_blocker);
        attacker_dead = lethal(blocker, attacker, on_attacker, attacker_damage);
        blocker_dead = lethal(attacker, blocker, on_blocker, blocker_damage);
    }
    attacker_dead || !blocker_dead
}

fn strike(card: &Permanent, first: bool) -> i32 {
    if card.has("Double strike") || (card.has("First strike") == first) {
        card.power()
    } else {
        0
    }
}

fn lethal(source: &Permanent, defender: &Permanent, hit: i32, marked: i32) -> bool {
    !defender.has("Indestructible")
        && (marked >= defender.toughness() || (hit > 0 && source.has("Deathtouch")))
}

fn prevented_damage(attacker: &Permanent, blocker: &Permanent) -> i32 {
    let damage = attacker.unblocked_damage();
    if !attacker.has("Trample") {
        return damage;
    }
    let unmarked = blocker.toughness().saturating_sub(blocker.marked).max(0);
    damage.min(if attacker.has("Deathtouch") {
        unmarked.min(1)
    } else {
        unmarked
    })
}

fn block(blocker: ObjectId, attacker: ObjectId) -> Action {
    Action::Arrow {
        selection: selection(blocker, Zone::Battlefield),
        to: Target::Object(SeenObject {
            id: attacker,
            zone: Zone::Battlefield,
        }),
    }
}

fn life_loss(amount: i32) -> Action {
    Action::Life {
        seat: HUMAN,
        adjustment: Adjustment::Add(-amount),
    }
}

pub(super) fn tap(objects: Vec<ObjectId>, tapped: bool) -> Action {
    Action::Tap {
        selection: Selection {
            objects,
            zone: Zone::Battlefield,
        },
        tapped,
    }
}

fn selection(id: ObjectId, zone: Zone) -> Selection {
    Selection {
        objects: vec![id],
        zone,
    }
}

fn move_card(id: ObjectId, zone: Zone, to: Destination, tapped: Option<bool>) -> Action {
    Action::Move {
        selection: selection(id, zone),
        to,
        position: Position::Top,
        face: None,
        tapped,
    }
}
