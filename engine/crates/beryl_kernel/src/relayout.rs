//! A game's values in another [`Layout`] (architecture §4.1): the same objects at the same
//! places ([`SlotId::to`]), the same queues in the same order. Widening a [`State<Small>`]
//! into [`crate::Large`] is lossless; values a `Small` game produced fit back into `Small`.
//! Whether a whole game fits another layout is [`State::try_relayout`]'s to say.
//!
//! Implements: none. Converts game data between storage layouts.

use crate::bitboard::Bitboard;
use crate::decision::{Candidates, Decision, Opt, Refusal, Step};
use crate::ids::{CardId, SlotId};
use crate::layout::{Item, Layout, Number, Piles, Queue, Table, index};
use crate::mana_memory::RememberedMana;
use crate::object::{AbilityMask as _, Grants};
use crate::pending::{LethalAssignment, hidden_pick_answer, hidden_pick_of};
use crate::state::{
    AbilityRef, CastStep, Casting, DepartedSpell, Derived, GrantRow, GrantSource, LastKnown,
    Object, ObjectRef, PayingObjects, Pending, PendingTrigger, Player, Resolving, SLOTS, SpentMana,
    StackEntry, StackItem, State, Target, Zones,
};
use crate::subgame::{CompletedTurns, OuterGame};

mod events;

/// A value of one layout's types, as another layout's.
pub trait Relayout {
    /// The value's type in layout `M`.
    type In<M: Layout>;

    /// This value in layout `M`: every slot by its place, every queue in its order.
    ///
    /// # Panics
    ///
    /// If `M` cannot hold it: a slot, game index or index past `M`'s, or a queue past a
    /// capacity of `M`.
    /// A value that came from an `M` game always fits, and so does a game
    /// [`State::fits`] accepts.
    fn relayout<M: Layout>(&self) -> Self::In<M>;
}

/// `s` as the slot at the same place.
pub(crate) fn slot<S: SlotId, T: SlotId>(s: S) -> T {
    s.to().expect("a slot past the layout's")
}

/// `c` as the same game index.
pub(crate) fn card<C: CardId, D: CardId>(c: C) -> D {
    c.to().expect("a game index past the layout's")
}

/// `n` as the target layout's numeric type.
pub(crate) fn number<From: Number, To: Number>(n: From) -> To {
    n.to_layout()
        .expect("a numeric value past the layout's width")
}

/// `b` over the slots at the same places.
pub(crate) fn bits<S: SlotId, T: SlotId>(b: Bitboard<S>) -> Bitboard<T> {
    if !S::deals_as::<T>() {
        return b.iter().map(slot).collect();
    }
    // The same numbers, word for word.
    let mut out = Bitboard::<T>::EMPTY;
    let (from, to) = (b.0.as_ref(), out.0.as_mut());
    let n = from.len().min(to.len());
    to[..n].copy_from_slice(&from[..n]);
    assert!(
        from[n..].iter().all(|&w| w == 0),
        "a slot past the layout's"
    );
    out
}

/// The items of `from`, each converted by `f`, in order.
pub(crate) fn queue<T, U: Item + Default, Q: Queue<U>>(from: &[T], f: impl Fn(&T) -> U) -> Q {
    let mut q = Q::default();
    for x in from {
        q.push(f(x)).expect("a queue past the layout's capacity");
    }
    q
}

/// `from`'s entries, each converted by `f`, in a table of `M` otherwise `fill`. Entries past
/// its size must be `fill` unless `live` is the number of entries that matter.
fn table<T, U: Item, Q: Table<U>>(
    from: &[T],
    fill: &U,
    live: Option<usize>,
    f: impl Fn(&T) -> U,
) -> Q {
    let mut q = Q::filled(fill.clone());
    let n = q.as_slice().len();
    for (i, x) in from.iter().enumerate() {
        if i < n {
            q[i] = f(x);
        } else if live.is_none_or(|live| i < live) {
            assert!(f(x) == *fill, "past the layout's slots");
        }
    }
    q
}

/// The objects of `from` in the slots of `M`, each at the place it had. A slot of `M` whose
/// place `L` lacks is empty; an object at a place `M` lacks does not fit.
fn objects<L: Layout, M: Layout>(from: &L::Table<Object<L>, SLOTS>) -> M::Table<Object<M>, SLOTS> {
    assert!(
        L::Slot::all().all(|s| s.to::<M::Slot>().is_some() || from[s.index()] == Object::EMPTY),
        "an object past the layout's slots"
    );
    Table::from_fn(|i| {
        let from_slot = M::Slot::try_from_index(i).and_then(SlotId::to::<L::Slot>);
        from_slot.map_or(Object::EMPTY, |s| from[s.index()].relayout())
    })
}

/// Each player's value of `from`, converted by `f`.
fn per_player<T: Item, U: Item, P: Table<T>, Q: Table<U>>(from: &P, f: impl Fn(&T) -> U) -> Q {
    Q::from_fn(|player| f(&from[player]))
}

impl<L: Layout> Relayout for ObjectRef<L> {
    type In<M: Layout> = ObjectRef<M>;

    fn relayout<M: Layout>(&self) -> ObjectRef<M> {
        ObjectRef {
            slot: slot(self.slot),
            incarnation: self.incarnation,
        }
    }
}

impl<L: Layout> Relayout for Target<L> {
    type In<M: Layout> = Target<M>;

    fn relayout<M: Layout>(&self) -> Target<M> {
        self.with_slot(self.as_object().map(|r| r.relayout::<M>().slot))
    }
}

impl<L: Layout> Relayout for DepartedSpell<L> {
    type In<M: Layout> = DepartedSpell<M>;

    fn relayout<M: Layout>(&self) -> DepartedSpell<M> {
        DepartedSpell {
            entry: self.entry.relayout(),
            copiable: self.copiable.relayout(),
            types: self.types,
            modes: self.modes,
            damage_shares: self.damage_shares,
        }
    }
}

impl<L: Layout> Relayout for LastKnown<L> {
    type In<M: Layout> = LastKnown<M>;

    fn relayout<M: Layout>(&self) -> LastKnown<M> {
        LastKnown {
            object: self.object.relayout(),
            derived: self.derived.relayout(),
            counters: self.counters.relayout(),
            token: self.token,
            copiable: self.copiable.relayout(),
            attached_to: self.attached_to.map(|r| r.relayout()),
        }
    }
}

/// A mask of lost abilities in layout `M`: "all of them" stays all of them, whatever the
/// width, and any other mask keeps its bits.
fn widen_mask<L: Layout, M: Layout>(lost: L::AbilityMask) -> M::AbilityMask {
    use crate::object::AbilityMask;
    if lost == L::AbilityMask::ALL {
        M::AbilityMask::ALL
    } else {
        M::AbilityMask::from_bits(lost.bits())
    }
}

impl<L: Layout> Relayout for Derived<L> {
    type In<M: Layout> = Derived<M>;

    fn relayout<M: Layout>(&self) -> Derived<M> {
        Derived {
            power: number(self.power),
            toughness: number(self.toughness),
            types: self.types,
            supertypes: self.supertypes,
            colors: self.colors,
            controller: self.controller,
            protection: self.protection,
            keywords: self.keywords,
            subtypes: self.subtypes,
            granted: M::AbilityMask::from_bits(self.granted.bits()),
            lost: widen_mask::<L, M>(self.lost),
        }
    }
}

impl<L: Layout> Relayout for Grants<L> {
    type In<M: Layout> = Grants<M>;
    fn relayout<M: Layout>(&self) -> Grants<M> {
        Grants {
            rows: queue(self.rows.as_slice(), GrantRow::relayout),
            mana: M::AbilityMask::from_bits(self.mana.bits()),
            fixed_kinds: self.fixed_kinds,
        }
    }
}

impl<L: Layout> Relayout for GrantRow<L> {
    type In<M: Layout> = GrantRow<M>;

    fn relayout<M: Layout>(&self) -> GrantRow<M> {
        GrantRow {
            card: card(self.card),
            grant: self.grant,
            source: match self.source {
                GrantSource::Permanent(s) => GrantSource::Permanent(slot(s)),
                GrantSource::Effect(i) => GrantSource::Effect(index::<M>(i.into())),
            },
        }
    }
}

impl<L: Layout, A: Copy> Relayout for AbilityRef<L, A> {
    type In<M: Layout> = AbilityRef<M, A>;

    fn relayout<M: Layout>(&self) -> AbilityRef<M, A> {
        AbilityRef {
            source: self.source.map(|r| r.relayout()),
            card: card(self.card),
            face: self.face,
            ability: self.ability,
            controller: self.controller,
        }
    }
}

impl<L: Layout> Relayout for StackItem<L> {
    type In<M: Layout> = StackItem<M>;

    fn relayout<M: Layout>(&self) -> StackItem<M> {
        match *self {
            StackItem::Spell {
                object,
                controller,
                card: c,
                face,
                costs,
            } => StackItem::Spell {
                object: object.relayout(),
                controller,
                card: card(c),
                face,
                costs,
            },
            StackItem::Activated { of } => StackItem::Activated { of: of.relayout() },
            StackItem::Triggered { of, info } => StackItem::Triggered {
                of: of.relayout(),
                info: info.relayout(),
            },
        }
    }
}

impl<L: Layout> Relayout for StackEntry<L> {
    type In<M: Layout> = StackEntry<M>;

    fn relayout<M: Layout>(&self) -> StackEntry<M> {
        StackEntry {
            item: self.item.relayout(),
            targets: queue(self.targets.as_slice(), Target::relayout),
            x: self.x,
            words: self.words,
            spent: M::Spent::of(self.spent.amounts())
                .expect("mana spent on X, which only a layout that holds it holds"),
        }
    }
}

impl<L: Layout> Relayout for PendingTrigger<L> {
    type In<M: Layout> = PendingTrigger<M>;

    fn relayout<M: Layout>(&self) -> PendingTrigger<M> {
        PendingTrigger {
            of: self.of.relayout(),
            info: self.info.relayout(),
            words: self.words,
        }
    }
}

impl<L: Layout> Relayout for Object<L> {
    type In<M: Layout> = Object<M>;

    fn relayout<M: Layout>(&self) -> Object<M> {
        Object {
            card: card(self.card),
            incarnation: self.incarnation,
            zone: self.zone,
            owner: self.owner,
            base_controller: self.base_controller,
            flags: self.flags,
            damage: crate::object::MarkedDamage {
                amount: number(self.damage()),
                deathtouch: self.took_deathtouch_damage(),
            },
            counters: self.counters.relayout(),
            attached_to: self.attached_to.map(slot),
            timestamp: self.timestamp,
            face: self.face,
            combat: self.combat.map::<M>(slot),
            battlefield_index: if self.battlefield_index == L::OFF_BATTLEFIELD {
                M::OFF_BATTLEFIELD
            } else {
                index::<M>(self.battlefield_index.into())
            },
        }
    }
}

impl<L: Layout> Relayout for Player<L> {
    type In<M: Layout> = Player<M>;

    fn relayout<M: Layout>(&self) -> Player<M> {
        Player {
            life: number(self.life),
            mana: self.mana.relayout(),
            remembered: queue(self.remembered.as_slice(), |m| RememberedMana {
                color: m.color,
                restriction: m.restriction,
                chosen_type: m.chosen_type,
                source: card(m.source),
            }),
            lands_played: self.lands_played,
            drew_from_empty: self.drew_from_empty,
            mulligans: self.mulligans,
            mulligan: self.mulligan,
            to_bottom: self.to_bottom,
            emblems: queue(self.emblems.as_slice(), |&c| card(c)),
        }
    }
}

impl<L: Layout> Relayout for Resolving<L> {
    type In<M: Layout> = Resolving<M>;

    fn relayout<M: Layout>(&self) -> Resolving<M> {
        // Ordinary answers are candidate indices. Hidden picks record a slot, whose index
        // changes when a layout reserves a different number of slots per deck.
        let mut record = M::Queue::default();
        for (answer, hidden) in self.recorded_answers() {
            let converted = if hidden {
                hidden_pick_answer::<M>(hidden_pick_of::<L>(answer).map(slot))
            } else {
                index::<M>(answer.into())
            };
            record.push(converted).expect("the record fits the layout");
        }
        Resolving {
            record,
            question: self.question.relayout(),
            knowledge: per_player(&self.knowledge, |&k| bits(k)),
            hidden: self.hidden,
            asks_hidden: self.asks_hidden,
        }
    }
}

impl<L: Layout> Relayout for crate::pending::DamageDivision<L> {
    type In<M: Layout> = crate::pending::DamageDivision<M>;

    fn relayout<M: Layout>(&self) -> Self::In<M> {
        crate::pending::DamageDivision {
            source: slot(self.source),
            done: bits(self.done),
            recipients: bits(self.recipients),
            remaining: number(self.remaining),
            shares: queue(self.shares.as_slice(), |share| {
                crate::pending::DamageShare {
                    source: slot(share.source),
                    target: share.target.map(slot),
                    amount: number(share.amount),
                }
            }),
        }
    }
}

impl<L: Layout> Relayout for Pending<L> {
    type In<M: Layout> = Pending<M>;

    #[allow(clippy::too_many_lines)]
    fn relayout<M: Layout>(&self) -> Pending<M> {
        match self {
            Pending::None => Pending::None,
            &Pending::PlayOrDraw { chooser } => Pending::PlayOrDraw { chooser },
            Pending::Mulligans => Pending::Mulligans,
            Pending::Discard => Pending::Discard,
            &Pending::LegendRule { kept } => Pending::LegendRule { kept: bits(kept) },
            &Pending::OrderEntered { group } => Pending::OrderEntered { group: bits(group) },
            &Pending::EnterPayingLife { slot: s, life } => Pending::EnterPayingLife {
                slot: slot(s),
                life,
            },
            &Pending::EnterChoosing {
                slot: s,
                kind,
                pay_life,
            } => Pending::EnterChoosing {
                slot: slot(s),
                kind,
                pay_life,
            },
            &Pending::ManaColor { slot: s, ability } => Pending::ManaColor {
                slot: slot(s),
                ability,
            },
            &Pending::Outlet {
                slot: s,
                ability,
                paid,
            } => Pending::Outlet {
                slot: slot(s),
                ability,
                paid: paid.map(slot),
            },
            Pending::ManaType(choice) => Pending::ManaType(crate::state::ManaType {
                source: choice.source.relayout(),
                player: choice.player,
                kinds: choice.kinds,
                remaining: choice.remaining,
                per_choice: choice.per_choice,
                production: choice.production,
            }),
            &Pending::ManaPrice {
                slot: s,
                ability,
                remaining,
            } => Pending::ManaPrice {
                slot: slot(s),
                ability,
                remaining,
            },
            &Pending::Companion { chooser } => Pending::Companion { chooser },
            &Pending::CompanionPayment { player, remaining } => {
                Pending::CompanionPayment { player, remaining }
            }
            &Pending::ArrangePiles { group } => Pending::ArrangePiles { group: bits(group) },
            &Pending::DeclareAttackers { attacker } => Pending::DeclareAttackers {
                attacker: attacker.map(slot),
            },
            &Pending::PayingToAttack { remaining } => Pending::PayingToAttack { remaining },
            &Pending::DeclareBlockers { blocker } => Pending::DeclareBlockers {
                blocker: blocker.map(slot),
            },
            Pending::CombatDamage {
                source,
                done,
                lethal,
            } => Pending::CombatDamage {
                source: slot(*source),
                done: bits(*done),
                lethal: queue(lethal.as_slice(), |choice| LethalAssignment {
                    source: slot(choice.source),
                    target: slot(choice.target),
                }),
            },
            Pending::ExactCombatDamage(dividing) => Pending::ExactCombatDamage(dividing.relayout()),
            &Pending::Casting(c) => Pending::Casting(Casting {
                player: c.player,
                kind: c.kind,
                step: match c.step {
                    CastStep::X => CastStep::X,
                    CastStep::Modes(picks) => CastStep::Modes(picks),
                    CastStep::TargetCount => CastStep::TargetCount,
                    CastStep::DivideDamage {
                        place,
                        remaining,
                        most,
                    } => CastStep::DivideDamage {
                        place,
                        remaining,
                        most,
                    },
                    CastStep::Target { left } => CastStep::Target { left },
                    CastStep::Plan => CastStep::Plan,
                    CastStep::Manual { remaining } => CastStep::Manual {
                        remaining: remaining.map_generic(number),
                    },
                    CastStep::Outlet {
                        slot: outlet,
                        ability,
                        paid,
                        remaining,
                    } => CastStep::Outlet {
                        slot: slot(outlet),
                        ability,
                        paid: paid.map(slot),
                        remaining: remaining.map(|cost| cost.map_generic(number)),
                    },
                    CastStep::Objects(p) => CastStep::Objects(PayingObjects {
                        part: p.part,
                        graveyard_from: p.graveyard_from,
                        chosen: bits(p.chosen),
                        left: p.left,
                    }),
                },
                spec: c.spec,
                substituted: c.substituted,
                paid_colors: c.paid_colors,
                from: c.from,
                from_graveyard_permission: c.from_graveyard_permission,
            }),
            Pending::Resolving(r) => Pending::Resolving(r.relayout()),
            Pending::StepActions(r) => Pending::StepActions(r.relayout()),
            Pending::TurnStart(r) => Pending::TurnStart(r.relayout()),
            &Pending::TurningFaceUp {
                slot: s,
                cost,
                payment,
            } => {
                use crate::pending::FaceUpPayment;
                let payment = match payment {
                    FaceUpPayment::ChooseCost { morph } => FaceUpPayment::ChooseCost { morph },
                    FaceUpPayment::Mana(remaining) => FaceUpPayment::Mana(remaining),
                    FaceUpPayment::Objects(p) => FaceUpPayment::Objects(PayingObjects {
                        part: p.part,
                        graveyard_from: p.graveyard_from,
                        chosen: bits(p.chosen),
                        left: p.left,
                    }),
                };
                Pending::TurningFaceUp {
                    slot: slot(s),
                    cost,
                    payment,
                }
            }
        }
    }
}

impl<L: Layout> Relayout for Opt<L> {
    type In<M: Layout> = Opt<M>;

    fn relayout<M: Layout>(&self) -> Opt<M> {
        match *self {
            Opt::Pass => Opt::Pass,
            Opt::PlayLand(s) => Opt::PlayLand(slot(s)),
            Opt::Play => Opt::Play,
            Opt::Draw => Opt::Draw,
            Opt::Keep => Opt::Keep,
            Opt::Mulligan => Opt::Mulligan,
            Opt::FreeMulligan => Opt::FreeMulligan,
            Opt::Trigger(i) => Opt::Trigger(index::<M>(i.into())),
            Opt::Yes => Opt::Yes,
            Opt::No => Opt::No,
            Opt::Done => Opt::Done,
            Opt::Attack {
                slot: attacker,
                band,
            } => Opt::Attack {
                slot: slot(attacker),
                band: band.map(slot),
            },
            Opt::AttackAll(s) => Opt::AttackAll(slot(s)),
            Opt::Defender(s) => Opt::Defender(s.map(slot)),
            Opt::Block(s) => Opt::Block(slot(s)),
            Opt::Lethal(s) => Opt::Lethal(slot(s)),
            Opt::Cast {
                slot: s,
                face,
                costs,
            } => Opt::Cast {
                slot: slot(s),
                face,
                costs,
            },
            Opt::Activate { slot: s, ability } => Opt::Activate {
                slot: slot(s),
                ability,
            },
            Opt::Mana { slot: s, color } => Opt::Mana {
                slot: slot(s),
                color,
            },
            Opt::Pool(c) => Opt::Pool(c),
            Opt::Number(n) => Opt::Number(n),
            Opt::Plan(i) => Opt::Plan(index::<M>(i.into())),
            Opt::Player(p) => Opt::Player(p),
            Opt::Ability(i) => Opt::Ability(index::<M>(i.into())),
            Opt::Object(s) => Opt::Object(slot(s)),
            Opt::TurnFaceUp(s) => Opt::TurnFaceUp(slot(s)),
            Opt::Companion => Opt::Companion,
        }
    }
}

impl<L: Layout> Relayout for Candidates<L> {
    type In<M: Layout> = Candidates<M>;

    fn relayout<M: Layout>(&self) -> Candidates<M> {
        match self {
            &Candidates::Objects(b) => Candidates::Objects(bits(b)),
            Candidates::Options(o) => Candidates::Options(queue(o.as_slice(), Opt::relayout)),
        }
    }
}

impl<L: Layout> Relayout for Decision<L> {
    type In<M: Layout> = Decision<M>;

    fn relayout<M: Layout>(&self) -> Decision<M> {
        Decision {
            player: self.player,
            decider: self.decider,
            kind: self.kind,
            candidates: self.candidates.relayout(),
            // The prompt has no slot in it: it is the same in every layout.
            prompt: self.prompt,
            about: bits(self.about),
            filter: self.filter,
        }
    }
}

impl<L: Layout> Relayout for Step<L> {
    type In<M: Layout> = Step<M>;

    fn relayout<M: Layout>(&self) -> Step<M> {
        match self {
            Step::Decide(d) => Step::Decide(d.relayout()),
            &Step::Over(o) => Step::Over(o),
        }
    }
}

impl<L: Layout> Relayout for Refusal<L> {
    type In<M: Layout> = Refusal<M>;

    fn relayout<M: Layout>(&self) -> Refusal<M> {
        match *self {
            Refusal::Timing { by } => Refusal::Timing {
                by: by.as_ref().map(Relayout::relayout),
            },
            Refusal::LandPlayed => Refusal::LandPlayed,
            Refusal::Mana => Refusal::Mana,
            Refusal::Cost => Refusal::Cost,
            Refusal::Target => Refusal::Target,
            Refusal::Tapped => Refusal::Tapped,
            Refusal::SummoningSickness => Refusal::SummoningSickness,
            Refusal::CantAttack => Refusal::CantAttack,
            Refusal::DefenderNeeds(subtype) => Refusal::DefenderNeeds(subtype),
        }
    }
}

impl<L: Layout> Relayout for Zones<L> {
    type In<M: Layout> = Zones<M>;

    fn relayout<M: Layout>(&self) -> Zones<M> {
        Zones {
            members: per_player(&self.members, |owned| owned.map(bits)),
            stack: bits(self.stack),
            library: piles::<L, M>(&self.library, self.mask),
            graveyard: piles::<L, M>(&self.graveyard, self.mask),
            next_timestamp: self.next_timestamp,
            // A game of the shared-deck format stays one in every layout.
            mask: self.mask,
        }
    }
}

/// The libraries or graveyards `from` over the slots at the same places, kept as `mask` says:
/// one list for each player, or the shared one.
fn piles<L: Layout, M: Layout>(from: &L::Piles, mask: u8) -> M::Piles {
    let mut to = M::Piles::default();
    for list in 0..2 {
        for &s in from.list(list) {
            let pushed = if mask == 0 {
                to.push_shared(slot(s))
            } else {
                to.push(list, slot(s))
            };
            pushed.expect("a list past the layout's capacity");
        }
    }
    to
}

impl<L: Layout> Relayout for State<L> {
    type In<M: Layout> = State<M>;

    /// The game in layout `M`, losslessly: every slot keeps its place and object, every
    /// queue its order, every player their knowledge, and the random streams their place, so
    /// the game goes on exactly as it would have, past where `L` runs out.
    fn relayout<M: Layout>(&self) -> State<M> {
        let State {
            objects,
            battlefield,
            derived,
            listening,
            replacing,
            layer_inputs,
            static_rules,
            zones,
            players,
            turn,
            stack,
            stack_damage,
            captured_words,
            triggers,
            delayed,
            carried_objects,
            last_known,
            departed_spells,
            effects,
            keyed,
            phased_out,
            memos,
            counters,
            player_counters,
            trackers,
            pending,
            knowledge,
            rng,
            repeats,
            states_due,
            profile,
            budgets,
            flags,
            outcome,
            elsewhere,
            grants,
            sideboard_taken,
            turn_plan,
            outer,
            subgame_turns,
            restarted_turns,
        } = self;
        let mut new_outer = M::Outer::default();
        if let Some(outer) = outer.get() {
            new_outer.put(outer.relayout());
        }
        State {
            objects: self::objects::<L, M>(objects),
            battlefield: queue(battlefield.as_slice(), |&s| slot(s)),
            // Entries past the battlefield's are stale; copied too, so a widened game equals one
            // that was wide all along.
            derived: table(
                derived.as_slice(),
                &Derived::default(),
                Some(battlefield.len()),
                Derived::relayout,
            ),
            listening: *listening,
            replacing: *replacing,
            layer_inputs: *layer_inputs,
            static_rules: per_player(static_rules, |&rules| rules),
            zones: zones.relayout(),
            players: per_player(players, Player::relayout),
            turn: *turn,
            stack: queue(stack.as_slice(), StackEntry::relayout),
            stack_damage: queue(stack_damage.as_slice(), |&row| row),
            captured_words: queue(captured_words.as_slice(), |&w| w),
            triggers: queue(triggers.as_slice(), PendingTrigger::relayout),
            delayed: queue(delayed.as_slice(), PendingTrigger::relayout),
            carried_objects: queue(carried_objects.as_slice(), Relayout::relayout),
            last_known: queue(last_known.as_slice(), LastKnown::relayout),
            departed_spells: queue(departed_spells.as_slice(), DepartedSpell::relayout),
            effects: effects.relayout(),
            keyed: bits(*keyed),
            phased_out: bits(*phased_out),
            memos: memos.relayout(),
            counters: counters.relayout(),
            player_counters: player_counters.relayout(),
            trackers: trackers.relayout(),
            pending: pending.relayout(),
            knowledge: per_player(knowledge, |&k| bits(k)),
            rng: *rng,
            repeats: *repeats,
            states_due: *states_due,
            profile: *profile,
            budgets: *budgets,
            flags: *flags,
            outcome: *outcome,
            sideboard_taken: *sideboard_taken,
            turn_plan: turn_plan.relayout(),
            outer: new_outer,
            subgame_turns: M::SubgameTurns::from_turns(subgame_turns.get()),
            restarted_turns: *restarted_turns,
            grants: grants.relayout(),
            elsewhere: queue(
                elsewhere.as_slice(),
                crate::query::zone_characteristics::Reach::relayout,
            ),
        }
    }
}
