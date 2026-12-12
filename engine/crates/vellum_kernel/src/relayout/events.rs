//! Events, their causes and their tags in another layout: a part of [`super::Relayout`].
//!
//! Implements: none. Converts events and their causes between storage layouts.

use crate::cause::{Cause, Tag};
use crate::event::{Event, LookedAt, LossCause, Recipient, Tagged};
use crate::layout::{Layout, Queue, index};
use crate::stacks::TokenMultiplicity;
use crate::state::Target;

use super::{Relayout, bits, card, number, queue, slot};

impl<L: Layout> Relayout for Recipient<L> {
    type In<M: Layout> = Recipient<M>;

    fn relayout<M: Layout>(&self) -> Recipient<M> {
        match self {
            &Recipient::Player(p) => Recipient::Player(p),
            Recipient::Permanent(r) => Recipient::Permanent(r.relayout()),
        }
    }
}

impl<L: Layout> Relayout for LossCause<L> {
    type In<M: Layout> = LossCause<M>;

    fn relayout<M: Layout>(&self) -> LossCause<M> {
        match *self {
            LossCause::Life => LossCause::Life,
            LossCause::Library => LossCause::Library,
            LossCause::Effect {
                source,
                card,
                face,
                ability,
            } => LossCause::Effect {
                source: source.map(|r| r.relayout()),
                card: self::card(card),
                face,
                ability,
            },
            LossCause::Concede => LossCause::Concede,
            LossCause::Poison => LossCause::Poison,
            LossCause::CommanderDamage => LossCause::CommanderDamage,
        }
    }
}

impl<L: Layout> Relayout for Tag<L> {
    type In<M: Layout> = Tag<M>;

    fn relayout<M: Layout>(&self) -> Tag<M> {
        Tag {
            cause: match self.cause {
                Cause::Rules => Cause::Rules,
                Cause::Player { player, entry } => Cause::Player { player, entry },
                Cause::Effect { entry } => Cause::Effect { entry },
                Cause::Object { source, entry } => Cause::Object {
                    source: source.relayout(),
                    entry,
                },
            },
            together: self.together,
        }
    }
}

impl<L: Layout> Relayout for Tagged<L> {
    type In<M: Layout> = Tagged<M>;

    fn relayout<M: Layout>(&self) -> Tagged<M> {
        Tagged {
            event: self.event.relayout(),
            tag: self.tag.relayout(),
        }
    }
}

impl<L: Layout> Relayout for Event<L> {
    type In<M: Layout> = Event<M>;

    #[allow(clippy::too_many_lines)] // A line or five per event, in one exhaustive match.
    fn relayout<M: Layout>(&self) -> Event<M> {
        match self {
            &Event::ZoneChange {
                object,
                from,
                to,
                reason,
                library_top,
                multiplicity,
            } => Event::ZoneChange {
                object: object.relayout(),
                from,
                to,
                reason,
                library_top,
                multiplicity: M::Multiplicity::of(multiplicity.get())
                    .expect("token stack multiplicity, which only a layout that holds it holds"),
            },
            Event::Damage {
                source,
                to,
                amount,
                combat,
            } => Event::Damage {
                source: source.relayout(),
                to: to.relayout(),
                amount: number(*amount),
                combat: *combat,
            },
            &Event::Draw { player, cards } => Event::Draw {
                player,
                cards: number(cards),
            },
            &Event::Scry {
                player,
                top,
                bottom,
            } => Event::Scry {
                player,
                top: number(top),
                bottom: number(bottom),
            },
            &Event::Surveil {
                player,
                top,
                graveyard,
            } => Event::Surveil {
                player,
                top: number(top),
                graveyard: number(graveyard),
            },
            &Event::TopOrBottom { player, top } => Event::TopOrBottom { player, top },
            &Event::ValueChosen { player, value } => Event::ValueChosen {
                player,
                value: value.relayout(),
            },
            &Event::PermanentAffected {
                object,
                controller,
                source_controller,
                impact,
            } => Event::PermanentAffected {
                object: object.relayout(),
                controller,
                source_controller,
                impact,
            },
            &Event::LibraryShuffled { player } => Event::LibraryShuffled { player },
            &Event::DrawCard { slot: drawn } => Event::DrawCard { slot: slot(drawn) },
            &Event::Attached { slot: card, host } => Event::Attached {
                slot: slot(card),
                host: slot(host),
            },
            Event::LookedAt(look) => Event::LookedAt(LookedAt {
                viewer: look.viewer,
                sharer: look.sharer,
                slot: slot(look.slot),
                card: card(look.card),
                face: look.face,
                first: look.first,
                automatic: look.automatic,
            }),
            &Event::Reveal {
                player,
                slot: shown,
                card: shown_card,
                face,
            } => Event::Reveal {
                player,
                slot: slot(shown),
                card: card(shown_card),
                face,
            },
            &Event::LifeGain { player, amount } => Event::LifeGain {
                player,
                amount: number(amount),
            },
            &Event::LifeLoss { player, amount } => Event::LifeLoss {
                player,
                amount: number(amount),
            },
            &Event::CountersAdded {
                object,
                kind,
                amount,
                amass,
            } => Event::CountersAdded {
                object: object.relayout(),
                kind,
                amount: number(amount),
                amass,
            },
            &Event::PlayerCounters {
                player,
                kind,
                count,
            } => Event::PlayerCounters {
                player,
                kind,
                count: number(count),
            },
            &Event::CountersRemoved {
                object,
                kind,
                amount,
            } => Event::CountersRemoved {
                object: object.relayout(),
                kind,
                amount: number(amount),
            },
            Event::Tap { object } => Event::Tap {
                object: object.relayout(),
            },
            Event::Untap { object } => Event::Untap {
                object: object.relayout(),
            },
            &Event::Mana {
                player,
                source,
                color,
                amount,
                restricted,
            } => Event::Mana {
                player,
                source: source.map(|o| o.relayout()),
                color,
                amount: number(amount),
                restricted,
            },
            Event::ManaTapPayment { source, spent } => Event::ManaTapPayment {
                source: source.relayout(),
                spent: *spent,
            },
            Event::ResolutionPayment { player, item } => Event::ResolutionPayment {
                player: *player,
                item: item.relayout(),
            },
            Event::AbilityFinished => Event::AbilityFinished,
            Event::GameRestarted => Event::GameRestarted,
            &Event::LibraryCardPlacedOnTop {
                player,
                slot: placed,
            } => Event::LibraryCardPlacedOnTop {
                player,
                slot: slot(placed),
            },
            Event::StackArrival { entry } => Event::StackArrival {
                entry: entry.relayout(),
            },
            &Event::StackDeparture { entry } => Event::StackDeparture { entry },
            &Event::TokensCreated { controller, tokens } => Event::TokensCreated {
                controller,
                tokens: bits(tokens),
            },
            Event::Cast {
                spell,
                controller,
                targets,
                x,
                costs,
                flashback,
                from,
                replicates,
            } => Event::Cast {
                spell: spell.relayout(),
                controller: *controller,
                targets: queue(targets.as_slice(), Target::relayout),
                x: number(*x),
                costs: *costs,
                flashback: *flashback,
                from: *from,
                replicates: number(*replicates),
            },
            Event::Ability { entry } => Event::Ability {
                entry: entry.relayout(),
            },
            &Event::Attack { player, attackers } => Event::Attack {
                player,
                attackers: bits(attackers),
            },
            &Event::Block {
                player,
                blocker,
                attacker,
            } => Event::Block {
                player,
                blocker: blocker.relayout(),
                attacker: attacker.relayout(),
            },
            &Event::Blocked {
                attacker,
                blocker,
                first_for_attacker,
                first_for_blocker,
            } => Event::Blocked {
                attacker: attacker.relayout(),
                blocker: blocker.relayout(),
                first_for_attacker,
                first_for_blocker,
            },
            &Event::Cycled { player, card, x } => Event::Cycled {
                player,
                card: card.relayout(),
                x: number(x),
            },
            &Event::Crime { player } => Event::Crime { player },
            &Event::RingTempted { player } => Event::RingTempted { player },
            &Event::SpellCopied { copy, controller } => Event::SpellCopied {
                copy: copy.relayout(),
                controller,
            },
            &Event::TurnPlanChanged(change) => Event::TurnPlanChanged(change),
            &Event::StepBegins { turn, step, active } => Event::StepBegins { turn, step, active },
            &Event::GainControl { object, player } => Event::GainControl {
                object: object.relayout(),
                player,
            },
            &Event::CoinFlip {
                player,
                won,
                source,
            } => Event::CoinFlip {
                player,
                won,
                source: source.relayout(),
            },
            &Event::DieRolled {
                player,
                sides,
                result,
                source,
            } => Event::DieRolled {
                player,
                sides,
                result,
                source: source.map(|source| source.relayout()),
            },
            &Event::Lose { player, cause } => Event::Lose {
                player,
                cause: cause.relayout(),
            },
            &Event::LeftGame { player, cause } => Event::LeftGame {
                player,
                cause: cause.relayout(),
            },
            &Event::Win { player } => Event::Win { player },
            &Event::Targeted {
                object,
                controller,
                spell,
                place,
            } => Event::Targeted {
                object: object.relayout(),
                controller,
                spell: spell.map(|object| object.relayout()),
                place: index::<M>(place.into()),
            },
            &Event::ClassLevel { object, level } => Event::ClassLevel {
                object: object.relayout(),
                level,
            },
            &Event::BecomesMonstrous { object, count } => Event::BecomesMonstrous {
                object: object.relayout(),
                count: number(count),
            },
            &Event::DesignationTaken {
                player,
                designation,
            } => Event::DesignationTaken {
                player,
                designation,
            },
            &Event::CombatDamageBatch {
                controller,
                player,
                sources,
            } => Event::CombatDamageBatch {
                controller,
                player,
                sources: bits(sources),
            },
            &Event::TurnedFaceUp { object } => Event::TurnedFaceUp {
                object: object.relayout(),
            },
            &Event::Transformed { object } => Event::Transformed {
                object: object.relayout(),
            },
            &Event::Mutated { object, controller } => Event::Mutated {
                object: object.relayout(),
                controller,
            },
        }
    }
}
