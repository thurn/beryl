//! The rollout policy's judgement of targets: whether a targeted ability has a target worth
//! it, and which candidate target it prefers.

use vellum_engine::card::{
    Ability, CardDef, CostAction, CostPart, Face, FaceAbility, Keywords, ObjectAbility, Players,
    TargetKind, TargetSpec, Types,
};
use vellum_engine::layout::Queue;
use vellum_engine::state::StackEntry;
use vellum_engine::{Layout, Opt, Seat, TurnStep, Zone, ZoneKey};

use super::Candidate;
use super::policy::{Policy, index_of, whose};

/// The base score of a harmful effect's candidate that another opponent than the one who
/// threatens most controls: above choosing none (500), below the leader's (1000).
const OTHER_OPPONENT: i32 = 600;

/// A return-to-hand cost can undo the untap if the permanent chosen for the cost is
/// also the target. Recasting the returned permanent lets the same play repeat.
pub(super) fn return_cost_untap(ability: &Ability) -> bool {
    use vellum_engine::card::{Behavior, Effect, Objects};
    ability.is_once_each_turn()
        && ability.cost().does(CostAction::ReturnToHand)
        && matches!(
            ability.body(),
            Behavior::Data(Effect::Untap(Objects::Target(_)))
        )
}

impl<L: Layout> Policy<'_, L> {
    /// Returning a creature is worth protecting the source against visible lethal damage or
    /// destruction. Skip the activation when the source is already indestructible or has no
    /// other creature to return.
    #[cold]
    #[inline(never)]
    pub(super) fn bounce_protection_worth(&self, source: L::Slot) -> i32 {
        use vellum_engine::Number as _;
        use vellum_engine::card::{Amount, Behavior, Effect, Objects, Recipients};

        let derived = self.obs.derived(source);
        let Some(threat) = self.obs.stack().last() else {
            return 0;
        };
        if threat.controller() == self.me || derived.keywords.contains(Keywords::INDESTRUCTIBLE) {
            return 0;
        }
        let spec = match threat.ability_in(self.t).map(Ability::body) {
            Some(Behavior::Data(Effect::Destroy {
                objects: Objects::Target(spec),
                ..
            })) => *spec,
            Some(Behavior::Data(Effect::DealDamage {
                to:
                    Recipients::Permanents(Objects::Target(spec))
                    | Recipients::Both(_, Objects::Target(spec)),
                amount: Amount::Fixed(damage),
                ..
            })) if i64::from(*damage) + self.obs.object(source).damage().to_i64()
                >= derived.toughness.to_i64() =>
            {
                *spec
            }
            _ => return 0,
        };
        let source_ref = self.obs.shown().object_ref(source);
        let aimed_at_source = threat
            .targets
            .iter()
            .any(|target| target.spec() == spec && target.as_object() == Some(source_ref));
        if aimed_at_source
            && self.obs.battlefield().iter().any(|&slot| {
                slot != source
                    && self.obs.controller(slot) == self.me
                    && self.obs.derived(slot).types.intersects(Types::CREATURE)
            })
        {
            15
        } else {
            0
        }
    }

    /// An untap alone is worth returning a permanent only if a tapped permanent we
    /// control can benefit.
    #[cold]
    #[inline(never)]
    pub(super) fn untap_worth(&self, source: L::Slot, index: u8, ability: &Ability) -> i32 {
        let Some(spec) = ability.targets().first() else {
            return 0;
        };
        let words = self.obs.ability_words(source, ObjectAbility::own(index));
        let only_payment = self.only_return_payment(source, ability, &words);
        let useful_target = self.obs.battlefield().iter().copied().any(|slot| {
            self.obs.controller(slot) == self.me
                && Some(slot) != only_payment
                && self.obs.object(slot).is_tapped()
                && self.obs.matches(self.t, &spec.filter, slot, &words)
        });
        if useful_target { 15 } else { 0 }
    }

    fn only_return_payment(
        &self,
        source: L::Slot,
        ability: &Ability,
        words: &vellum_engine::card::Words,
    ) -> Option<L::Slot> {
        ability.cost().parts().iter().find_map(|part| match part {
            CostPart::Chosen(CostAction::ReturnToHand, chosen) => {
                let mut eligible = self.obs.battlefield().iter().copied().filter(|&slot| {
                    self.obs.controller(slot) == self.me
                        && (!chosen.other || slot != source)
                        && self.obs.matches(self.t, &chosen.filter, slot, words)
                });
                let first = eligible.next();
                if eligible.next().is_none() {
                    first
                } else {
                    None
                }
            }
            CostPart::This(CostAction::ReturnToHand) => Some(source),
            _ => None,
        })
    }

    /// The activation on the stack, if it untaps a target and returns a permanent as its cost.
    #[cold]
    #[inline(never)]
    fn return_untap_on_stack(&self) -> Option<(&StackEntry<L>, &'static Ability)> {
        let entry = self.obs.stack().last()?;
        let ability = entry.ability_in(self.t)?;
        return_cost_untap(ability).then_some((entry, ability))
    }

    /// Preserve the target of the untap. Prefer keeping its source in play when another
    /// permanent can pay, so the rollout does not keep casting and returning the same card.
    #[cold]
    #[inline(never)]
    /// The score of a permanent the seat may exile as craft's material, when its graveyard
    /// cards score `-in_hand`: below every graveyard card, and the lowest mana value first, so a
    /// rollout keeps its best creatures (see CR 702.167a).
    pub(super) fn material_permanent(&self, slot: L::Slot) -> i32 {
        let mana_value = self.obs.shown().mana_value(self.t, slot);
        -100_000 - i32::try_from(mana_value).unwrap_or(i32::MAX - 100_000)
    }

    pub(super) fn return_cost(&self, slot: L::Slot) -> i32 {
        let mut score = -self.value(slot);
        if self
            .t
            .can(vellum_engine::table::Capability::AbilityUsedThisTurn)
            && let Some((entry, _)) = self.return_untap_on_stack()
        {
            if entry
                .targets
                .iter()
                .filter_map(|target| target.as_object())
                .any(|target| target.slot == slot)
            {
                score -= 1000;
            }
            if entry.source().is_some_and(|source| source.slot == slot) {
                score -= 300;
            }
        }
        score
    }

    pub(super) fn untap_target_scores(&self) -> Option<impl Fn(Candidate<L>) -> Option<i32> + '_> {
        let (entry, ability) = self.return_untap_on_stack()?;
        let source = entry.source()?;
        let only_payment =
            self.only_return_payment(source.slot, ability, &self.obs.entry_words(entry));
        Some(move |candidate: Candidate<L>| {
            let worthwhile = candidate.object().is_some_and(|slot| {
                Some(slot) != only_payment
                    && self.obs.controller(slot) == self.me
                    && self.obs.object(slot).is_tapped()
            });
            Some(self.target(candidate, true) + if worthwhile { 1000 } else { 0 })
        })
    }

    /// `v`, or 0 when the ability's first target is not worth it: a harmful one needs an
    /// opponent's object worth the removal or counter threshold, unless it may target
    /// nothing and `require_target` is false. A helpful one needs one of ours.
    ///
    /// A spell that only `bounces` its target back to its owner's hand is worth nothing aimed
    /// at a spell its owner can cast again at once ([`Policy::recastable`]): it costs them
    /// only mana they have spare.
    pub(super) fn worth_targeting(
        &self,
        a: &Ability,
        friendly: bool,
        bounces: bool,
        v: i32,
        require_target: bool,
    ) -> i32 {
        let Some(spec) = a.targets().first() else {
            return v;
        };
        let friendly = friendly || matches!(whose(&spec.filter), Some(Players::You));
        let min = match spec.kind {
            _ if friendly => 0,
            TargetKind::Spell
            | TargetKind::SpellOrTriggeredAbility
            | TargetKind::SpellOrAbility => self.weights.counter_min,
            // Damage to an opponent is always worth something, as a player counts 0.
            TargetKind::Player | TargetKind::PermanentOrPlayer => 0,
            _ => self.weights.removal_min,
        };
        // The best target is worth `min` exactly when some target is.
        if self
            .target_values(spec, friendly, bounces)
            .any(|best| best >= min)
        {
            v
        } else if !require_target
            && spec.optional
            && !matches!(
                spec.kind,
                TargetKind::Spell
                    | TargetKind::SpellOrTriggeredAbility
                    | TargetKind::SpellOrAbility
            )
        {
            v / 2
        } else {
            0
        }
    }

    /// The most valuable object a spec could target on the side it should: the opponent's
    /// for a harmful effect, ours for a helpful one. Players count as 0.
    pub(crate) fn best_target(&self, spec: &TargetSpec, friendly: bool) -> Option<i32> {
        self.target_values(spec, friendly, false).max()
    }

    /// What each object a spec could target on the side it should is worth, as
    /// [`Policy::best_target`] weighs them, players as 0. A harmful effect's side is every
    /// opponent's.
    fn target_values<'s>(
        &'s self,
        spec: &'s TargetSpec,
        friendly: bool,
        bounces: bool,
    ) -> impl Iterator<Item = i32> + 's {
        let me = self.me;
        // A guess at the best target reads the spec as printed: it has no source at hand.
        let printed = &vellum_engine::card::Words::NONE;
        let ok = move |slot: L::Slot, controller: Seat| {
            (controller == me) == friendly && self.obs.matches(self.t, &spec.filter, slot, printed)
        };
        let permanents = matches!(
            spec.kind,
            TargetKind::Permanent | TargetKind::SpellOrPermanent | TargetKind::PermanentOrPlayer
        );
        let spells = matches!(
            spec.kind,
            TargetKind::Spell
                | TargetKind::SpellOrPermanent
                | TargetKind::SpellOrTriggeredAbility
                | TargetKind::SpellOrAbility
        );
        let graveyard = spec.kind == TargetKind::GraveyardCard;
        let on_battlefield = if permanents {
            self.obs.battlefield()
        } else {
            &[]
        }
        .iter()
        .filter(move |&&slot| ok(slot, self.obs.controller(slot)))
        .map(|&slot| self.value(slot));
        let on_stack = if spells { self.obs.stack() } else { &[] }
            .iter()
            .filter_map(|e| e.spell().map(|r| (r.slot, e.controller())))
            .filter(move |&(slot, controller)| {
                ok(slot, controller) && !(bounces && self.recastable(slot, controller))
            })
            .map(|(slot, _)| self.value(slot));
        let graveyard = if graveyard {
            self.obs
                .graveyard(if friendly { me } else { self.leader() })
        } else {
            &[]
        }
        .iter()
        .filter(|&&slot| self.obs.matches(self.t, &spec.filter, slot, printed))
        .map(|&slot| self.value(slot));
        let player = matches!(
            spec.kind,
            TargetKind::Player | TargetKind::PermanentOrPlayer
        )
        .then_some(0);
        on_battlefield
            .chain(on_stack)
            .chain(graveyard)
            .chain(player)
    }

    /// What hitting each permanent `spec`'s filter accepts gains a harmful effect: the value of
    /// the opponent's, less that of ours.
    pub(crate) fn sweep(&self, spec: &TargetSpec) -> i32 {
        // As in `target_values`, the spec is read as printed.
        let printed = &vellum_engine::card::Words::NONE;
        let total: i64 = self
            .obs
            .battlefield()
            .iter()
            .filter(|&&slot| self.obs.matches(self.t, &spec.filter, slot, printed))
            .map(|&slot| {
                let v = i64::from(self.value(slot));
                let mult = i64::try_from(self.obs.shown().multiplicity(slot)).unwrap_or(i64::MAX);
                let weighted = v.saturating_mul(mult);
                if self.obs.controller(slot) == self.me {
                    -weighted
                } else {
                    weighted
                }
            })
            .fold(0i64, i64::saturating_add);
        total.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// Whether the open target choice `d` should help its decider. A forced change of the
    /// target of a spell or ability on the stack ("change the target of", where keeping it is
    /// not offered) aims it at an opponent's object, as removal would: such an effect usually
    /// turns a spell against its caster. Any other choice reads the ability on top of the
    /// stack ([`Policy::targeting`]).
    pub(crate) fn targeting_friendly(&self, d: &vellum_engine::Decision<L>) -> bool {
        if d.prompt.purpose == vellum_engine::card::Purpose::ChangeTarget {
            return false;
        }
        self.targeting().is_some_and(|(_, friendly)| friendly)
    }

    /// The spec being targeted for and whether its effect helps its controller: the first
    /// spec of the spell or ability on top of the stack, which a casting or a triggered
    /// ability being put on the stack puts there first (CR 601.2a).
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face of the top stack entry"
    )]
    pub(crate) fn targeting(&self) -> Option<(&'static TargetSpec, bool)> {
        let e: &StackEntry<L> = self.obs.stack().last()?;
        let def: &'static CardDef = self.t.def(e.card());
        let face: &'static Face = def.face(e.face());
        let a = e.ability_in(self.t)?;
        let spec = a.targets().first()?;
        let index = match e.ability() {
            Some(FaceAbility::Own(i)) => i.get(),
            None if e.spell().is_some() => index_of(face, a),
            Some(FaceAbility::Grant(_)) | None => u8::MAX,
        };
        let friendly = self.values.get(e.card()).friendly(index)
            || matches!(whose(&spec.filter), Some(Players::You));
        Some((spec, friendly))
    }

    /// A target's score: a candidate on the right side by its value, far above the wrong
    /// side; choosing none in between. A harmful effect's right side is the opponent who
    /// threatens most ([`Policy::leader`]); another opponent's candidate scores between none
    /// and the leader's.
    pub(crate) fn target(&self, c: Candidate<L>, friendly: bool) -> i32 {
        let side = if friendly { self.me } else { self.leader() };
        let (controller, v) = match c {
            Candidate::Option(Opt::Player(p)) => (p, 0),
            Candidate::Option(Opt::Done) => return 500,
            _ => match c.object() {
                // A card in a shared library or graveyard belongs to neither player.
                // The policy counts it on the wanted side for either player.
                Some(slot) => (
                    self.obs.controller_or_owner(slot).unwrap_or(side),
                    self.value(slot),
                ),
                None => return 0,
            },
        };
        let mut base = 1000;
        if controller != side {
            if friendly || controller == self.me {
                return -v;
            }
            base = OTHER_OPPONENT;
        }
        // Removal aimed at a permanent whose ward cost we can't pay is countered, so it scores
        // as the wrong side. No existing deck has a card that hears a targeting event.
        if !friendly
            && self
                .t
                .listens_any()
                .hears(vellum_engine::event::EventKind::Targeted)
            && c.object().is_some_and(|slot| self.ward_unpayable(slot))
        {
            return -v;
        }
        base + v
    }

    /// Whether the permanent in `slot` has ward (see CR 702.21a) whose cost we can't pay now:
    /// fewer untapped mana sources than its mana, no more than five life above its life, or
    /// no card or permanent to discard or sacrifice.
    #[cold]
    #[inline(never)]
    fn ward_unpayable(&self, slot: L::Slot) -> bool {
        use vellum_engine::Number as _;
        use vellum_engine::card::{Chosen, Measure};
        let s = self.obs.shown();
        let life = self.obs.player(self.me).life().to_i64();
        let sources = self.untapped_mana_sources(self.me);
        let hand = self.obs.zone(ZoneKey::Of(self.me, Zone::Hand)).count();
        let mine = (self.obs.battlefield().iter())
            .filter(|&&p| self.obs.controller(p) == self.me)
            .count();
        let payable = |cost: vellum_engine::card::Cost| {
            usize::from(cost.mana.mana_value()) <= sources
                && match cost.parts() {
                    [] => true,
                    [CostPart::Life(n)] => life - i64::from(*n) > 5,
                    [CostPart::Chosen(CostAction::Discard, _)] => hand > 0,
                    [
                        CostPart::Chosen(
                            CostAction::Sacrifice,
                            Chosen {
                                measure: Measure::Count(n),
                                ..
                            },
                        ),
                    ] => mine >= usize::from(*n),
                    _ => false,
                }
        };
        s.abilities(self.t, slot)
            .filter_map(|(_, ability)| ability.ward_cost())
            .any(|cost| !payable(cost))
    }

    /// Whether `controller` could cast the spell `slot` again this turn if it were returned
    /// to their hand: it is an instant or has flash, or it is their own main phase, and they
    /// have an untapped mana source for each point of its mana value. Returning a spell to
    /// its owner's hand does not counter it, so they lose only the mana they paid.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face the spell was cast as"
    )]
    pub(super) fn recastable(&self, slot: L::Slot, controller: Seat) -> bool {
        let Some(card) = self.obs.card(slot) else {
            return false;
        };
        let f = self.t.def(card).face(self.obs.object(slot).face());
        let turn = self.obs.turn();
        let timing = f.types.intersects(Types::INSTANT)
            || f.keywords.intersects(Keywords::FLASH)
            || (turn.active() == controller
                && matches!(
                    turn.step(),
                    TurnStep::PrecombatMain | TurnStep::PostcombatMain
                ));
        timing && self.untapped_mana_sources(controller) >= usize::from(f.cost.mana_value())
    }

    /// Life pays for a Phyrexian symbol only where mana cannot and life stays above five;
    /// fall back to the first option when none does because the cast has begun.
    #[cold]
    #[inline(never)]
    pub(super) fn phyrexian_mode(
        &self,
        d: &vellum_engine::Decision<L>,
        pick: &mut super::Pick<'_, '_>,
    ) -> vellum_engine::Choice {
        use vellum_engine::{Number as _, UnsignedNumber as _};
        let life = self.obs.player(self.me).life().to_i64();
        let ok = |n: L::Count| n.is_zero() || life - 2 * n.to_i64() > 5;
        pick.choose_fixed(d, |c| match c.option() {
            Some(Opt::Number(n)) if ok(n) => Some(-n.to_i32_saturating()),
            _ => None,
        })
    }

    /// Chooses `min(max_replicates, legal_targets.saturating_sub(1))` so rollouts do not waste
    /// mana replicating uselessly when only one legal target exists.
    #[cold]
    #[inline(never)]
    pub(super) fn replicate_mode(
        &self,
        d: &vellum_engine::Decision<L>,
        pick: &mut super::Pick<'_, '_>,
    ) -> vellum_engine::Choice {
        use vellum_engine::UnsignedNumber as _;
        let want = self.replicate_want();
        pick.choose_fixed(d, |c| match c.option() {
            Some(Opt::Number(n)) => Some(-(n.to_i32_saturating() - want).abs()),
            _ => None,
        })
    }

    fn replicate_want(&self) -> i32 {
        let Some(entry) = self.obs.stack().last() else {
            return 0;
        };
        let Some(ability) = entry.ability_in(self.t) else {
            return 0;
        };
        let Some(spec) = ability.targets().first() else {
            return i32::from(u8::MAX);
        };
        let printed = &vellum_engine::card::Words::NONE;
        let below = self.obs.stack().len().saturating_sub(1);
        let mut legal = 0usize;
        if let Some(kinds) = spec.kind.abilities() {
            for e in self.obs.stack().iter().take(below) {
                let triggered = match e.item {
                    vellum_engine::state::StackItem::Spell { .. } => continue,
                    vellum_engine::state::StackItem::Activated { .. } => false,
                    vellum_engine::state::StackItem::Triggered { .. } => true,
                };
                if kinds.include(triggered) {
                    legal += 1;
                }
            }
        }
        if matches!(
            spec.kind,
            TargetKind::Spell
                | TargetKind::SpellOrPermanent
                | TargetKind::SpellOrTriggeredAbility
                | TargetKind::SpellOrAbility
        ) {
            for e in self.obs.stack().iter().take(below) {
                if let Some(r) = e.spell()
                    && self.obs.matches(self.t, &spec.filter, r.slot, printed)
                {
                    legal += 1;
                }
            }
        }
        if matches!(
            spec.kind,
            TargetKind::Permanent | TargetKind::SpellOrPermanent | TargetKind::PermanentOrPlayer
        ) {
            legal += self
                .obs
                .battlefield()
                .iter()
                .filter(|&&slot| self.obs.matches(self.t, &spec.filter, slot, printed))
                .count();
        }
        if matches!(
            spec.kind,
            TargetKind::Player | TargetKind::PermanentOrPlayer
        ) {
            legal += 2;
        }
        i32::try_from(legal.saturating_sub(1)).unwrap_or(i32::from(u8::MAX))
    }
}
