//! [`Policy`]: one decision's view, and the rules' scores for what it offers.

use std::cell::Cell;

use vellum_engine::card::{
    Ability, AbilityKind, Behavior, CastingOption, Castings, CostPart, Effect, Face, FaceIx,
    Keywords, ObjectAbility, Objects, Players, TriggerEvent, Types,
};
use vellum_engine::filter::Filter;
use vellum_engine::layout::Queue;
use vellum_engine::table::Capability;
use vellum_engine::{
    Candidates, Choice, Decision, DecisionKind, GameTable, Layout, Observation, Opt, Seat,
    TurnStep, Zone, ZoneKey,
};

use super::{Candidate, LIBRARY_LOW, Pick, PolicyWeights, Rules};
use crate::values::{CardInfo, CardValues};

mod combat;
mod cycling;
mod limits;
mod mounts;
mod sacrifice;

/// One decision's view, for the rules above.
pub(crate) struct Policy<'a, L: Layout> {
    pub(crate) values: &'a CardValues,
    pub(crate) t: &'a GameTable,
    pub(crate) obs: Observation<'a, L>,
    pub(crate) me: Seat,
    /// Whether permanents are valued as the expert values them ([`crate::expert`]).
    pub(crate) expert: bool,
    pub(super) rules: Rules,
    pub(super) weights: PolicyWeights,
    /// [`Policy::may_draw`], once asked: every option of a decision may ask it.
    pub(super) may_draw: Cell<Option<bool>>,
}

impl<L: Layout> Policy<'_, L> {
    /// The opponent harmful effects and attacks aim at when nothing better decides
    /// ([`crate::threat::leader`]): the only opponent in a game of two.
    #[inline]
    pub(crate) fn leader(&self) -> Seat {
        crate::threat::leader(self.values, self.obs, self.me)
    }

    pub(crate) fn info(&self, slot: L::Slot) -> Option<CardInfo> {
        self.obs.card(slot).map(|card| self.values.get(card))
    }

    /// What an object is worth: its card's value, plus a creature's power and a
    /// planeswalker's loyalty as they stand on the battlefield, where a land is worth at most
    /// `PolicyWeights::land_max`. An unknown card is worth 0.
    pub(crate) fn value(&self, slot: L::Slot) -> i32 {
        let Some(info) = self.info(slot) else {
            return 0;
        };
        let mut v = i32::from(info.value);
        let o = self.obs.object(slot);
        if o.zone() == Zone::Battlefield {
            if self.expert
                && let Some(v) = crate::expert::appraise(self, slot, v)
            {
                return v;
            }
            let d = self.obs.derived(slot);
            // A modal double-faced card played as its land face is worth a land.
            if d.types.intersects(Types::LAND) {
                v = v.min(self.weights.land_max);
            }
            if d.types.intersects(Types::CREATURE) {
                v += self.weights.power
                    * vellum_engine::SignedNumber::to_i32_saturating(d.power).max(0);
            }
            if d.types.intersects(Types::PLANESWALKER) {
                v += self.weights.loyalty
                    * i32::try_from(vellum_engine::Number::to_i64(o.counters().loyalty))
                        .unwrap_or(i32::MAX);
            }
        }
        v
    }

    pub(crate) fn is_land(&self, slot: L::Slot) -> bool {
        self.obs.card(slot).is_some_and(|card| {
            self.t
                .def(card)
                .faces
                .iter()
                .any(|f| f.types.intersects(Types::LAND))
        })
    }

    /// What a card in hand is worth keeping: a land is worth much while lands are short and
    /// little once there are six.
    #[allow(
        clippy::disallowed_methods,
        reason = "the policy's card knowledge reads the printed front face of a card it may play"
    )]
    pub(crate) fn in_hand(&self, slot: L::Slot) -> i32 {
        if !self.is_land(slot) {
            return self.value(slot);
        }
        // To the expert, a modal double-faced card with a spell in front is worth the spell
        // at least.
        let spell = self.expert
            && self
                .obs
                .card(slot)
                .is_some_and(|c| !self.t.def(c).front().types.intersects(Types::LAND));
        let mine = |zone| self.obs.zone(ZoneKey::Of(self.me, zone));
        let lands = (mine(Zone::Hand) | mine(Zone::Battlefield))
            .filter(|s| self.is_land(s))
            .count();
        let land = if lands > 5 { 5 } else { 80 };
        if spell {
            land.max(self.value(slot))
        } else {
            land
        }
    }

    /// Keep a hand of two to five lands, and any hand of five cards or fewer, judging the hand
    /// left once a card per counted mulligan goes to the bottom: the least worth keeping, as
    /// the pick for the bottom ([`Purpose::PutOnBottom`]) takes them.
    pub(crate) fn keep(&self) -> bool {
        let mut kept = self.obs.zone(ZoneKey::Of(self.me, Zone::Hand));
        for _ in 0..self.obs.counted_mulligans(self.me) {
            // Of the least wanted alike, the first in candidate order goes: the policy's pick.
            match kept.min(|slot| (self.in_hand(slot), slot)) {
                Some((_, least)) => kept.remove(least),
                None => break,
            }
        }
        let lands = kept.filter(|slot| self.is_land(slot)).count();
        kept.count() <= 5 || (2..=5).contains(&lands)
    }

    /// Whether `o` is a cast or activation whose least Phyrexian life payment would leave
    /// this seat at five life or less.
    #[cold]
    #[inline(never)]
    pub(super) fn phyrexian_too_costly(&self, o: Opt<L>) -> bool {
        use vellum_engine::Number as _;
        if !matches!(o, Opt::Cast { .. } | Opt::Activate { .. }) {
            return false;
        }
        let least = vellum_engine::phyrexian_least_life(self.obs.shown(), self.t, self.me, o);
        least > 0 && self.obs.player(self.me).life().to_i64() - i64::from(least) <= 5
    }

    /// The score of a priority action or a cast offer; 0 is passing.
    pub(crate) fn action(&self, o: Opt<L>) -> i32 {
        self.action_with::<false>(o)
    }

    fn action_with<const RESTRICTED: bool>(&self, o: Opt<L>) -> i32 {
        if self.rules.hold && self.held(o) {
            return 0;
        }
        match o {
            Opt::PlayLand(slot) => 1000 - self.value(slot),
            Opt::Cast { slot, face, costs } => self.cast(slot, face, costs),
            Opt::Activate { slot, ability } => match ability {
                ObjectAbility::Own(i) => self.activate::<RESTRICTED>(slot, i.get()),
                ObjectAbility::Granted(_) | ObjectAbility::Merged(..) | ObjectAbility::Lent(..) => {
                    0
                }
            },
            _ => 0,
        }
    }

    /// Save instant-speed plays for the opponent's end step, except in windows
    /// where the opportunity could go away or drawing can inform this turn.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face an option casts, or the face up of a permanent"
    )]
    fn held(&self, o: Opt<L>) -> bool {
        let (Opt::Cast { slot, .. } | Opt::Activate { slot, .. }) = o else {
            return false;
        };
        let turn = self.obs.turn();
        let ours = turn.active() == self.me;
        let step = turn.step();
        if step == TurnStep::End
            && (!ours || self.obs.zone(ZoneKey::Of(self.me, Zone::Hand)).count() > 7)
        {
            return false;
        }
        let top = self.obs.stack().last();
        let main = ours
            && top.is_none()
            && matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain);
        let Some(card) = self.obs.card(slot) else {
            return false;
        };
        let face = match o {
            Opt::Cast { face, .. } => face,
            _ => self.obs.object(slot).face(),
        };
        let f = self.t.def(card).face(face);
        if matches!(o, Opt::Cast { .. })
            && self.values.get(card).ends_turn != 0
            && self.before_attacking()
        {
            return true;
        }
        let (ability, permanent_spell) = match o {
            Opt::Cast { costs, .. } => {
                if main
                    && !f.types.intersects(Types::INSTANT)
                    && !f.keywords.intersects(Keywords::FLASH)
                {
                    return false;
                }
                (f.spell_ability_with(costs), !f.is_instant_or_sorcery())
            }
            Opt::Activate {
                ability: ObjectAbility::Own(i),
                ..
            } => {
                let a = &f.abilities[i.index()];
                if main && a.cost().loyalty_change().is_some() {
                    return false;
                }
                (Some(a), false)
            }
            // The policy already scores granted abilities as a pass.
            _ => return false,
        };

        if main {
            return !(face == FaceIx::FRONT
                && ability.is_some_and(|a| self.values.get(card).draws(index_of(f, a))));
        }

        let target = ability.and_then(|a| a.targets().first());
        let enters_target = if permanent_spell {
            targeted_enters(f).next().and_then(|a| a.targets().first())
        } else {
            None
        };
        let response_target = if permanent_spell {
            enters_target
        } else {
            target
        };
        if top.is_some_and(|e| e.controller() != self.me && e.spell().is_some())
            && response_target.is_some_and(|spec| spec.kind.spells())
        {
            return false;
        }
        if ours {
            let combat = matches!(
                step,
                TurnStep::BeginningOfCombat
                    | TurnStep::DeclareAttackers
                    | TurnStep::DeclareBlockers
                    | TurnStep::FirstStrikeDamage
                    | TurnStep::CombatDamage
                    | TurnStep::EndOfCombat
            );
            !(combat && (target.is_some() || enters_target.is_some()))
        } else {
            !self
                .obs
                .battlefield()
                .iter()
                .any(|&slot| self.obs.object(slot).is_attacking() && self.creature(slot))
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face an option casts, or the face up of a permanent"
    )]
    pub(crate) fn cast(&self, slot: L::Slot, face: FaceIx, costs: Castings) -> i32 {
        let Some(card) = self.obs.card(slot) else {
            return 0;
        };
        let info = self.values.get(card);
        let f = self.t.def(card).face(face);
        if info.wheel && self.obs.zone(ZoneKey::Of(self.me, Zone::Hand)).count() > 3 {
            return 0;
        }
        if info.never_cast {
            return 0;
        }
        let drains = info.draws != 0
            && f.abilities
                .iter()
                .enumerate()
                .any(|(i, a)| a.kind() == AbilityKind::Triggered && info.draws(i as u8));
        if face == FaceIx::FRONT && drains && !self.may_draw() {
            return 0;
        }
        let mut v = i32::from(info.value);
        let mut evoked = false;
        for option in costs.paid(f) {
            v += match option {
                // Escape and flashback: a card back from the graveyard, for its cost. Buyback:
                // the card back in hand. Mutate: a cheaper creature whose mutate ability
                // triggers, on one already there.
                CastingOption::Kicker { .. }
                | CastingOption::Offspring(_)
                | CastingOption::Replicate(_)
                | CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Buyback(_)
                | CastingOption::Mutate { .. } => 10,
                // Miracle: the same spell, cheaper, as its card is drawn.
                CastingOption::Morph(_)
                | CastingOption::Megamorph(_)
                | CastingOption::Disguise(_)
                | CastingOption::Fuse
                | CastingOption::Prototype { .. }
                | CastingOption::Miracle(_)
                // Not offered until each mechanism is built, and unvalued until then.
                | CastingOption::Madness(_)
                | CastingOption::Foretell(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bestow(_)
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Bargain
                | CastingOption::Casualty(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Multikicker(_)
                | CastingOption::Aftermath => 0,
                // Dash trades a lasting blocker for an immediate attacker and keeps the card.
                CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_) => -10,
                // Evoke trades the permanent for its enters ability
                // ([CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a)):
                // "When this permanent enters, if its evoke cost was paid, its controller
                // sacrifices it."
                CastingOption::Evoke { .. } => {
                    evoked = true;
                    -30
                }
                CastingOption::Gift => self.gift_worth(f),
                // What it costs besides mana, as Force of Will's card from hand and life.
                CastingOption::Alternative {
                    condition,
                    cost,
                    parts,
                } => {
                    use vellum_engine::Number as _;
                    let life_cost: i64 = parts
                        .iter()
                        .filter_map(|part| match part {
                            CostPart::Life(amount) => Some(i64::from(*amount)),
                            _ => None,
                        })
                        .sum();
                    if life_cost > 0 && self.obs.player(self.me).life().to_i64() - life_cost <= 5 {
                        return 0;
                    }
                    if condition.is_some() && cost.is_zero() && parts.is_empty() {
                        10
                    } else {
                        -20
                    }
                }
            };
        }
        // Overloaded, a spell hits each permanent its first target's filter accepts
        // ([CR 702.96a](https://yawgatog.com/resources/magic-rules/#R70296a)): "change its
        // text by replacing all instances of the word 'target' with the word 'each.'"
        let overloaded = costs
            .paid(f)
            .any(|o| matches!(o, CastingOption::Overload { .. }));
        if overloaded
            && let Some(spec) = f.spell_ability().and_then(|a| a.targets().first())
            && self.sweep(spec) < self.weights.removal_min
        {
            return 0;
        }
        match f.spell_ability_with(costs) {
            Some(a) if face == FaceIx::FRONT && info.draws(index_of(f, a)) && !self.may_draw() => 0,
            Some(a) => {
                let i = index_of(f, a);
                self.worth_targeting(a, info.friendly(i), info.bounces(i), v, false)
            }
            None => self.enters_worth(f, info, v, self.rules.waste && evoked),
        }
    }

    /// What promising `f`'s gift is worth. Gift gives an opponent something (CR 702.174d-i),
    /// so it is promised only for what the promise unlocks: an ability other than the gift
    /// that has an effect only if the gift was promised and whose first target would hit
    /// something worth hitting among the permanents in sight, as Scrapshooter's "destroy
    /// target artifact or enchantment an opponent controls".
    fn gift_worth(&self, f: &Face) -> i32 {
        let unlocks = f.abilities.iter().any(|a| {
            a.gift().is_none()
                && a.condition().is_some_and(|c| {
                    *c == vellum_engine::card::Condition::Paid(
                        vellum_engine::card::CastingKind::Gift,
                    )
                })
                && a.targets().first().is_some_and(|spec| self.sweep(spec) > 0)
        });
        if unlocks { 5 } else { -10 }
    }

    /// `v` for a permanent spell, or 0 for a noncreature one whose targeted enters trigger
    /// would find nothing worth it: Portable Hole cast onto a board with no nonland permanent of
    /// mana value 2 or less exiles nothing, for the trigger is removed from the stack
    /// ([CR 603.3d](https://yawgatog.com/resources/magic-rules/#R6033d)): "If a choice is required when the
    /// triggered ability goes on the stack but no legal choices can be made for it, ... the
    /// ability is simply removed from the stack." A creature keeps its body unless
    /// the waste rule is pricing an evoke, which must have a worthwhile target.
    fn enters_worth(&self, f: &Face, info: CardInfo, v: i32, require_target: bool) -> i32 {
        if f.types.intersects(Types::CREATURE) && !require_target {
            return v;
        }
        let mut enters = targeted_enters(f).peekable();
        if require_target && enters.peek().is_none() {
            return 0;
        }
        enters.fold(v, |v, a| {
            let i = index_of(f, a);
            self.worth_targeting(a, info.friendly(i), info.bounces(i), v, require_target)
        })
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reads an ability by its place on the face up of its permanent"
    )]
    fn activate<const RESTRICTED: bool>(&self, slot: L::Slot, i: u8) -> i32 {
        let Some(card) = self.obs.card(slot) else {
            return 0;
        };
        let info = self.values.get(card);
        if info.never(i) {
            return 0;
        }
        let o = self.obs.object(slot);
        if o.face() == FaceIx::FRONT && info.draws(i) && !self.may_draw() {
            return 0;
        }
        if o.face() == FaceIx::FRONT && info.empties(i) {
            return i32::from(self.obs.library(self.me).len() <= 7) * 1000;
        }
        if o.face() == FaceIx::FRONT
            && info.scored_apart(i)
            && let Some(worth) = self.apart_worth(slot, info, i)
        {
            return worth;
        }
        let a = &self.t.def(card).face(o.face()).abilities[usize::from(i)];
        if RESTRICTED && let Some(worth) = self.limited_worth(slot, a) {
            return worth;
        }
        if a.taps_for_keyword()
            && let Some(worth) = self.mount_worth(slot, a)
        {
            return worth;
        }
        // An Equipment that is already attached stays where it is: with two creatures to
        // move it between, as Lightning Greaves (whose shroud makes its host an illegal target)
        // does, equipping again and again passes priority to nobody and never ends the turn.
        if matches!(
            a.body(),
            Behavior::Data(Effect::Attach {
                objects: Objects::This,
                ..
            })
        ) && o.attached_to().is_some()
        {
            return 0;
        }
        let cost = a.cost();
        // `Cost::does` answers only for a cost that sacrifices the source itself.
        if cost.parts().iter().any(|part| {
            matches!(
                part,
                CostPart::Chosen(vellum_engine::card::CostAction::Sacrifice, _)
            )
        }) && let Some(worth) = self.land_sacrifice_worth(a)
        {
            return worth;
        }
        if cost.parts().contains(&CostPart::SACRIFICE)
            && let Some(worth) = self.exile_play_worth(slot, a)
        {
            return worth;
        }
        if RESTRICTED && super::targets::return_cost_untap(a) {
            return self.untap_worth(slot, i, a);
        }
        if a.is_cycling()
            && let Some(worth) = self.x_cycling_worth(self.t.def(card).face(o.face()), a)
        {
            return worth;
        }
        // An ability with {X} in its cost activated with no mana to spare for X is activated
        // for X = 0, which does the least the ability can, and could be activated so again and
        // again, as Illusionary Mask's would offer only cards that cost nothing each time.
        let mana = a.cost().mana;
        if mana.x > 0 && self.untapped_mana_sources(self.me) <= usize::from(mana.mana_value()) {
            return 0;
        }
        let v = match a.cost().loyalty_change() {
            Some(l) if l >= 0 => 20,
            Some(l) if l <= -8 => 200,
            Some(l) => 20 + 5 * i32::from(-l),
            // Plotting or foretelling a card trades a card in hand for a later cast, as
            // cycling trades it for another card: scored as low, below casting anything.
            None if a.is_special_action() => 3,
            None if cost.does(vellum_engine::card::CostAction::Discard) => {
                if cost.parts().len() > 1 && a.is_cycling() && !self.can_spare_cycling_cost(a) {
                    return 0;
                }
                3
            }
            None => 15,
        };
        self.worth_targeting(a, info.friendly(i), info.bounces(i), v, false)
    }

    /// Value the public card a self-sacrificing ability would let us play, less the
    /// battlefield value we give up. An empty selection makes the activation worthless.
    fn exile_play_worth(&self, source: L::Slot, ability: &Ability) -> Option<i32> {
        let Behavior::Data(Effect::Sequence(
            [
                Effect::Choose {
                    player: Players::You,
                    among:
                        Objects::All {
                            zone: Zone::Exile,
                            filter:
                                Filter::All(
                                    [
                                        Filter::Owned(Players::EachOpponent),
                                        Filter::WithCounter(kind),
                                    ],
                                ),
                        },
                    ..
                },
                Effect::PermitCast {
                    player: Players::You,
                    cards: Objects::Those,
                    ..
                },
            ],
        )) = ability.body()
        else {
            return None;
        };
        let best = self
            .obs
            .zone_owners(Zone::Exile)
            .in_seat_order()
            .filter(|&seat| seat != self.me)
            .filter_map(|seat| {
                self.obs
                    .zone(ZoneKey::Of(seat, Zone::Exile))
                    .filter(|slot| {
                        self.obs.card(slot).is_some()
                            && !vellum_engine::Number::is_zero(
                                self.obs.shown().counters_of(slot, *kind),
                            )
                    })
                    .max(|slot| self.value(slot))
            })
            .max()
            .unwrap_or(0);
        Some((best - self.value(source)).max(0))
    }

    /// How many untapped permanents of ours have a mana ability on their face up: about the
    /// most mana we could pay now.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads an ability by its place on the face up of its permanent"
    )]
    pub(super) fn untapped_mana_sources(&self, who: Seat) -> usize {
        self.obs
            .battlefield()
            .iter()
            .filter(|&&slot| {
                let o = self.obs.object(slot);
                self.obs.controller(slot) == who
                    && !o.is_tapped()
                    && !o.face().is_face_down()
                    && self.obs.card(slot).is_some_and(|card| {
                        self.t
                            .def(card)
                            .face(o.face())
                            .abilities
                            .iter()
                            .any(|a| a.kind() == AbilityKind::Mana)
                    })
            })
            .map(|&slot| usize::try_from(self.obs.shown().multiplicity(slot)).unwrap_or(usize::MAX))
            .fold(0usize, usize::saturating_add)
    }

    /// Whether drawing by choice is safe: our library holds more than [`LIBRARY_LOW`] cards
    /// (twice that in the shared-deck format, where the opponent's draws take from it too and
    /// it runs out twice as fast), we hold a wheel to refill it, or a permanent of ours wins us the game instead of the
    /// draw from an empty library that would lose it
    /// ([CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b)): "If a player
    /// attempted to draw a card from a library with no cards in it since the last time
    /// state-based actions were checked, that player loses the game."
    pub(crate) fn may_draw(&self) -> bool {
        if let Some(may) = self.may_draw.get() {
            return may;
        }
        let may = self.find_may_draw();
        self.may_draw.set(Some(may));
        may
    }

    fn find_may_draw(&self) -> bool {
        let low = if self.obs.shares_zones() {
            2 * LIBRARY_LOW
        } else {
            LIBRARY_LOW
        };
        self.obs.library(self.me).len() > low
            || self
                .obs
                .zone(ZoneKey::Of(self.me, Zone::Hand))
                .any(|s| self.info(s).is_some_and(|info| info.wheel))
            || self.wins_from_empty(self.me)
    }

    /// Whether `who` controls a permanent that wins them the game instead of the draw from an
    /// empty library, as Jace, Wielder of Mysteries: "If you would draw a card while your
    /// library has no cards in it, you win the game instead."
    #[allow(
        clippy::disallowed_methods,
        reason = "reads an ability by its place on the face up of its permanent"
    )]
    pub(crate) fn wins_from_empty(&self, who: Seat) -> bool {
        self.obs.battlefield().iter().any(|&slot| {
            self.obs.controller(slot) == who
                && self.obs.card(slot).is_some_and(|card| {
                    self.values.get(card).wins_instead
                        && self
                            .t
                            .def(card)
                            .face(self.obs.object(slot).face())
                            .abilities
                            .iter()
                            .any(vellum_engine::wins_instead_of_drawing)
                })
        })
    }

    pub(crate) fn creature(&self, slot: L::Slot) -> bool {
        self.obs.derived(slot).types.intersects(Types::CREATURE)
    }

    pub(crate) fn best_block(&self, blocker: L::Slot) -> Option<i32> {
        self.obs
            .battlefield()
            .iter()
            .filter_map(|&a| self.block(blocker, a))
            .max()
    }

    /// The score of assigning `amount` combat damage to `recipient` in an exact division:
    /// when `me` controls `recipient` (dividing opposing damage because of banding), absorb
    /// as much non-lethal damage as possible and avoid killing valuable creatures; when the
    /// opponent controls `recipient`, prefer exact lethal over overkill or partial damage.
    pub(super) fn damage_share(&self, recipient: Option<L::Slot>, amount: u8) -> i32 {
        use vellum_engine::Number as _;
        let Some(slot) = recipient else {
            return i32::from(amount);
        };
        let lethal = (self.obs.derived(slot).toughness.to_i64()
            - self.obs.object(slot).damage().to_i64())
        .max(0);
        let dealt = i64::from(amount);
        if self.obs.controller(slot) == self.me {
            if dealt < lethal {
                100 + i32::from(amount)
            } else {
                -self.value(slot) + i32::from(amount)
            }
        } else if lethal > 0 && dealt == lethal {
            200 + self.value(slot)
        } else if lethal > 0 && dealt > lethal {
            100 + self.value(slot) - i32::try_from(dealt - lethal).unwrap_or(i32::MAX)
        } else if amount == 0 {
            50
        } else {
            i32::from(amount)
        }
    }
}

fn targeted_enters(face: &Face) -> impl Iterator<Item = &'static Ability> {
    face.abilities.iter().filter(|a| {
        a.kind() == AbilityKind::Triggered
            && a.trigger().is_some_and(|t| t.is_this(TriggerEvent::Enters))
            && !a.targets().is_empty()
    })
}

/// Whose objects a filter requires, if it says.
pub(crate) fn whose(f: &Filter) -> Option<&'static Players> {
    match f {
        Filter::Whose(players) => Some(players),
        Filter::All(fs) => fs.iter().find_map(whose),
        _ => None,
    }
}

/// The index of one of a face's abilities.
pub(crate) fn index_of(face: &Face, a: &Ability) -> u8 {
    face.abilities
        .iter()
        .position(|b| std::ptr::eq(a, b))
        .map_or(u8::MAX, |i| i as u8)
}

/// Specialized scoring is reached only in games whose cards need it. The common
/// scoring loop has no ability-use test in its priority or target candidate scores.
#[cold]
#[inline(never)]
pub(super) fn special_choice<L: Layout>(
    policy: &Policy<'_, L>,
    d: &Decision<L>,
    pick: &mut Pick<'_, '_>,
) -> Option<Choice> {
    let restricts = policy.t.can(Capability::AbilityUsedThisTurn);
    match d.kind {
        DecisionKind::Priority | DecisionKind::CastOffer if restricts => {
            Some(pick.choose(d, |c| priority_with_special_costs::<L, true>(policy, d, c)))
        }
        DecisionKind::Priority | DecisionKind::CastOffer => {
            Some(pick.choose(d, |c| priority_with_special_costs::<L, false>(policy, d, c)))
        }
        DecisionKind::Target if restricts => {
            let scores = policy.untap_target_scores()?;
            Some(pick.choose(d, scores))
        }
        _ => None,
    }
}

/// Scores a priority or cast-offer candidate in a game with an alternative-cost rule or
/// Phyrexian mana: skips paid casts offered free, and skips priority casts or activations
/// whose least Phyrexian life payment leaves life at five or less. Out of line.
#[cold]
#[inline(never)]
fn priority_with_special_costs<L: Layout, const RESTRICTED: bool>(
    p: &Policy<'_, L>,
    d: &Decision<L>,
    c: Candidate<L>,
) -> Option<i32> {
    let o = c.option()?;
    if p.t.can(Capability::AlternativeCostRule)
        && let Opt::Cast { slot, face, costs } = o
        && !costs.is_free()
        && let Candidates::Options(options) = &d.candidates
    {
        let free = Opt::Cast {
            slot,
            face,
            costs: costs.with_free(),
        };
        if options.iter().any(|&other| other == free) {
            return None;
        }
    }
    if d.kind == DecisionKind::Priority
        && let Opt::Cast { slot, costs, .. } = o
        && costs.is_free()
        && p.t.can(Capability::Dungeons)
        && p.t.can(Capability::AlternativeCostRule)
        && super::dungeon::repeated_venture(p, slot)
    {
        return None;
    }
    if p.t.can(Capability::Phyrexian)
        && d.kind == DecisionKind::Priority
        && p.phyrexian_too_costly(o)
    {
        return None;
    }
    match (d.kind, o) {
        (DecisionKind::CastOffer, Opt::Cast { slot, face, costs }) => {
            Some(p.cast(slot, face, costs))
        }
        (DecisionKind::CastOffer, Opt::Pass) => Some(0),
        (DecisionKind::CastOffer, _) => None,
        _ => Some(p.action_with::<RESTRICTED>(o)),
    }
}
