//! Combat evaluation for rollout decisions.

use vellum_engine::card::Keywords;
use vellum_engine::state::AttackTarget;
use vellum_engine::table::Capability;
use vellum_engine::{Decision, Layout, Seat, TurnStep};

use super::Policy;
use crate::values::CardInfo;

impl<L: Layout> Policy<'_, L> {
    /// The score of activating ability `i` of the permanent in `slot` where a rule of its own
    /// decides it ([`CardInfo::scored_apart`]), or `None` where it is scored as any other. A
    /// return that protects its source is worth what it protects, and an unattach waits until
    /// our creatures have attacked, as it would take an Equipment's bonus off one.
    #[cold]
    #[inline(never)]
    pub(super) fn apart_worth(&self, slot: L::Slot, info: CardInfo, i: u8) -> Option<i32> {
        if info.bounce_to_protect(i) {
            return Some(self.bounce_protection_worth(slot));
        }
        (info.after_combat(i) && self.before_attacking()).then_some(0)
    }

    /// Whether it is our turn before attackers are declared and we control a creature that
    /// could attack now: untapped, with power, and not summoning sick unless it has haste. A
    /// spell that ends the turn waits until combat is over, for the game "skips straight to
    /// the cleanup step" ([CR 725.1c](https://yawgatog.com/resources/magic-rules/#R7251c))
    /// and the attack never happens. Day's Undoing cast in the first main phase by a player
    /// with two Dandâns ready to attack threw away eight damage.
    pub(super) fn before_attacking(&self) -> bool {
        let turn = self.obs.turn();
        if turn.active() != self.me
            || !matches!(
                turn.step(),
                TurnStep::Upkeep
                    | TurnStep::Draw
                    | TurnStep::PrecombatMain
                    | TurnStep::BeginningOfCombat
            )
        {
            return false;
        }
        self.obs.battlefield().iter().any(|&slot| {
            let o = self.obs.object(slot);
            let derived = self.obs.derived(slot);
            let (power, keywords) = (derived.power, derived.keywords);
            self.obs.controller(slot) == self.me
                && self.creature(slot)
                && !o.is_tapped()
                && power > <L::Pt as vellum_engine::Number>::ZERO
                && (!o.is_summoning_sick() || keywords.intersects(Keywords::HASTE))
        })
    }

    /// Whether an attacking creature attacks a player, rather than a planeswalker or nothing.
    pub(crate) fn attacks_player(&self, attacker: L::Slot) -> bool {
        matches!(
            self.obs.object(attacker).attack_target(),
            Some(AttackTarget::Player(_))
        )
    }

    /// Whether `blocker` could not block `attacker`, by evasion
    /// ([CR 702.9b](https://yawgatog.com/resources/magic-rules/#R7029b)): "A creature with
    /// flying can't be blocked except by creatures with flying and/or reach." Shadow, fear,
    /// intimidate, skulk and horsemanship are read only in a game with a card that has them.
    pub(crate) fn evades(&self, attacker: L::Slot, blocker: L::Slot) -> bool {
        let has = |slot: L::Slot, k: Keywords| self.obs.derived(slot).keywords.intersects(k);
        (has(attacker, Keywords::FLYING) && !has(blocker, Keywords::FLYING.union(Keywords::REACH)))
            || (self.t.can(Capability::Shadow)
                && has(attacker, Keywords::SHADOW) != has(blocker, Keywords::SHADOW))
            || (has(attacker, Self::RESTRICTS_BLOCKERS)
                && self.t.can(Capability::CombatRequirements)
                && self.restricts_blocker(attacker, blocker))
    }

    /// The attacker's keywords [`Self::restricts_blocker`] reads.
    const RESTRICTS_BLOCKERS: Keywords = Keywords::FEAR
        .union(Keywords::INTIMIDATE)
        .union(Keywords::SKULK)
        .union(Keywords::HORSEMANSHIP);

    /// Whether the attacker's fear, intimidate, skulk or horsemanship keeps `blocker` from
    /// blocking it, as the rules engine's blocking restrictions say (see CR 702.36b,
    /// CR 702.13b, CR 702.118b, CR 702.31b): fear allows only artifact or black blockers,
    /// intimidate only artifact blockers or those sharing a color, skulk no blocker of greater
    /// power, and horsemanship only blockers with horsemanship.
    #[cold]
    #[inline(never)]
    fn restricts_blocker(&self, attacker: L::Slot, blocker: L::Slot) -> bool {
        use vellum_engine::card::{Colors, Types};
        let (a, b) = (self.obs.derived(attacker), self.obs.derived(blocker));
        let artifact = b.types.contains(Types::ARTIFACT);
        (a.keywords.contains(Keywords::FEAR) && !artifact && !b.colors.contains(Colors::BLACK))
            || (a.keywords.contains(Keywords::INTIMIDATE)
                && !artifact
                && !b.colors.intersects(a.colors))
            || (a.keywords.contains(Keywords::SKULK) && { b.power } > { a.power })
            || (a.keywords.contains(Keywords::HORSEMANSHIP)
                && !b.keywords.contains(Keywords::HORSEMANSHIP))
    }

    /// Whether `by`'s power is at least the damage left to kill `slot`.
    pub(crate) fn kills(&self, by: L::Slot, slot: L::Slot) -> bool {
        use vellum_engine::Number as _;
        let left =
            self.obs.derived(slot).toughness.to_i64() - self.obs.object(slot).damage().to_i64();
        self.obs.derived(by).power.to_i64() >= left
    }

    /// No untapped creature of the opponent that could block `attacker` would kill it, and
    /// it deals damage.
    pub(crate) fn safe_attack(&self, attacker: L::Slot) -> bool {
        let power = self.obs.derived(attacker).power;
        power > <L::Pt as vellum_engine::Number>::ZERO
            && !self.obs.battlefield().iter().any(|&b| {
                self.obs.controller(b) != self.me
                    && self.creature(b)
                    && !self.obs.object(b).is_tapped()
                    && !self.evades(attacker, b)
                    && self.kills(b, attacker)
            })
    }

    /// The attacker’s value as a score above passing, if it can attack safely.
    #[inline]
    pub(in crate::rollout) fn attack_score(&self, attacker: L::Slot) -> Option<i32> {
        self.safe_attack(attacker).then(|| 1 + self.value(attacker))
    }

    /// The score of attacking `walker`, against 0 for the player: its value, unless the
    /// attackers already declared at it deal all its loyalty. Damage dealt to a planeswalker
    /// removes that much loyalty
    /// ([CR 120.3c](https://yawgatog.com/resources/magic-rules/#R1203c)): "Damage dealt to
    /// a planeswalker causes that many loyalty counters to be removed from that
    /// planeswalker."
    pub(crate) fn walker_target(&self, walker: L::Slot, aimed: Option<L::Slot>) -> i32 {
        use vellum_engine::Number as _;
        if self
            .obs
            .derived(walker)
            .types
            .contains(vellum_engine::card::Types::BATTLE)
        {
            return self.battle_target(walker, aimed);
        }
        let sent: i64 = self
            .obs
            .battlefield()
            .iter()
            .filter(|&&a| {
                let o = self.obs.object(a);
                self.obs.controller(a) == self.me && o.attacked_planeswalker() == Some(walker)
            })
            .map(|&a| {
                let power = self.obs.derived(a).power.to_i64().max(0);
                let mult = i64::try_from(self.obs.shown().multiplicity(a)).unwrap_or(i64::MAX);
                power.saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add);
        if sent < self.obs.object(walker).counters().loyalty.to_i64() {
            self.value(walker)
        } else {
            -1
        }
    }

    /// The score of attacking `battle` with `aimed`, the creature being declared, against 0 for
    /// the player, read as a planeswalker is ([`Self::walker_target`]): the battle's value
    /// when the attackers declared at it and `aimed` together remove its last defense counter
    /// (see CR 120.3h) and no untapped creature of the defending player could block `aimed`,
    /// and otherwise below the player. Defeating a Siege its controller attacks casts its back
    /// face, which the battle's value stands for.
    #[cold]
    #[inline(never)]
    fn battle_target(&self, battle: L::Slot, aimed: Option<L::Slot>) -> i32 {
        use vellum_engine::Number as _;
        let power = |a: L::Slot| {
            let power = self.obs.derived(a).power.to_i64().max(0);
            let mult = i64::try_from(self.obs.shown().multiplicity(a)).unwrap_or(i64::MAX);
            power.saturating_mul(mult)
        };
        let sent: i64 = self
            .obs
            .battlefield()
            .iter()
            .filter(|&&a| {
                self.obs.controller(a) == self.me
                    && self.obs.object(a).attack_target() == Some(AttackTarget::Battle(battle))
            })
            .map(|&a| power(a))
            .fold(0i64, i64::saturating_add);
        let Some(aimed) = aimed else {
            return -1;
        };
        let unblockable = !self.obs.battlefield().iter().any(|&b| {
            self.obs.controller(b) != self.me
                && self.creature(b)
                && !self.obs.object(b).is_tapped()
                && !self.evades(aimed, b)
        });
        let defense = self
            .obs
            .counters(battle)
            .get(vellum_engine::state::CounterKind::Defense)
            .to_i64();
        if unblockable && sent.saturating_add(power(aimed)) >= defense {
            self.value(battle).max(1)
        } else {
            -1
        }
    }

    /// The score of attacking the defending player `seat` of a game with several with
    /// `aimed`, the creature being declared, against a planeswalker's
    /// [`Self::walker_target`]: far above anything when our creatures that could connect deal
    /// at least `seat`'s life, else 0 for the opponent who threatens most
    /// ([`Self::leader`]) and below that for the others.
    #[cold]
    #[inline(never)]
    pub(crate) fn player_target(&self, seat: Seat, aimed: Option<L::Slot>) -> i32 {
        use vellum_engine::Number as _;
        if self.reach(seat, aimed) >= self.obs.player(seat).life().to_i64() {
            1000
        } else if seat == self.leader() {
            0
        } else {
            -1
        }
    }

    /// The power of our creatures that could connect with `seat`: those attacking it,
    /// `aimed`, and the untapped ones not attacking that could attack safely
    /// ([`Self::safe_attack`]).
    fn reach(&self, seat: Seat, aimed: Option<L::Slot>) -> i64 {
        use vellum_engine::Number as _;
        self.obs
            .battlefield()
            .iter()
            .filter(|&&a| self.obs.controller(a) == self.me && self.creature(a))
            .filter(|&&a| {
                let o = self.obs.object(a);
                Some(a) == aimed
                    || match o.attack_target() {
                        Some(AttackTarget::Player(p)) => p == seat,
                        Some(_) => false,
                        None => !o.is_tapped() && self.safe_attack(a),
                    }
            })
            .map(|&a| {
                let power = self.obs.derived(a).power.to_i64().max(0);
                let mult = i64::try_from(self.obs.shown().multiplicity(a)).unwrap_or(i64::MAX);
                power.saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add)
    }

    /// Whether `slot` is an opponent's creature attacking us or a planeswalker of ours: a
    /// player blocks only those (see CR 802.4a). An attacker whose planeswalker left combat
    /// attacks nobody and still counts.
    pub(crate) fn attacking(&self, slot: L::Slot) -> bool {
        self.obs.controller(slot) != self.me
            && self.obs.object(slot).is_attacking()
            && (self.obs.shown().defending_player(slot)).is_none_or(|p| p == self.me)
    }

    pub(crate) fn blocked(&self, attacker: L::Slot) -> bool {
        self.obs.battlefield().iter().any(|&b| {
            let o = self.obs.object(b);
            o.blocks(attacker)
        })
    }

    /// The damage the attackers not yet blocked would deal us.
    pub(crate) fn unblocked_damage(&self) -> i64 {
        use vellum_engine::Number as _;
        self.obs
            .battlefield()
            .iter()
            .filter(|&&a| self.attacking(a) && self.attacks_player(a) && !self.blocked(a))
            .map(|&a| {
                let power = self.obs.derived(a).power.to_i64().max(0);
                let mult = i64::try_from(self.obs.shown().multiplicity(a)).unwrap_or(i64::MAX);
                power.saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add)
    }

    /// Whether the attackers not yet blocked would give us the poison counters we have left
    /// before ten lose the game (see CR 704.5c): each one's total toxic value
    /// (see CR 702.164b). A game with no card that has toxic never asks.
    #[cold]
    #[inline(never)]
    fn unblocked_poison_lethal(&self) -> bool {
        use vellum_engine::Number as _;
        let s = self.obs.shown();
        let poison = s
            .player_counters_of(self.me, vellum_engine::state::CounterKind::Poison)
            .to_i64();
        let left = i64::from(vellum_engine::Format::CONSTRUCTED.losses().poison) - poison;
        let given: i64 = self
            .obs
            .battlefield()
            .iter()
            .filter(|&&a| self.attacking(a) && self.attacks_player(a) && !self.blocked(a))
            .map(|&a| {
                let toxic: i64 = s
                    .abilities(self.t, a)
                    .filter_map(|(_, ability)| ability.toxic_value())
                    .map(i64::from)
                    .sum();
                let mult = i64::try_from(s.multiplicity(a)).unwrap_or(i64::MAX);
                toxic.saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add);
        given > 0 && given >= left
    }

    /// The score of `blocker` blocking `attacker`, if it is a block worth making: killing it
    /// and surviving, trading up, surviving, or chumping when the damage would be lethal.
    pub(crate) fn block(&self, blocker: L::Slot, attacker: L::Slot) -> Option<i32> {
        use vellum_engine::{Number as _, SignedNumber as _};
        if !self.attacking(attacker) || self.blocked(attacker) || self.evades(attacker, blocker) {
            return None;
        }
        let (kill, die) = (self.kills(blocker, attacker), self.kills(attacker, blocker));
        let (va, vb) = (self.value(attacker), self.value(blocker));
        let power = self.obs.derived(attacker).power.to_i32_saturating().max(0);
        match (kill, die) {
            (true, false) => Some(300 + va),
            (true, true) if va >= vb => Some(200 + va - vb),
            (false, false) => Some(100 + power),
            _ if (self.unblocked_damage() >= self.obs.player(self.me).life().to_i64()
                || (self.t.can(Capability::DamageKeywords) && self.unblocked_poison_lethal()))
                && self.attacks_player(attacker) =>
            {
                // Above declining (0) at any blocker value, the cheapest blocker first.
                Some(20 + power - vb / 10)
            }
            _ => None,
        }
    }

    /// Whether to have the creatures a "you may have [first] fight [second]" is about fight:
    /// yes unless the deciding player's creature would die and the other would survive, read
    /// from the power, toughness, marked damage and deathtouch of both, which the deciding
    /// player can see. A yes to every fight would throw a creature away into a bigger one.
    #[cold]
    #[inline(never)]
    pub(crate) fn fight_worth(&self, d: &Decision<L>) -> bool {
        let ours = |slot| self.obs.controller(slot) == self.me;
        let (Some(mine), Some(other)) = (
            d.about.filter(ours).sole(),
            d.about.filter(|slot| !ours(slot)).sole(),
        ) else {
            return true;
        };
        !self.fight_kills(other, mine) || self.fight_kills(mine, other)
    }

    /// Whether the damage `by` deals in a fight is lethal to `slot`: its power, if more than 0,
    /// is at least the toughness `slot` has left, or `by` has deathtouch (see CR 702.2b).
    fn fight_kills(&self, by: L::Slot, slot: L::Slot) -> bool {
        use vellum_engine::Number as _;
        let power = self.obs.derived(by).power.to_i64();
        power > 0
            && (self.obs.derived(by).keywords.contains(Keywords::DEATHTOUCH)
                || self.kills(by, slot))
    }
}
