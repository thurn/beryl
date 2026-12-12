//! What only one kind of ability has, in one field of [`Ability`]: a triggered ability's
//! trigger, a static ability's continuous effect, a replacement ability's replacement, or a
//! mana ability's terms. The builders and readers of each are here.

use super::{Ability, AbilityKind};
use crate::continuous::{LayerSpec, ManaChange, Replacement};
use crate::effect::{Amount, Condition, Effect};
use crate::filter::Filter;
use crate::ids::{Zone, ZoneSet};
use crate::mana::ManaRestriction;
use crate::trigger::Trigger;

/// A condition on a starting deck: "each [card `each` accepts] in your starting deck [passes
/// `has`]". Each card is read as it is outside the game, a split card with both halves'
/// characteristics, and X in a mana cost counts as 0.
#[derive(Clone, Copy, Debug)]
pub struct DeckCondition {
    pub each: Filter,
    pub has: Filter,
}

/// An action a player may take with a card from their opening hand before the first turn
/// ([`Ability::opening_hand`]): "If this card is in your opening hand, you may begin the game
/// with it on the battlefield", or "you may reveal this card from your opening hand. If you
/// do, ...".
#[derive(Clone, Copy, Debug)]
pub struct OpeningHand {
    /// A condition the action is offered under, read for the card's owner as "you" before the
    /// first turn, as "and you're not the starting player" says.
    pub only_if: Option<&'static Condition>,
    /// What taking the action does, with the card as "this" and its owner as "you".
    pub action: &'static Effect,
}

/// What only one kind of ability has ([`Ability`]'s `of_kind`).
#[derive(Clone, Copy, Debug)]
pub(super) enum OfKind {
    None,
    /// Activated abilities: the cycling keyword, including typecycling.
    Cycling,
    /// Activated abilities: saddle or station, whose costs alone do not say which keyword
    /// they are ([`Ability::saddle`], [`Ability::station`]).
    Keyword(super::mounts::ActivatedKeyword),
    /// Activated abilities: how much generic mana their cost is reduced by.
    CostLessBy(&'static Amount),
    /// A Channel ability, with its optional reduction.
    Channel(Option<&'static Amount>),
    /// Triggered abilities: what they trigger on.
    Trigger(&'static Trigger),
    /// Static abilities: the continuous effect they generate on the battlefield.
    Layer(&'static LayerSpec),
    /// Static abilities: permission to cast this card while searching its owner's library.
    CastWhileSearching,
    /// Static abilities: the escape permission whose cost is on the face.
    Escape,
    /// Static abilities: mana cannot be spent on this spell's total cost.
    CantSpendMana,
    /// Static abilities: permission to cast this card from the named zone.
    CastSelfFrom(Zone),
    /// Static abilities: the affinity keyword, whose rule change is the ability's own
    /// ([`Ability::affinity`]).
    Affinity,
    /// Companion, a keyword ability that works outside the game: what every card of its
    /// owner's starting deck must be ([`Ability::companion`]).
    Companion(&'static DeckCondition),
    /// An action from an opening hand ([`Ability::opening_hand`]). Its action is the ability's
    /// body and its condition the ability's condition, so that what reads or changes an
    /// ability's effect and condition reads or changes these.
    OpeningHand,
    /// Static abilities: once during each of its controller's turns, permission to cast a
    /// spell the filter accepts from their graveyard ([`Ability::cast_from_graveyard_each_turn`]).
    CastFromGraveyard(&'static Filter),
    /// Static abilities: "bands with other [creatures `filter` accepts]"
    /// ([`Ability::bands_with_other`]).
    BandsWithOther(&'static Filter),
    /// Static abilities: toxic N, with its N ([`Ability::toxic`]).
    Toxic(u8),
    /// Static abilities on the stack: split second ([`Ability::split_second`]).
    SplitSecond,
    /// Replacement abilities: what they replace and how.
    Replacement(&'static Replacement),
    /// Permanent mana-changing abilities ([`Ability::mana_change`]).
    ManaChange(&'static ManaChange),
    /// Mana abilities. First, "Activate only if you control a [permanent this filter
    /// accepts]" ([CR 602.5]): "A player can't begin to activate an ability that's
    /// prohibited from being activated." Second, what the mana it makes may be spent on
    /// ([`Ability::spent_only`]).
    ///
    /// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
    Mana(Option<&'static Filter>, Option<&'static ManaRestriction>),
    /// Activated abilities from the hand that are special actions and don't use the stack:
    /// plot, foretell and suspend ([CR 116.2](https://yawgatog.com/resources/magic-rules/#R1162)):
    /// "There are twelve special actions".
    SpecialAction,
    /// "Splice onto [spells the filter accepts] [cost]", a static ability that works from the
    /// hand ([CR 702.47a](https://yawgatog.com/resources/magic-rules/#R70247a)): "Splice is a
    /// static ability that functions while a card is in your hand."
    Splice(&'static Filter),
    /// Rebound ([CR 702.88a](https://yawgatog.com/resources/magic-rules/#R70288a)): "If this
    /// spell was cast from your hand, instead of putting it into your graveyard as it resolves,
    /// exile it". A triggered ability whose trigger is always
    /// [`super::keywords::REBOUND_TRIGGER`] ([`Ability::rebound`]).
    Rebound,
    /// Echo's upkeep ability ([CR 702.30a](https://yawgatog.com/resources/magic-rules/#R70230a)):
    /// "At the beginning of your upkeep, if this permanent came under your control since the
    /// beginning of your last upkeep, sacrifice it unless you pay [cost]."
    Echo,
    /// Unearth's delayed ability
    /// ([CR 702.84a](https://yawgatog.com/resources/magic-rules/#R70284a)): "Exile it at the
    /// beginning of the next end step." A triggered ability whose trigger is always
    /// [`super::keywords::UNEARTH_EXILE_TRIGGER`] ([`Ability::unearth_exile`]).
    UnearthExile,
    /// Static abilities: permission to cast this card from the named zone using one of its
    /// casting options, as disturb and retrace say from a graveyard.
    CastSelfUsing(Zone, crate::cost::OptionKind),
    /// A keyword that lets a card be one of two commanders, which works in no zone of a game
    /// of two players ([`Ability::commander_keyword`]).
    Commander(super::commander::CommanderKeyword),
    /// Activated abilities: one of reconfigure's two abilities ([`Ability::reconfigure_attach`]
    /// and [`Ability::reconfigure_unattach`]), which no rule calls an equip ability.
    Reconfigure,
    /// Static abilities: daybound ([`Ability::daybound`]).
    Daybound,
    /// Static abilities: nightbound ([`Ability::nightbound`]).
    Nightbound,
    /// Activated abilities: craft ([`Ability::craft`]).
    Craft,
    /// Static abilities: start your engines! ([`Ability::start_your_engines`]).
    StartYourEngines,
}

impl OfKind {
    /// The control and spending restrictions of a mana ability.
    const fn mana(self) -> (Option<&'static Filter>, Option<&'static ManaRestriction>) {
        match self {
            OfKind::Mana(filter, spend) => (filter, spend),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..) => (None, None),
        }
    }
}

impl Ability {
    /// "You can't spend mana to cast this spell." The restriction applies as it is cast,
    /// including when it is cast for an alternative cost.
    pub const fn cant_spend_mana() -> Ability {
        Ability {
            of_kind: OfKind::CantSpendMana,
            zones: ZoneSet::STACK,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Whether this is a spell's restriction on spending mana to cast it.
    pub const fn forbids_spending_mana(&self) -> bool {
        matches!(self.of_kind, OfKind::CantSpendMana)
    }

    /// "You may cast this card from your graveyard" (or the other named zone).
    /// Cast it using its normal costs and timing. Use [`Ability::only_if`] to restrict the
    /// permission to positions where a condition holds.
    pub const fn cast_self_from(zone: Zone) -> Ability {
        Ability {
            of_kind: OfKind::CastSelfFrom(zone),
            zones: ZoneSet::of(zone),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The zone from which this ability permits casting its own card.
    pub const fn self_cast_zone(&self) -> Option<Zone> {
        match self.of_kind {
            OfKind::CastSelfFrom(zone) => Some(zone),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// "Channel — [mana], Discard this card: [effect]."
    pub const fn channel(mana: crate::ManaCost) -> Ability {
        Ability {
            of_kind: OfKind::Channel(None),
            ..Ability::activated(crate::Cost::of(mana, &[crate::CostPart::DISCARD])).in_hand()
        }
    }

    /// Whether the ability's Oracle text labels it Channel.
    pub const fn is_channel(&self) -> bool {
        matches!(self.of_kind, OfKind::Channel(_))
    }

    /// Reduces the generic mana in this activation's cost by the given amount.
    #[must_use]
    pub const fn costs_less_by(self, amount: &'static Amount) -> Ability {
        assert!(matches!(self.kind, AbilityKind::Activated));
        let of_kind = if self.is_channel() {
            OfKind::Channel(Some(amount))
        } else {
            assert!(
                matches!(self.of_kind, OfKind::None | OfKind::CostLessBy(_)),
                "this ability already uses its kind-specific data"
            );
            OfKind::CostLessBy(amount)
        };
        Ability { of_kind, ..self }
    }

    /// The amount of generic mana this activation's cost is reduced by.
    pub const fn cost_reduction(&self) -> Option<&'static Amount> {
        match self.of_kind {
            OfKind::CostLessBy(amount) => Some(amount),
            OfKind::Channel(amount) => amount,
            OfKind::None
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// "While you're searching your library, you may cast this card from your library."
    /// This static ability works in the library ([CR 113.6b]): "An ability that states
    /// which zones it functions in functions only from those zones." It allows only the
    /// owner searching their own library to cast this card, before finding a card. The cast
    /// card leaves the library. The search continues with the remaining cards in their
    /// existing order until the effect shuffles.
    ///
    /// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
    pub const fn cast_while_searching() -> Ability {
        Ability {
            of_kind: OfKind::CastWhileSearching,
            zones: ZoneSet::of(Zone::Library),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// "Companion—Each [card `condition.each` accepts] in your starting deck [passes
    /// `condition.has`]" ([CR 702.139a]): "Companion is a keyword ability that functions
    /// outside the game. It’s written as “Companion—[Condition].” Before the game begins, you
    /// may reveal one card you own from outside the game with a companion ability whose
    /// condition is fulfilled by your starting deck." The ability works in no zone: the rules
    /// read it of the cards outside the game before the game begins.
    ///
    /// [CR 702.139a]: https://yawgatog.com/resources/magic-rules/#R702139a
    pub const fn companion(condition: &'static DeckCondition) -> Ability {
        Ability {
            of_kind: OfKind::Companion(condition),
            zones: ZoneSet::NONE,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The condition of a companion ability ([`Ability::companion`]).
    pub const fn companion_condition(&self) -> Option<&'static DeckCondition> {
        match self.of_kind {
            OfKind::Companion(condition) => Some(condition),
            OfKind::OpeningHand
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// "If this card is in your opening hand, you may [take `opening.action`]" ([CR 103.6]):
    /// "Some cards allow a player to take actions with them from their opening hand. Once the
    /// mulligan process (see rule 103.5) is complete, the starting player may take any such
    /// actions in any order. Then each other player in turn order may do the same." The action
    /// is the ability's body, carried out with no stack entry and the card in its owner's hand
    /// as its source, and its condition is `opening.only_if`. The ability works in no zone:
    /// the rules read it of the cards in the opening hands, once, before the first turn.
    ///
    /// [CR 103.6]: https://yawgatog.com/resources/magic-rules/#R1036
    pub const fn opening_hand(opening: &'static OpeningHand) -> Ability {
        let needy = match opening.action.needs() {
            Some(objects) => !objects.needs_a_resolution(),
            None => false,
        };
        Ability {
            of_kind: OfKind::OpeningHand,
            zones: ZoneSet::NONE,
            body: crate::Behavior::Data(opening.action),
            condition: opening.only_if,
            needy,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Whether it has an effect to carry out ([`Ability::effect`]): it resolves, it replaces an
    /// event with its effect, or it acts from an opening hand.
    pub(super) const fn carries_effect(&self) -> bool {
        self.resolves()
            || matches!(self.kind, AbilityKind::Replacement)
            || self.acts_from_opening_hand()
    }

    /// Whether it acts from an opening hand ([`Ability::opening_hand`]).
    pub const fn acts_from_opening_hand(&self) -> bool {
        matches!(self.of_kind, OfKind::OpeningHand)
    }

    /// The action of an ability that acts from an opening hand ([`Ability::opening_hand`]),
    /// and the condition it is offered under.
    pub const fn opening_hand_action(&self) -> Option<OpeningHand> {
        match self.of_kind {
            OfKind::OpeningHand => match self.body {
                crate::Behavior::Data(action) => Some(OpeningHand {
                    only_if: self.condition,
                    action,
                }),
                crate::Behavior::Custom(_) => None,
            },
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// "Once during each of your turns, you may cast a [spell `spells` accepts] from your
    /// graveyard." A static ability of a permanent: its controller may cast a card they own
    /// from their graveyard, with the usual timing and costs, once in each of their turns for
    /// each permanent with the ability. The filter is read of the spell as it would be cast,
    /// with the value of X chosen. A spell cast from the graveyard under another permission,
    /// such as flashback, leaves the permission unused.
    pub const fn cast_from_graveyard_each_turn(spells: &'static Filter) -> Ability {
        Ability {
            of_kind: OfKind::CastFromGraveyard(spells),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The spells a permission to cast from a graveyard once each turn accepts
    /// ([`Ability::cast_from_graveyard_each_turn`]).
    pub const fn graveyard_cast(&self) -> Option<&'static Filter> {
        match self.of_kind {
            OfKind::CastFromGraveyard(spells) => Some(spells),
            OfKind::BandsWithOther(_)
            | OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// "Bands with other [creatures `quality` accepts]" ([CR 702.22c]): "They may also declare
    /// that one or more attacking [quality] creatures with “bands with other [quality]” and any
    /// number of other attacking [quality] creatures are all in a band." The same quality
    /// decides who assigns combat damage ([CR 702.22j]): an attacker blocked by a creature
    /// that has this ability and passes `quality` and by another creature that passes it has
    /// its damage assigned by the defending player, and [CR 702.22k] says the same of a
    /// blocker for the active player.
    ///
    /// It is a form of banding ([CR 702.22b]): "If an effect causes a permanent to lose
    /// banding, the permanent loses all “bands with other” abilities as well." It is an
    /// ability of its own, not a keyword bit, so that a face can print it, grant it
    /// ([`crate::Modification::Grant`]) and lose it with its other abilities in layer 6.
    ///
    /// [CR 702.22b]: https://yawgatog.com/resources/magic-rules/#R70222b
    /// [CR 702.22c]: https://yawgatog.com/resources/magic-rules/#R70222c
    /// [CR 702.22j]: https://yawgatog.com/resources/magic-rules/#R70222j
    /// [CR 702.22k]: https://yawgatog.com/resources/magic-rules/#R70222k
    pub const fn bands_with_other(quality: &'static Filter) -> Ability {
        Ability {
            of_kind: OfKind::BandsWithOther(quality),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The quality of a "bands with other" ability ([`Ability::bands_with_other`]).
    pub const fn bands_with(&self) -> Option<&'static Filter> {
        match self.of_kind {
            OfKind::BandsWithOther(quality) => Some(quality),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }

    /// Whether this ability permits casting this card from its owner's library while they search.
    pub const fn permits_cast_while_searching(&self) -> bool {
        matches!(self.of_kind, OfKind::CastWhileSearching) && self.zones.contains(Zone::Library)
    }

    /// "Activate only if you control a [permanent `filter` accepts]" (CR 602.5), of a mana
    /// ability.
    #[must_use]
    pub const fn if_you_control(self, filter: &'static Filter) -> Ability {
        assert!(
            matches!(self.kind, AbilityKind::Mana),
            "only a mana ability is restricted by what you control"
        );
        let spend = self.spend();
        Ability {
            of_kind: OfKind::Mana(Some(filter), spend),
            ..self
        }
    }

    /// "Spend this mana only to [`restriction`'s spells], and [its rider]" ([CR 106.6]): "Some
    /// spells or abilities that produce mana restrict how that mana can be spent, have an
    /// additional effect that affects the spell or ability that mana is spent on", of a mana
    /// ability.
    ///
    /// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
    #[must_use]
    pub const fn spent_only(self, restriction: &'static ManaRestriction) -> Ability {
        assert!(
            matches!(self.kind, AbilityKind::Mana),
            "only a mana ability's mana is restricted"
        );
        let only_if_you_control = self.only_if_you_control();
        Ability {
            of_kind: OfKind::Mana(only_if_you_control, Some(restriction)),
            ..self
        }
    }

    /// Changes what a triggered ability listens to, keeping its effect and restrictions.
    /// Used when comparing a definition to one with a different trigger.
    ///
    /// # Panics
    ///
    /// If this is not a triggered ability.
    #[must_use]
    pub const fn with_trigger(self, trigger: &'static Trigger) -> Self {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        Self {
            of_kind: OfKind::Trigger(trigger),
            ..self
        }
    }

    /// A triggered ability: what it triggers on.
    #[inline]
    pub const fn trigger(&self) -> Option<&'static Trigger> {
        match self.of_kind {
            OfKind::Trigger(trigger) => Some(trigger),
            OfKind::Rebound => Some(&super::keywords::REBOUND_TRIGGER),
            OfKind::Echo => Some(&super::keywords::ECHO_TRIGGER),
            OfKind::UnearthExile => Some(&super::keywords::UNEARTH_EXILE_TRIGGER),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Layer(_)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::CastSelfUsing(..) => None,
        }
    }

    /// A replacement ability: what it replaces and how; `None` for any other kind.
    #[inline]
    pub const fn replacement(&self) -> Option<&'static Replacement> {
        match self.of_kind {
            OfKind::Replacement(replacement) => Some(replacement),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..) => None,
        }
    }

    /// A permanent's mana-changing ability ([`Ability::mana_change`]); `None` for any other kind.
    #[inline]
    pub const fn changes_mana(&self) -> Option<&'static ManaChange> {
        match self.of_kind {
            OfKind::ManaChange(change) => Some(change),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::Replacement(_)
            | OfKind::Mana(..)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..) => None,
        }
    }

    /// A static ability: the continuous effect it generates.
    #[inline]
    pub const fn layer(&self) -> Option<&'static LayerSpec> {
        match self.of_kind {
            OfKind::Layer(layer) => Some(layer),
            OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::Companion(_)
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::OpeningHand
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..) => None,
        }
    }

    /// A mana ability: what its controller must control to activate it
    /// ([`Ability::if_you_control`]).
    #[inline]
    pub const fn only_if_you_control(&self) -> Option<&'static Filter> {
        self.of_kind.mana().0
    }

    /// A mana ability: what the mana it makes may be spent on, and what it does to the spell
    /// it pays for ([`Ability::spent_only`]).
    #[inline]
    pub const fn spend(&self) -> Option<&'static ManaRestriction> {
        self.of_kind.mana().1
    }
}
