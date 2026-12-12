//! [`CastingOption`]: the alternative and additional costs a face prints, and what each one
//! is.

use crate::Ability;
use crate::characteristics::Types;
use crate::cost::{Chosen, Cost, CostAction, CostPart, Measure};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::AbilityIx;
use crate::mana::ManaCost;

use super::CastingKind;

/// An alternative or additional cost printed on a face, which its caster may choose to pay as
/// they cast it ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastingOption {
    /// [CR 702.33a](https://yawgatog.com/resources/magic-rules/#R70233a): "'Kicker [cost]'
    /// means 'You may pay an additional [cost] as you cast this spell.'" `min_x` is the
    /// least X a kicker of {X} allows, 1 for "X can't be 0".
    Kicker { cost: ManaCost, min_x: u8 },
    /// [CR 702.175a](https://yawgatog.com/resources/magic-rules/#R702175a): "'Offspring
    /// [cost]' means 'You may pay an additional [cost] as you cast this spell'".
    Offspring(ManaCost),
    /// [CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a): "'Impending
    /// N--[cost]' means 'You may choose to pay [cost] rather than pay this spell's mana
    /// cost,' 'If you chose to pay this permanent's impending cost, it enters with N time
    /// counters on it,'".
    Impending { cost: ManaCost, counters: u8 },
    /// [CR 702.96a](https://yawgatog.com/resources/magic-rules/#R70296a): "Overload [cost]"
    /// means "You may choose to pay [cost] rather than pay this spell's mana cost" and "If you
    /// chose to pay this spell's overload cost, change its text by replacing all instances of
    /// the word 'target' with the word 'each.'" The changed text is the face's spell ability
    /// at index `ability`, an untargeted [`AbilityKind::Spell`](crate::AbilityKind::Spell) the face lists after its own.
    Overload { cost: ManaCost, ability: AbilityIx },
    /// [CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a): "Evoke [cost]" means
    /// "You may cast this card by paying [cost] rather than paying its mana cost" and "When
    /// this permanent enters, if its evoke cost was paid, its controller sacrifices it." The
    /// cost is `cost` and `parts`, as Subtlety's "Evoke--Exile a blue card from your hand."
    /// The face lists [`Ability::evoke`](crate::Ability::evoke) too.
    Evoke {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// An alternative cost no keyword names
    /// ([CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)): "Some spells have
    /// alternative costs. An alternative cost is a cost listed in a spell's text, or applied
    /// to it from another effect, that its controller may pay rather than paying the spell's
    /// mana cost." The cost is `cost` and `parts`, as Force of Will's "You may pay 1 life and
    /// exile a blue card from your hand rather than pay this spell's mana cost."
    Alternative {
        condition: Option<&'static crate::Condition>,
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Escape ([CR 702.138a]): "Escape represents a static ability that functions while the
    /// card with escape is in a player's graveyard. 'Escape [cost]' means 'You may cast this
    /// card from your graveyard by paying [cost] rather than paying its mana cost.'" A face
    /// lists its printed escape cost here, with [`crate::Ability::escape`] for the keyword
    /// ability. For escape granted by an effect, [`Castings::ESCAPE`] selects the face's
    /// mana cost and [`ESCAPE_EXILES`].
    ///
    /// [CR 702.138a]: https://yawgatog.com/resources/magic-rules/#R702138a
    Escape {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Mutate ([CR 702.140a]): "'Mutate [cost]' means 'You may pay [cost] rather than pay this
    /// spell's mana cost. If you do, it becomes a mutating creature spell and targets a
    /// non-Human creature with the same owner as this spell.'" The mutating creature spell's target and what it does as it resolves are the
    /// face's spell ability at index `ability` ([`crate::Effect::Mutate`]), which the face
    /// lists after its own and which only a spell cast for its mutate cost has.
    ///
    /// [CR 702.140a]: https://yawgatog.com/resources/magic-rules/#R702140a
    Mutate { cost: ManaCost, ability: AbilityIx },
    /// Morph ([CR 702.37a]): "You may cast this card as a 2/2 face-down creature with
    /// no text, no name, no subtypes, and no mana cost by paying {3} rather than paying
    /// its mana cost." The listed cost turns the permanent face up (see CR 702.37e).
    ///
    /// [CR 702.37a]: https://yawgatog.com/resources/magic-rules/#R70237a
    Morph(Cost),
    /// Choose both halves of a split card when casting it from hand.
    Fuse,
    /// Prototype ([CR 702.160a]): "A player who casts a spell with prototype can choose to
    /// cast that card 'prototyped.' If they do, the alternative set of its power, toughness,
    /// and mana cost characteristics are used." The face lists it with that set, and the
    /// definition supplies the face it makes ([`crate::Face::prototyped`]) after the printed
    /// one, at [`crate::FaceIx::PROTOTYPE`]. A prototyped spell is cast as that face with
    /// this option chosen, so it is not an alternative cost (see [CR 719.3]) and adds none.
    ///
    /// [CR 702.160a]: https://yawgatog.com/resources/magic-rules/#R702160a
    /// [CR 719.3]: https://yawgatog.com/resources/magic-rules/#R7193
    Prototype {
        cost: ManaCost,
        power: i8,
        toughness: i8,
    },
    /// Dash ([CR 702.109a]): "You may cast this card by paying [cost] rather than its
    /// mana cost". The face lists [`crate::Ability::dash`] for the permanent's haste.
    ///
    /// [CR 702.109a]: https://yawgatog.com/resources/magic-rules/#R702109a
    Dash(ManaCost),
    /// Warp ([CR 702.185a]): "You may cast this card from your hand by paying [cost]
    /// rather than its mana cost". The paid option supplies the delayed ability.
    ///
    /// [CR 702.185a]: https://yawgatog.com/resources/magic-rules/#R702185a
    Warp(ManaCost),
    /// Miracle ([CR 702.94a]): "'Miracle [cost]' means 'You may reveal this card from your
    /// hand as you draw it if it's the first card you've drawn this turn. When you reveal this
    /// card this way, you may cast it by paying [cost] rather than its mana cost.'" Priority
    /// never offers it: only the linked trigger's cast does. The face lists
    /// [`crate::Ability::miracle`] for that trigger.
    ///
    /// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
    Miracle(ManaCost),
    /// Flashback printed on a face ([CR 702.34a]): "'Flashback [cost]' means 'You may cast
    /// this card from your graveyard if the resulting spell is an instant or sorcery spell by
    /// paying [cost] rather than paying its mana cost' and 'If the flashback cost was paid,
    /// exile this card instead of putting it anywhere else any time it would leave the
    /// stack.'" The cost is `cost` and `parts`, as Dread Return's "Flashback--Sacrifice three
    /// creatures" or Faithless Looting's "Flashback {2}{R}". Flashback an effect grants
    /// for the card's mana cost is a casting permission instead
    /// ([`crate::Effect::GainFlashback`]).
    ///
    /// [CR 702.34a]: https://yawgatog.com/resources/magic-rules/#R70234a
    Flashback {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Replicate ([CR 702.56a]): "'Replicate [cost]' means 'As an additional cost to cast
    /// this spell, you may pay [cost] any number of times' and 'When you cast this spell, if
    /// a replicate cost was paid for it, copy it for each time its replicate cost was paid. If
    /// the spell has any targets, you may choose new targets for any of the copies.'" The face
    /// lists [`crate::Ability::replicate`] for the cast trigger.
    ///
    /// [CR 702.56a]: https://yawgatog.com/resources/magic-rules/#R70256a
    Replicate(ManaCost),
    /// Madness ([CR 702.35a](https://yawgatog.com/resources/magic-rules/#R70235a)): "'Madness [cost]' means 'If a player
    /// would discard this card, that player discards it, but exiles it instead of putting it
    /// into their graveyard' and 'When this card is exiled this way, its owner may cast it by
    /// paying [cost] rather than paying its mana cost." Castable only through the madness
    /// trigger.
    Madness(ManaCost),
    /// Foretell ([CR 702.143a](https://yawgatog.com/resources/magic-rules/#R702143a)): "They may cast that card after the current
    /// turn has ended by paying any foretell cost it has rather than paying that spell's mana
    /// cost." Castable only under a foretold permission.
    Foretell(ManaCost),
    /// Blitz ([CR 702.152a](https://yawgatog.com/resources/magic-rules/#R702152a)): "'Blitz [cost]' means 'You may cast this
    /// card by paying [cost] rather than its mana cost,'". The cost is `cost` and `parts`, as
    /// "Blitz--{2}{B}{B}, Pay 2 life".
    Blitz {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Emerge ([CR 702.119a](https://yawgatog.com/resources/magic-rules/#R702119a)): "'Emerge [cost]' means 'You may cast this
    /// spell by paying [cost] and sacrificing a creature rather than paying its mana cost' and
    /// 'If you chose to pay this spell's emerge cost, its total cost is reduced by an amount of
    /// generic mana equal to the sacrificed creature's mana value.'" `parts` is the one
    /// sacrifice, of a creature or, for "Emerge from [quality]" ([CR 702.119b](https://yawgatog.com/resources/magic-rules/#R702119b)),
    /// of a permanent of that quality.
    Emerge {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Bestow ([CR 702.103a](https://yawgatog.com/resources/magic-rules/#R702103a)): "'Bestow [cost]' means 'As you cast this
    /// spell, you may choose to cast it bestowed. If you do, you pay [cost] rather than its mana
    /// cost.'" A bestowed spell is cast with the face at [`crate::FaceIx::BESTOWED`].
    Bestow(ManaCost),
    /// Disturb ([CR 702.146a](https://yawgatog.com/resources/magic-rules/#R702146a)): "'Disturb [cost]' means 'You may cast this
    /// card transformed from your graveyard by paying [cost] rather than its mana cost.'" The
    /// spell has [`crate::FaceIx::BACK`] up.
    Disturb(ManaCost),
    /// Retrace ([CR 702.81a](https://yawgatog.com/resources/magic-rules/#R70281a)): "'Retrace' means 'You may cast this card
    /// from your graveyard by discarding a land card as an additional cost to cast it.'" The
    /// additional cost is [`RETRACE_PARTS`].
    Retrace,
    /// Bargain ([CR 702.166a](https://yawgatog.com/resources/magic-rules/#R702166a)): "'Bargain' means 'As an additional cost to
    /// cast this spell, you may sacrifice an artifact, enchantment, or token.'" The cost is
    /// [`BARGAIN_PARTS`].
    Bargain,
    /// Casualty N ([CR 702.153a](https://yawgatog.com/resources/magic-rules/#R702153a)): "Casualty N means 'As an additional cost
    /// to cast this spell, you may sacrifice a creature with power N or greater,' and 'When you
    /// cast this spell, if a casualty cost was paid for it, copy it." The cost is one of
    /// [`CASUALTY_PARTS`].
    Casualty(u8),
    /// Buyback ([CR 702.27a](https://yawgatog.com/resources/magic-rules/#R70227a)): "'Buyback [cost]' means 'You may pay an
    /// additional [cost] as you cast this spell' and 'If the buyback cost was paid, put this
    /// spell into its owner's hand instead of into that player's graveyard as it resolves.'"
    Buyback(ManaCost),
    /// Entwine ([CR 702.42a](https://yawgatog.com/resources/magic-rules/#R70242a)): "'Entwine [cost]' means 'You may choose all
    /// modes of this spell instead of just the number specified. If you do, you pay an
    /// additional [cost].'"
    Entwine {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Multikicker ([CR 702.33c](https://yawgatog.com/resources/magic-rules/#R70233c)): "'Multikicker [cost]' means 'You may pay
    /// an additional [cost] any number of times as you cast this spell.' A multikicker cost is a
    /// kicker cost."
    Multikicker(ManaCost),
    /// Aftermath ([CR 702.127a](https://yawgatog.com/resources/magic-rules/#R702127a)), listed on the half that has it:
    /// "'Aftermath' means 'You may cast this half of this split card from your graveyard,' 'This
    /// half of this split card can't be cast from any zone other than a graveyard,' and 'If this
    /// spell was cast from a graveyard, exile it instead of putting it anywhere else any time it
    /// would leave the stack.'"
    Aftermath,
    /// Gift ([CR 702.174a]): "The first ability is always 'As an additional cost to cast this
    /// spell, you may choose an opponent.'" It costs no mana and nothing else: choosing to pay
    /// it is the promise ([CR 702.174k]): "If a spell's controller declares the intention to
    /// pay a spell's gift cost, that spell's gift was promised." The face lists the second
    /// ability too, [`Ability::gift_enters`] on a permanent or [`Ability::gift_spell`] on an
    /// instant or sorcery, whose effect is the gift.
    ///
    /// [CR 702.174a]: https://yawgatog.com/resources/magic-rules/#R702174a
    /// [CR 702.174k]: https://yawgatog.com/resources/magic-rules/#R702174k
    Gift,
    /// Megamorph ([CR 702.37b]), a variant of morph: "'Megamorph [cost]' means 'You may cast
    /// this card as a 2/2 face-down creature with no text, no name, no subtypes, and no mana
    /// cost by paying {3} rather than paying its mana cost' and 'As this permanent is turned
    /// face up, put a +1/+1 counter on it if its megamorph cost was paid to turn it face up.' A
    /// megamorph cost is a morph cost." The listed cost turns the permanent face up. Read with
    /// [`CastingOption::face_down_cast`].
    ///
    /// [CR 702.37b]: https://yawgatog.com/resources/magic-rules/#R70237b
    Megamorph(Cost),
    /// Disguise ([CR 702.168a]): "'Disguise [cost]' means 'You may cast this card as a 2/2
    /// face-down creature with ward {2}, no name, no subtypes, and no mana cost by paying {3}
    /// rather than paying its mana cost.'" The spell's face is [`crate::FaceIx::DOWN_WARD`],
    /// and the listed cost turns the permanent face up (see CR 702.168d). Read with
    /// [`CastingOption::face_down_cast`].
    ///
    /// [CR 702.168a]: https://yawgatog.com/resources/magic-rules/#R702168a
    Disguise(Cost),
}

/// The part of a granted escape cost that is not mana ([`CastingOption::Escape`]): "exile
/// three other cards from your graveyard". The one card that grants escape says three, so the
/// number is fixed here rather than carried by every cast.
pub static ESCAPE_EXILES: [CostPart; 1] = [CostPart::exile_other(3, Zone::Graveyard, Filter::Any)];

/// Retrace's additional cost ([`CastingOption::Retrace`]): "discarding a land card".
pub static RETRACE_PARTS: [CostPart; 1] = [CostPart::Chosen(
    CostAction::Discard,
    Chosen {
        zone: Zone::Hand,
        filter: Filter::Types(Types::LAND),
        other: false,
        measure: Measure::Count(1),
    },
)];

/// Bargain's additional cost ([`CastingOption::Bargain`]): "sacrifice an artifact,
/// enchantment, or token".
pub static BARGAIN_PARTS: [CostPart; 1] = [CostPart::sacrifice(Filter::AnyOf(&[
    Filter::Types(Types::ARTIFACT),
    Filter::Types(Types::ENCHANTMENT),
    Filter::Token,
]))];

/// Casualty N's additional cost ([`CastingOption::Casualty`]): "sacrifice a creature with
/// power N or greater", for N from 1 to 4, the values printed on cards (Make Disappear's
/// "Casualty 1", Ob Nixilis, the Adversary's "Casualty X" aside).
pub static CASUALTY_PARTS: [[CostPart; 1]; 4] =
    [[casualty(1)], [casualty(2)], [casualty(3)], [casualty(4)]];

/// "Sacrifice a creature with power `n` or greater".
const fn casualty(n: i8) -> CostPart {
    CostPart::sacrifice(Filter::All(match n {
        1 => &[Filter::Types(Types::CREATURE), Filter::PowerAtLeast(1)],
        2 => &[Filter::Types(Types::CREATURE), Filter::PowerAtLeast(2)],
        3 => &[Filter::Types(Types::CREATURE), Filter::PowerAtLeast(3)],
        _ => &[Filter::Types(Types::CREATURE), Filter::PowerAtLeast(4)],
    }))
}

/// Casualty's second ability ([CR 702.153a](https://yawgatog.com/resources/magic-rules/#R702153a)):
/// "When you cast this spell, if a casualty cost was paid for it, copy it. If the spell has any
/// targets, you may choose new targets for the copy." It works on the stack. Only a spell cast
/// with its casualty cost paid has it triggered ([`OptionTrigger::Cast`]), so it needs no
/// condition, and the copy, which is not cast, never triggers it again.
pub static CASUALTY_COPY: Ability = Ability::triggered(&crate::Trigger::CAST)
    .on_the_stack()
    .effect(&crate::Effect::CopySpell {
        spells: crate::Objects::This,
        count: crate::Amount::Fixed(1),
        except: None,
        new_targets: true,
    });

/// Which [`CastingOption`] an option is, without its costs: one variant for each, in the same
/// order, as a protocol message or an ability that names an option says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionKind {
    Kicker,
    Offspring,
    Impending,
    Overload,
    Evoke,
    Alternative,
    Escape,
    Mutate,
    Morph,
    Fuse,
    Prototype,
    Dash,
    Warp,
    Miracle,
    Flashback,
    Replicate,
    Madness,
    Foretell,
    Blitz,
    Emerge,
    Bestow,
    Disturb,
    Retrace,
    Bargain,
    Casualty,
    Buyback,
    Entwine,
    Multikicker,
    Aftermath,
    Gift,
    Megamorph,
    Disguise,
}

/// When the ability a paid option supplies ([`CastingOption::trigger`]) triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionTrigger {
    /// As the spell becomes cast
    /// ([CR 601.2i](https://yawgatog.com/resources/magic-rules/#R6012i)): "Any abilities that
    /// trigger when a spell is cast or put onto the stack trigger at this time."
    Cast,
    /// As the spell becomes a permanent: a delayed ability that receives the new permanent
    /// as [`crate::Objects::TriggeredOn`] (see
    /// [CR 608.3g](https://yawgatog.com/resources/magic-rules/#R6083g)). Dash, warp and blitz.
    Resolution,
    /// As the card is exiled instead of being discarded, madness's second ability.
    Exiled,
}

impl CastingOption {
    /// An unconditional alternative to the spell's mana cost.
    pub const fn alternative(cost: ManaCost, parts: &'static [CostPart]) -> Self {
        Self::Alternative {
            condition: None,
            cost,
            parts,
        }
    }

    /// An alternative cost available when the condition holds for the caster.
    pub const fn alternative_if(
        condition: &'static crate::Condition,
        cost: ManaCost,
        parts: &'static [CostPart],
    ) -> Self {
        Self::Alternative {
            condition: Some(condition),
            cost,
            parts,
        }
    }

    /// The ability the paid option supplies, and when it triggers. Madness supplies its cast
    /// as the card is exiled instead of being discarded ([`crate::MADNESS_CAST`]), and blitz
    /// its sacrifice at the next end step ([`Ability::BLITZ_SACRIFICE`]).
    pub const fn trigger(self) -> Option<(OptionTrigger, &'static Ability)> {
        match self {
            CastingOption::Dash(_) => Some((OptionTrigger::Resolution, &Ability::DASH_RETURN)),
            CastingOption::Warp(_) => Some((OptionTrigger::Resolution, const { &Ability::warp() })),
            CastingOption::Casualty(_) => Some((OptionTrigger::Cast, &CASUALTY_COPY)),
            CastingOption::Madness(_) => Some((OptionTrigger::Exiled, &crate::MADNESS_CAST)),
            CastingOption::Blitz { .. } => {
                Some((OptionTrigger::Resolution, &Ability::BLITZ_SACRIFICE))
            }
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Overload { .. }
            | CastingOption::Evoke { .. }
            | CastingOption::Alternative { .. }
            | CastingOption::Escape { .. }
            | CastingOption::Mutate { .. }
            | CastingOption::Morph(_)
            | CastingOption::Megamorph(_)
            | CastingOption::Disguise(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            | CastingOption::Flashback { .. }
            | CastingOption::Foretell(_)
            | CastingOption::Emerge { .. }
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Retrace
            | CastingOption::Bargain
            | CastingOption::Gift
            | CastingOption::Buyback(_)
            | CastingOption::Entwine { .. }
            | CastingOption::Multikicker(_)
            | CastingOption::Aftermath => None,
        }
    }

    /// "Overload [cost]", whose changed text is the face's ability at `ability`, counting
    /// from 0: [`CastingOption::Overload`], as a card file writes it.
    pub const fn overload(cost: ManaCost, ability: u8) -> CastingOption {
        CastingOption::Overload {
            cost,
            ability: AbilityIx::new(ability),
        }
    }

    /// "Mutate [cost]", whose mutating creature spell's ability is the face's ability at
    /// `ability`, counting from 0: [`CastingOption::Mutate`], as a card file writes it.
    pub const fn mutate(cost: ManaCost, ability: u8) -> CastingOption {
        CastingOption::Mutate {
            cost,
            ability: AbilityIx::new(ability),
        }
    }

    /// The face's ability that only a spell cast with this option paid has: an overloaded
    /// spell's changed text, or a mutating creature spell's target and merge.
    pub const fn ability(self) -> Option<AbilityIx> {
        match self {
            CastingOption::Overload { ability, .. } | CastingOption::Mutate { ability, .. } => {
                Some(ability)
            }
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Evoke { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Alternative { .. }
            | CastingOption::Escape { .. }
            | CastingOption::Morph(_)
            | CastingOption::Megamorph(_)
            | CastingOption::Disguise(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            | CastingOption::Flashback { .. }
            | CastingOption::Madness(_)
            | CastingOption::Foretell(_)
            | CastingOption::Blitz { .. }
            | CastingOption::Emerge { .. }
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Retrace
            | CastingOption::Bargain
            | CastingOption::Gift
            | CastingOption::Casualty(_)
            | CastingOption::Buyback(_)
            | CastingOption::Entwine { .. }
            | CastingOption::Multikicker(_)
            | CastingOption::Aftermath => None,
        }
    }

    /// The kind of cost paid by choosing this option, which an effect may ask about later.
    /// Morph, fuse, prototype, bestow and disturb select a different set of spell
    /// characteristics, which supply the base cost and say what was cast. Nothing asks later
    /// whether emerge, retrace, casualty, buyback, entwine or aftermath was paid. A
    /// multikicker cost is a kicker cost ([CR 702.33c]), so "if it was kicked" reads it
    /// ([CR 702.33d]): "If a spell's controller declares the intention to pay any of that
    /// spell's kicker costs, that spell has been 'kicked.'"
    ///
    /// [CR 702.33c]: https://yawgatog.com/resources/magic-rules/#R70233c
    /// [CR 702.33d]: https://yawgatog.com/resources/magic-rules/#R70233d
    pub const fn kind(self) -> Option<CastingKind> {
        Some(match self {
            CastingOption::Kicker { .. } | CastingOption::Multikicker(_) => CastingKind::Kicker,
            CastingOption::Offspring(_) => CastingKind::Offspring,
            CastingOption::Replicate(_) => CastingKind::Replicate,
            CastingOption::Impending { .. } => CastingKind::Impending,
            CastingOption::Overload { .. } => CastingKind::Overload,
            CastingOption::Evoke { .. } => CastingKind::Evoke,
            CastingOption::Dash(_) => CastingKind::Dash,
            CastingOption::Warp(_) => CastingKind::Warp,
            CastingOption::Alternative { .. } => CastingKind::Alternative,
            CastingOption::Escape { .. } => CastingKind::Escape,
            CastingOption::Mutate { .. } => CastingKind::Mutate,
            CastingOption::Miracle(_) => CastingKind::Miracle,
            CastingOption::Flashback { .. } => CastingKind::Flashback,
            CastingOption::Madness(_) => CastingKind::Madness,
            CastingOption::Blitz { .. } => CastingKind::Blitz,
            CastingOption::Foretell(_) => CastingKind::Foretell,
            CastingOption::Bargain => CastingKind::Bargain,
            CastingOption::Gift => CastingKind::Gift,
            CastingOption::Morph(_)
            | CastingOption::Megamorph(_)
            | CastingOption::Disguise(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Emerge { .. }
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Retrace
            | CastingOption::Casualty(_)
            | CastingOption::Buyback(_)
            | CastingOption::Entwine { .. }
            | CastingOption::Aftermath => {
                return None;
            }
        })
    }

    /// The cost that turns a permanent cast face down with this option face up, and the face
    /// the spell has: [`crate::FaceIx::DOWN`] for morph and megamorph, and
    /// [`crate::FaceIx::DOWN_WARD`] for disguise, which adds ward {2}. Every reader of a
    /// face-down cast asks this, so the three keywords are one path.
    pub const fn face_down_cast(&self) -> Option<(Cost, crate::FaceIx)> {
        match *self {
            CastingOption::Morph(cost) | CastingOption::Megamorph(cost) => {
                Some((cost, crate::FaceIx::DOWN))
            }
            CastingOption::Disguise(cost) => Some((cost, crate::FaceIx::DOWN_WARD)),
            CastingOption::Gift
            | CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Impending { .. }
            | CastingOption::Overload { .. }
            | CastingOption::Evoke { .. }
            | CastingOption::Alternative { .. }
            | CastingOption::Escape { .. }
            | CastingOption::Mutate { .. }
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Miracle(_)
            | CastingOption::Flashback { .. }
            | CastingOption::Replicate(_)
            | CastingOption::Madness(_)
            | CastingOption::Foretell(_)
            | CastingOption::Blitz { .. }
            | CastingOption::Emerge { .. }
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Retrace
            | CastingOption::Bargain
            | CastingOption::Casualty(_)
            | CastingOption::Buyback(_)
            | CastingOption::Entwine { .. }
            | CastingOption::Multikicker(_)
            | CastingOption::Aftermath => None,
        }
    }

    /// Which option this is, without its costs.
    pub const fn option_kind(self) -> OptionKind {
        match self {
            CastingOption::Kicker { .. } => OptionKind::Kicker,
            CastingOption::Offspring(_) => OptionKind::Offspring,
            CastingOption::Impending { .. } => OptionKind::Impending,
            CastingOption::Overload { .. } => OptionKind::Overload,
            CastingOption::Evoke { .. } => OptionKind::Evoke,
            CastingOption::Alternative { .. } => OptionKind::Alternative,
            CastingOption::Escape { .. } => OptionKind::Escape,
            CastingOption::Mutate { .. } => OptionKind::Mutate,
            CastingOption::Morph(_) => OptionKind::Morph,
            CastingOption::Megamorph(_) => OptionKind::Megamorph,
            CastingOption::Disguise(_) => OptionKind::Disguise,
            CastingOption::Fuse => OptionKind::Fuse,
            CastingOption::Prototype { .. } => OptionKind::Prototype,
            CastingOption::Dash(_) => OptionKind::Dash,
            CastingOption::Warp(_) => OptionKind::Warp,
            CastingOption::Miracle(_) => OptionKind::Miracle,
            CastingOption::Flashback { .. } => OptionKind::Flashback,
            CastingOption::Replicate(_) => OptionKind::Replicate,
            CastingOption::Madness(_) => OptionKind::Madness,
            CastingOption::Foretell(_) => OptionKind::Foretell,
            CastingOption::Blitz { .. } => OptionKind::Blitz,
            CastingOption::Emerge { .. } => OptionKind::Emerge,
            CastingOption::Bestow(_) => OptionKind::Bestow,
            CastingOption::Disturb(_) => OptionKind::Disturb,
            CastingOption::Retrace => OptionKind::Retrace,
            CastingOption::Bargain => OptionKind::Bargain,
            CastingOption::Gift => OptionKind::Gift,
            CastingOption::Casualty(_) => OptionKind::Casualty,
            CastingOption::Buyback(_) => OptionKind::Buyback,
            CastingOption::Entwine { .. } => OptionKind::Entwine,
            CastingOption::Multikicker(_) => OptionKind::Multikicker,
            CastingOption::Aftermath => OptionKind::Aftermath,
        }
    }

    /// Whether it is paid rather than the mana cost
    /// ([CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)) instead of on top of
    /// it.
    pub fn is_alternative(self) -> bool {
        matches!(
            self,
            CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_)
                | CastingOption::Alternative { .. }
                | CastingOption::Escape { .. }
                | CastingOption::Mutate { .. }
                | CastingOption::Morph(_)
                | CastingOption::Megamorph(_)
                | CastingOption::Disguise(_)
                | CastingOption::Miracle(_)
                | CastingOption::Flashback { .. }
                | CastingOption::Madness(_)
                | CastingOption::Foretell(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bestow(_)
                | CastingOption::Disturb(_)
        )
    }

    /// Whether it is a way printed on a face to cast the card from a graveyard: escape (see
    /// CR 702.138a), flashback (see CR 702.34a), disturb (see CR 702.146a), retrace (see
    /// CR 702.81a) or aftermath (see CR 702.127a). Only a card in its caster's graveyard may
    /// be cast for one, and only for one.
    pub const fn from_graveyard(self) -> bool {
        matches!(
            self,
            CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Aftermath
        )
    }

    /// Its mana cost: all of it, or the mana part of an evoke or alternative cost.
    pub fn cost(self) -> ManaCost {
        match self {
            CastingOption::Kicker { cost, .. }
            | CastingOption::Offspring(cost)
            | CastingOption::Replicate(cost)
            | CastingOption::Impending { cost, .. }
            | CastingOption::Overload { cost, .. }
            | CastingOption::Evoke { cost, .. }
            | CastingOption::Dash(cost)
            | CastingOption::Warp(cost)
            | CastingOption::Alternative { cost, .. }
            | CastingOption::Escape { cost, .. }
            | CastingOption::Mutate { cost, .. }
            | CastingOption::Flashback { cost, .. }
            | CastingOption::Miracle(cost)
            | CastingOption::Madness(cost)
            | CastingOption::Foretell(cost)
            | CastingOption::Blitz { cost, .. }
            | CastingOption::Emerge { cost, .. }
            | CastingOption::Bestow(cost)
            | CastingOption::Disturb(cost)
            | CastingOption::Buyback(cost)
            | CastingOption::Entwine { cost, .. }
            | CastingOption::Multikicker(cost) => cost,
            CastingOption::Morph(_) | CastingOption::Megamorph(_) | CastingOption::Disguise(_) => {
                ManaCost::generic(3)
            }
            // The prototyped face's own mana cost is the spell's: nothing is added to it.
            CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Retrace
            | CastingOption::Bargain
            | CastingOption::Gift
            | CastingOption::Casualty(_)
            | CastingOption::Aftermath => ManaCost::NONE,
        }
    }

    /// The parts of its cost that are not mana.
    pub fn parts(self) -> &'static [CostPart] {
        match self {
            CastingOption::Evoke { parts, .. }
            | CastingOption::Alternative { parts, .. }
            | CastingOption::Escape { parts, .. }
            | CastingOption::Flashback { parts, .. }
            | CastingOption::Blitz { parts, .. }
            | CastingOption::Emerge { parts, .. }
            | CastingOption::Entwine { parts, .. } => parts,
            CastingOption::Retrace => &RETRACE_PARTS,
            CastingOption::Bargain => &BARGAIN_PARTS,
            CastingOption::Casualty(n) => usize::from(n)
                .checked_sub(1)
                .and_then(|i| CASUALTY_PARTS.get(i))
                .map_or(&[], |parts| parts.as_slice()),
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Overload { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Mutate { .. }
            | CastingOption::Morph(_)
            | CastingOption::Megamorph(_)
            | CastingOption::Disguise(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            | CastingOption::Madness(_)
            | CastingOption::Foretell(_)
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Buyback(_)
            | CastingOption::Multikicker(_)
            | CastingOption::Gift
            | CastingOption::Aftermath => &[],
        }
    }

    /// "Prototype [cost] -- [power]/[toughness]" ([`CastingOption::Prototype`]), as the card
    /// store's generated face writes it.
    pub const fn prototype(cost: ManaCost, power: i8, toughness: i8) -> CastingOption {
        CastingOption::Prototype {
            cost,
            power,
            toughness,
        }
    }
}
