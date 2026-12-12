//! Keyword abilities that are a fixed ability of their own: cycling, ninjutsu, crew, equip,
//! offspring, storm, cascade, impending, evoke, dash, warp, escape, miracle, affinity,
//! cumulative upkeep, ward, annihilator, mobilize and encore. Those that put counters on a
//! permanent as it enters, and count them down, are in `counters`, those that trigger as
//! their permanent dies are in `dies`, devour and exploit are in `entry`, evolve, mentor and
//! renown are in `growth`, hideaway is in `hideaway`, and soulbond is in `soulbond`.

mod dies;
pub use dies::{MODULAR_MOST, SOULSHIFT_MOST};
mod graveyard_returns;
pub use graveyard_returns::{
    EMBALMED, ETERNALIZED, GraveyardCopy, RETURN_EXCEPT_MOST, UNEARTH_EXILE_MOST,
};
pub(crate) use graveyard_returns::{REBOUND_TRIGGER, UNEARTH_EXILE_TRIGGER};
mod growth;
pub use growth::RENOWN_MOST;
mod hideaway;
pub use hideaway::HIDEAWAY_MOST;
mod hand_casts;
pub use hand_casts::MADNESS_CAST;
mod craft;
mod permanent_costs;
mod reconfigure;
pub(crate) use permanent_costs::ECHO_TRIGGER;
mod soulbond;
mod special_actions;
pub use special_actions::{SUSPEND_CAST, SUSPEND_MOST, SUSPEND_UPKEEP};

use crate::characteristics::{Keywords, Types};
use crate::continuous::{Duration, Governed, LayerSpec, Modification, RuleChange, SpellCost};
use crate::cost::{CastingKind, Cost, CostAction, CostPart};
use crate::counter::CounterKind;
use crate::definition::CardDef;
use crate::effect::build::{
    TypecyclingSearch, create_attacking_tokens, create_copy_except, delay_with, each_opponent,
    exile, if_then, is_typecycling_type, noncreature, permit_cast, return_to_hand, sacrifice,
    sequence, those, you,
};
use crate::effect::{
    Amount, Attacking, CastTerms, Comparison, Condition, Effect, ExileMatch, Found,
    LibraryPosition, Objects, Players, PutOnto, StackEffect,
};
use crate::filter::Filter;
use crate::ids::{TurnStep, Zone, ZoneSet};
use crate::index::{ExceptIx, SpecIx};
use crate::mana::ManaCost;
use crate::target::{TargetKind, TargetSpec};
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::{Ability, AbilityKind, Behavior, OfKind, Timing};
use crate::effect::build::nonland;
use crate::phrases::creature_you_control;

mod counters;
mod encore;
mod entry;
mod gift;
pub(crate) use counters::{
    CounterKeyword, FADING_UPKEEP, VANISHING_SACRIFICE, VANISHING_UPKEEP, counter_keyword,
};
pub use entry::DEVOUR_MOST;
pub(crate) use entry::devour_of;

pub(crate) static CASCADE: Effect = Effect::Sequence(&[
    Effect::ExileUntil {
        player: Players::You,
        matching: ExileMatch::ManaValueBelow {
            filter: nonland(),
            below: Amount::ManaValue(Objects::This),
        },
        when_found: &Effect::MayCast {
            player: Players::You,
            card: Objects::Those,
            free: true,
            free_below: Some(Amount::ManaValue(Objects::This)),
            copy: false,
            face: crate::CastFace::Up,
            within_x: false,
        },
    },
    Effect::PutIntoLibrary {
        objects: Objects::Those,
        position: LibraryPosition::BottomRandom,
    },
]);

/// The largest N of [`Ability::annihilator`]: no printed card's is above 6.
pub const ANNIHILATOR_MOST: u8 = 15;

/// Annihilator's effects, by N (CR 702.86a): "defending player sacrifices N permanents". A
/// const fn cannot make a static of its argument, so each N has its entry here; the entry at 0
/// is never used.
static ANNIHILATOR: [Effect; ANNIHILATOR_MOST as usize + 1] = {
    let mut effects = [Effect::SacrificeChosen {
        player: Players::DefendingPlayer,
        filter: Filter::Any,
        count: Amount::Fixed(0),
        distinct_types: Types::NONE,
        other: false,
    }; ANNIHILATOR_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= ANNIHILATOR_MOST {
        effects[n as usize] = Effect::SacrificeChosen {
            player: Players::DefendingPlayer,
            filter: Filter::Any,
            count: Amount::Fixed(n),
            distinct_types: Types::NONE,
            other: false,
        };
        n += 1;
    }
    effects
};

/// Equip's target: "target creature you control" (CR 702.6a).
const EQUIP_TARGET: [TargetSpec; 1] = [TargetSpec::one(
    TargetKind::Permanent,
    creature_you_control(),
)];

/// Equip's effect: "Attach this permanent to target creature you control" (CR 702.6a).
const ATTACH_TO_TARGET: Effect = Effect::Attach {
    objects: Objects::This,
    to: Objects::Target(SpecIx::new(0)),
};

/// Crew's effect (CR 702.122a): "This permanent becomes an artifact creature until end of turn."
const BECOME_ARTIFACT_CREATURE: Effect = Effect::Modify {
    objects: Objects::This,
    modifications: &[Modification::AddTypes(ARTIFACT_CREATURE)],
    duration: Duration::EndOfTurn,
};
const ARTIFACT_CREATURE: Types = Types::ARTIFACT.union(Types::CREATURE);

/// Prowess's trigger: "Whenever you cast a noncreature spell" (CR 702.108a).
const PROWESS_TRIGGER: Trigger = Trigger::casts(Players::You, noncreature());

/// Prowess's effect: this creature gets +1/+1 until end of turn (CR 702.108a).
pub(crate) static PROWESS_BONUS: Effect = Effect::Modify {
    objects: Objects::This,
    modifications: &[Modification::ModifyPt(1, 1)],
    duration: Duration::EndOfTurn,
};

/// The delayed triggered ability that [`Effect::Earthbend`] creates (see CR 701.66a): "When
/// that land dies or is put into exile, return it to the battlefield tapped under your
/// control." No face lists it: a game names it with its own number
/// (`vellum_kernel::state::TriggeredAbility::earthbend`), and the rules engine fires it as the
/// land it carries ([`Objects::Carried`]) goes to a graveyard or exile, carrying the card
/// that land became there.
pub static EARTHBEND_RETURN: Ability =
    Ability::triggered(&EARTHBEND_DEPARTURE).effect(&EARTHBEND_RETURN_EFFECT);
/// What [`Effect::Earthbend`] makes of its land (see CR 701.66a): "a 0/0 land creature with
/// haste in addition to its other types", for as long as it stays on the battlefield.
pub const EARTHBEND_BECOMES: &[Modification] = &[
    Modification::AddTypes(Types::CREATURE),
    Modification::AddKeywords(Keywords::HASTE),
    Modification::SetBasePt(&Amount::Fixed(0), &Amount::Fixed(0)),
];
const EARTHBEND_DEPARTURE: Trigger = Trigger::of(
    TriggerEvent::DiesOrExiled,
    Subject::Carried(Filter::Types(Types::LAND)),
)
.next();
static EARTHBEND_RETURN_EFFECT: Effect = Effect::PutOntoBattlefield(&PutOnto {
    objects: Objects::Carried,
    under: Some(Players::You),
    tapped: true,
    linked: false,
    attacking: None,
    counters: None,
});

/// "At the beginning of your upkeep", for [`Ability::cumulative_upkeep`], fading and
/// vanishing.
pub(crate) const YOUR_UPKEEP: Trigger = Trigger::step(TurnStep::Upkeep, Players::You);

/// "Whenever this permanent becomes the target of a spell or ability an opponent controls",
/// for [`Ability::ward`].
static WARD_TRIGGER: Trigger =
    Trigger::BECOMES_TARGET_OF_SPELL_OR_ABILITY.whose(Players::EachOpponent);

/// "Counter that spell or ability unless that player pays [cost]", for [`Ability::ward`].
static WARD_EFFECT: Effect = Effect::OnStack(StackEffect::Ward);

/// "At the beginning of your end step", for [`Ability::impending_countdown`].
const YOUR_END_STEP: Trigger = Trigger::step(TurnStep::End, Players::You);

/// Impending's "if this permanent's impending cost was paid and it has a time counter on
/// it" (CR 702.176a), which its static ability and its triggered one both say.
const IMPENDING: Condition = Condition::All(&[
    Condition::Paid(CastingKind::Impending),
    Condition::Compare(
        Amount::Counters(Objects::This, CounterKind::Time),
        Comparison::AtLeast,
        Amount::Fixed(1),
    ),
]);

/// Ninjutsu's cost apart from its mana (CR 702.49a): "Reveal this card from your hand, Return
/// an unblocked attacking creature you control to its owner's hand".
static NINJUTSU_PARTS: [CostPart; 2] = [
    CostPart::This(CostAction::Reveal),
    CostPart::return_to_hand(Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Unblocked,
        Filter::Attacking,
        Filter::Whose(&Players::You),
    ])),
];

/// Ninjutsu's effect (CR 702.49a): "Put this card onto the battlefield from your hand tapped
/// and attacking", attacking what the returned creature attacked (CR 702.49c).
static NINJUTSU_ENTERS: Effect = Effect::PutOntoBattlefield(&NINJUTSU_ONTO);
const NINJUTSU_ONTO: PutOnto = PutOnto {
    objects: Objects::This,
    under: None,
    tapped: true,
    linked: false,
    attacking: Some(Attacking::WhatCostAttacked),
    counters: None,
};

impl Ability {
    /// Ninjutsu ([CR 702.49a]): "Ninjutsu is an activated ability that functions only while
    /// the card with ninjutsu is in a player's hand. “Ninjutsu [cost]” means “[Cost], Reveal
    /// this card from your hand, Return an unblocked attacking creature you control to its
    /// owner's hand: Put this card onto the battlefield from your hand tapped and attacking.”"
    /// It can be activated whenever its controller could cast an instant, but no creature is
    /// unblocked until blockers are declared.
    ///
    /// [CR 702.49a]: https://yawgatog.com/resources/magic-rules/#R70249a
    pub const fn ninjutsu(mana: ManaCost) -> Ability {
        Ability::activated(Cost::of(mana, &NINJUTSU_PARTS))
            .in_zones(ZoneSet::of(Zone::Hand))
            .effect(&NINJUTSU_ENTERS)
    }

    /// Whether this ability is ninjutsu ([`Ability::ninjutsu`]), whatever its mana.
    pub fn is_ninjutsu(&self) -> bool {
        self.kind() == AbilityKind::Activated
            && self.zones() == ZoneSet::of(Zone::Hand)
            && matches!(self.timing(), Timing::Instant)
            && self.targets().is_empty()
            && self.cost().parts() == NINJUTSU_PARTS.as_slice()
            && matches!(
                self.body(),
                Behavior::Data(Effect::PutOntoBattlefield(onto)) if **onto == NINJUTSU_ONTO
            )
    }

    /// Cycling ([CR 702.29a](https://yawgatog.com/resources/magic-rules/#R70229a)): "Cycling
    /// is an activated ability that functions only while the card with cycling is in a
    /// player's hand. 'Cycling [cost]' means '[Cost], Discard this card: Draw a card.'"
    pub const fn cycling(mana: ManaCost) -> Ability {
        Self::cycling_cost(Cost::of(mana, &[CostPart::DISCARD]))
    }

    /// Cycling with a complete activation cost (CR 702.29a). Include
    /// [`CostPart::DISCARD`] as its final part after any other payments.
    pub const fn cycling_cost(cost: Cost) -> Ability {
        assert!(
            matches!(cost.parts().last(), Some(&CostPart::DISCARD)),
            "cycling costs end with discarding this card"
        );
        Self::cycling_ability(
            cost,
            &Effect::Draw {
                player: Players::You,
                count: Amount::Fixed(1),
            },
        )
    }

    /// "When you cycle this card, [effect]" ([CR 702.29c]): "'When you cycle this card' means
    /// 'When you discard this card to pay an activation cost of a cycling ability.' These
    /// abilities trigger from whatever zone the card winds up in after it's cycled." It works
    /// in the graveyard and in exile, where the discarded card is once it has been cycled, and
    /// its effect reads the X paid in the cycling cost as [`Amount::X`]. It triggers as the
    /// cycling ability is activated, so it resolves before the draw; the two are abilities, not
    /// spells, and each resolves if the other is countered. Shark Typhoon's, Decree of
    /// Justice's and Krosan Tusker's.
    ///
    /// [CR 702.29c]: https://yawgatog.com/resources/magic-rules/#R70229c
    pub const fn when_cycled(effect: &'static Effect) -> Ability {
        Ability::triggered(&Trigger::CYCLED)
            .in_zones(ZoneSet::GRAVEYARD.union(ZoneSet::EXILE))
            .effect(effect)
    }

    /// “[Type]cycling [cost]” ([CR 702.29e]): pay the cost and discard this card to search
    /// for a card of the type named by [`crate::effect::build::typecycling_search`].
    ///
    /// [CR 702.29e]: https://yawgatog.com/resources/magic-rules/#R70229e
    pub const fn typecycling(mana: ManaCost, search: &'static TypecyclingSearch) -> Ability {
        Self::cycling_ability(Cost::of(mana, &[CostPart::DISCARD]), &search.0)
    }

    const fn cycling_ability(cost: Cost, effect: &'static Effect) -> Ability {
        Ability {
            of_kind: OfKind::Cycling,
            ..Ability::activated(cost)
                .in_zones(ZoneSet::of(Zone::Hand))
                .effect(effect)
        }
    }

    /// Whether this ability is cycling, including typecycling ([CR 702.29f]):
    /// "Typecycling abilities are cycling abilities, and typecycling costs are cycling costs."
    ///
    /// [CR 702.29f]: https://yawgatog.com/resources/magic-rules/#R70229f
    pub const fn is_cycling(&self) -> bool {
        let hand = ZoneSet::of(Zone::Hand);
        matches!(self.of_kind, OfKind::Cycling)
            && self.zones().includes(hand)
            && self.zones().without(hand).is_empty()
            && matches!(self.timing(), Timing::Instant)
            && self.targets().is_empty()
            && (matches!(
                self.body(),
                Behavior::Data(Effect::Draw {
                    player: Players::You,
                    count: Amount::Fixed(1),
                })
            ) || self.typecycling_filter().is_some())
    }

    /// The printed type of a typecycling ability that has passed [`Ability::is_cycling`].
    pub const fn typecycling_filter(&self) -> Option<Filter> {
        match self.body() {
            Behavior::Data(Effect::Search {
                player: Players::You,
                filter,
                count: Amount::Fixed(1),
                found: Found::RevealToHand,
            }) if is_typecycling_type(*filter) => Some(*filter),
            Behavior::Data(_) | Behavior::Custom(_) => None,
        }
    }

    /// Crew N (CR 702.122a), an activated ability any time its controller has priority:
    /// "This permanent becomes an artifact creature until end of turn." It keeps its other
    /// types and subtypes
    /// ([CR 205.1b](https://yawgatog.com/resources/magic-rules/#R2051b)): "Some effects state
    /// that an object becomes an 'artifact creature'; these effects also allow the object to
    /// retain all of its prior card types and subtypes."
    pub const fn crew(n: u8) -> Ability {
        Ability::activated(Cost::crew(n)).effect(&BECOME_ARTIFACT_CREATURE)
    }

    /// Equip ([CR 702.6a](https://yawgatog.com/resources/magic-rules/#R7026a)): "Equip is an
    /// activated ability of Equipment cards. 'Equip [cost]' means '[Cost]: Attach this
    /// permanent to target creature you control. Activate only as a sorcery.'"
    pub const fn equip(mana: ManaCost) -> Ability {
        Ability::activated(Cost::mana(mana))
            .targeting(&EQUIP_TARGET)
            .effect(&ATTACH_TO_TARGET)
            .as_a_sorcery()
    }

    /// Offspring's triggered ability
    /// ([CR 702.175a](https://yawgatog.com/resources/magic-rules/#R702175a)): "When this
    /// permanent enters, if its offspring cost was paid, create a token that's a copy of it,
    /// except it's 1/1." The face lists [`CastingOption::Offspring`](crate::CastingOption::Offspring) too, and first among its
    /// copy exceptions ([`crate::Face::excepts`]) the 1/1 one the copy is made with.
    pub const fn offspring() -> Ability {
        const COPY: Effect = create_copy_except(Players::You, Objects::This, ExceptIx::new(0));
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&Condition::Paid(CastingKind::Offspring))
            .effect(&COPY)
    }

    /// Replicate's triggered ability ([CR 702.56a]): "When you cast this spell, if a replicate
    /// cost was paid for it, copy it for each time its replicate cost was paid. If the spell
    /// has any targets, you may choose new targets for any of the copies." The face lists
    /// [`crate::CastingOption::Replicate`] with the replicate cost too.
    ///
    /// [CR 702.56a]: https://yawgatog.com/resources/magic-rules/#R70256a
    pub const fn replicate() -> Ability {
        const COPY: Effect = Effect::CopySpell {
            spells: Objects::This,
            count: Amount::TimesReplicated,
            except: None,
            new_targets: true,
        };
        Ability::triggered(&Trigger::CAST)
            .only_if(&Condition::Compare(
                Amount::TimesReplicated,
                Comparison::AtLeast,
                Amount::Fixed(1),
            ))
            .on_the_stack()
            .effect(&COPY)
    }

    /// Whether this ability is replicate's cast trigger ([`Ability::replicate`]).
    pub const fn is_replicate(&self) -> bool {
        matches!(
            self.body(),
            crate::Behavior::Data(Effect::CopySpell {
                spells: Objects::This,
                count: Amount::TimesReplicated,
                except: None,
                new_targets: true,
            })
        )
    }

    /// Storm ([CR 702.40a]): "Storm is a triggered ability that functions on the stack. 'Storm'
    /// means 'When you cast this spell, copy it for each other spell that was cast before it
    /// this turn. If the spell has any targets, you may choose new targets for any of the
    /// copies.'" The count is read as the ability triggers ([`Amount::SpellsCastBefore`]).
    ///
    /// [CR 702.40a]: https://yawgatog.com/resources/magic-rules/#R70240a
    pub const fn storm() -> Ability {
        const COPY: Effect = Effect::CopySpell {
            spells: Objects::This,
            count: Amount::SpellsCastBefore,
            except: None,
            new_targets: true,
        };
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .effect(&COPY)
    }

    /// Cascade ([CR 702.85a]): "When you cast this spell, exile cards from the top of your
    /// library until you exile a nonland card whose mana value is less than this spell’s
    /// mana value." The eligible spell can be cast for free, then the remaining cards
    /// go on the bottom at random.
    ///
    /// [CR 702.85a]: https://yawgatog.com/resources/magic-rules/#R70285a
    pub const fn cascade() -> Ability {
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .effect(&CASCADE)
    }

    /// Mobilize N ([CR 702.181a]): "Whenever this creature attacks, create N 1/1 red
    /// Warrior creature tokens. Those tokens enter tapped and attacking. Sacrifice them at
    /// the beginning of the next end step."
    ///
    /// Use `Ability::mobilize(&sequence(&Ability::mobilize_steps(n, sacrifice_index, token)))`
    /// so the face's static ability data owns the sequence.
    ///
    /// [CR 702.181a]: https://yawgatog.com/resources/magic-rules/#R702181a
    pub const fn mobilize(effect: &'static Effect) -> Ability {
        Ability::triggered(&Trigger::ATTACKS).effect(effect)
    }

    /// The two instructions of [`Ability::mobilize`]. `sacrifice_index` identifies
    /// [`Ability::mobilize_sacrifice`] on the same face, counting from zero.
    pub const fn mobilize_steps(
        n: u8,
        sacrifice_index: u8,
        token: &'static CardDef,
    ) -> [Effect; 2] {
        [
            create_attacking_tokens(you(), token, n, each_opponent()),
            delay_with(sacrifice_index, those()),
        ]
    }

    /// The delayed ability created by [`Ability::mobilize`], carrying the tokens it made.
    pub const fn mobilize_sacrifice() -> Ability {
        Ability::triggered(&const { Trigger::step(TurnStep::End, Players::EachPlayer).next() })
            .effect(&const { sacrifice(Objects::CarriedYouControl) })
    }

    /// Prowess ([CR 702.108a]): "Prowess is a triggered ability. 'Prowess' means 'Whenever you
    /// cast a noncreature spell, this creature gets +1/+1 until end of turn.'" Each instance
    /// triggers separately ([CR 702.108b]), which a creature with two copies of this ability
    /// gets by listing it twice.
    ///
    /// [CR 702.108a]: https://yawgatog.com/resources/magic-rules/#R702108a
    /// [CR 702.108b]: https://yawgatog.com/resources/magic-rules/#R702108b
    pub const fn prowess() -> Ability {
        Ability::triggered(&PROWESS_TRIGGER).effect(&PROWESS_BONUS)
    }

    /// Impending's static ability (CR 702.176a): "As long as this permanent's impending cost
    /// was paid and it has a time counter on it, it's not a creature". The face lists
    /// [`CastingOption::Impending`](crate::CastingOption::Impending), whose counters the permanent enters with, and
    /// [`Ability::impending_countdown`].
    pub const fn impending() -> Ability {
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(IMPENDING),
            modifications: &[Modification::RemoveTypes(Types::CREATURE)],
        })
    }

    /// Impending's triggered ability (CR 702.176a): "At the beginning of your end step, if
    /// this permanent's impending cost was paid and it has a time counter on it, remove a
    /// time counter from it."
    pub const fn impending_countdown() -> Ability {
        Ability::triggered(&YOUR_END_STEP)
            .only_if(&IMPENDING)
            .effect(&Effect::RemoveCounters {
                objects: Objects::This,
                kind: CounterKind::Time,
                count: Amount::Fixed(1),
            })
    }

    /// Dash's battlefield ability ([CR 702.109a]): "As long as this permanent's dash cost
    /// was paid, it has haste." The face also lists [`crate::CastingOption::Dash`].
    ///
    /// [CR 702.109a]: https://yawgatog.com/resources/magic-rules/#R702109a
    pub const fn dash() -> Ability {
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Paid(CastingKind::Dash)),
            modifications: &[Modification::AddKeywords(Keywords::HASTE)],
        })
    }

    /// The delayed ability that a spell cast for its dash cost creates as it resolves.
    /// The return checks the battlefield as the trigger resolves. A phased-out permanent
    /// "can't affect or be affected by anything else in the game" ([CR 702.26b]).
    ///
    /// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
    pub(crate) const DASH_RETURN: Ability = Ability::triggered(
        &Trigger::step(TurnStep::End, Players::EachPlayer).next(),
    )
    .effect(&if_then(
        Condition::OnBattlefield(Objects::TriggeredOn),
        &return_to_hand(Objects::TriggeredOn),
    ));

    /// The delayed ability of a spell cast for its warp cost ([CR 702.185a]): "exile the
    /// permanent this spell becomes at the beginning of the next end step." The exile
    /// instruction supplies the cards their owners may cast once the turn ends.
    ///
    /// [CR 702.185a]: https://yawgatog.com/resources/magic-rules/#R702185a
    pub const fn warp() -> Ability {
        const END_STEP: Trigger = Trigger::step(TurnStep::End, Players::EachPlayer).next();
        const EXILE_AND_PERMIT: Effect = sequence(&[
            exile(Objects::TriggeredOn),
            permit_cast(
                Players::OwnerOf(Objects::Those),
                Objects::Those,
                Duration::Indefinite,
                CastTerms::PLAIN.from_later_turns(),
            ),
        ]);
        const EXILE_IF_PRESENT: Effect = if_then(
            Condition::OnBattlefield(Objects::TriggeredOn),
            &EXILE_AND_PERMIT,
        );
        Ability::triggered(&END_STEP).effect(&EXILE_IF_PRESENT)
    }

    /// The escape keyword ability ([CR 702.138a]): "You may cast this card from your
    /// graveyard by paying [cost] rather than paying its mana cost." The face supplies
    /// the cost in [`crate::CastingOption::Escape`].
    ///
    /// [CR 702.138a]: https://yawgatog.com/resources/magic-rules/#R702138a
    pub const fn escape() -> Ability {
        Ability {
            of_kind: OfKind::Escape,
            zones: ZoneSet::of(Zone::Graveyard),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Miracle's triggered ability ([CR 702.94a]): "When you reveal this card this way, you
    /// may cast it by paying [cost] rather than its mana cost." It works from the hand, and
    /// the draw that reveals the card makes it trigger. The face lists the cost in
    /// [`crate::CastingOption::Miracle`], which is the only way the cast this ability offers
    /// may be paid for. The card must still be the object that was revealed: one that left the
    /// hand and came back is a new object (see CR 400.7).
    ///
    /// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
    pub const fn miracle() -> Ability {
        const CAST_IT: Effect = Effect::MayCast {
            player: Players::You,
            card: Objects::This,
            free: false,
            free_below: None,
            copy: false,
            face: crate::CastFace::Up,
            within_x: false,
        };
        Ability::triggered(&Trigger::MIRACLE)
            .in_zones(ZoneSet::of(Zone::Hand))
            .effect(&CAST_IT)
    }

    /// Whether this ability is miracle's triggered ability ([`Ability::miracle`]).
    pub const fn is_miracle(&self) -> bool {
        matches!(self.trigger(), Some(trigger) if matches!(trigger.event, crate::TriggerEvent::Miracle))
    }

    /// Affinity for [quality] ([CR 702.41a]): "Affinity is a static ability that functions
    /// while the spell with affinity is on the stack. “Affinity for [text]” means “This spell
    /// costs {1} less to cast for each [text] you control.”" `rule` says it
    /// ([`RuleChange::costs_less_for_each`] of the permanents you control the quality accepts),
    /// as [`crate::AFFINITY_FOR_ARTIFACTS`] does. Frogmite, Thoughtcast and Thought Monitor
    /// have affinity for artifacts.
    ///
    /// # Panics
    ///
    /// As the definition compiles, if `rule` is not a reduction for each permanent its
    /// caster controls that a filter accepts.
    ///
    /// [CR 702.41a]: https://yawgatog.com/resources/magic-rules/#R70241a
    pub const fn affinity(rule: &'static RuleChange) -> Ability {
        assert!(
            Self::affinity_quality(rule).is_some(),
            "affinity reduces a spell's cost for each permanent its caster controls"
        );
        Ability {
            of_kind: OfKind::Affinity,
            ..Ability::rule_change(rule).on_the_stack()
        }
    }

    /// Whether this ability is affinity ([`Ability::affinity`]).
    pub const fn is_affinity(&self) -> bool {
        matches!(self.of_kind, OfKind::Affinity)
    }

    /// What an affinity's permanents are, "artifacts" of "Affinity for artifacts": the filter
    /// of the permanents its rule counts, without "you control".
    pub const fn affinity_quality(rule: &RuleChange) -> Option<&'static Filter> {
        if let Governed::SpellCosts {
            spells: Filter::Any,
            change:
                SpellCost::LessBy(Amount::Count(Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::All([quality, Filter::Whose(Players::You)]),
                })),
        } = rule.what
            && matches!(rule.players, Players::You)
        {
            Some(quality)
        } else {
            None
        }
    }

    /// Whether this ability is the face's escape keyword.
    pub const fn is_escape(&self) -> bool {
        matches!(self.of_kind, OfKind::Escape)
    }

    /// Cumulative upkeep ([CR 702.24a]): "Cumulative upkeep is a triggered ability that
    /// imposes an increasing cost on a permanent. “Cumulative upkeep [cost]” means “At the
    /// beginning of your upkeep, if this permanent is on the battlefield, put an age counter
    /// on this permanent. Then you may pay [cost] for each age counter on it. If you don't,
    /// sacrifice it.”" The ability holds the cost for one age counter, which its effect
    /// ([`Effect::CumulativeUpkeep`]) multiplies as it resolves: mana (Mystic Remora's
    /// "Cumulative upkeep {1}") or life (Glacial Chasm's "Cumulative upkeep—Pay 2 life.").
    ///
    /// [CR 702.24a]: https://yawgatog.com/resources/magic-rules/#R70224a
    pub const fn cumulative_upkeep(cost: Cost) -> Ability {
        Ability {
            cost,
            ..Ability::triggered(&YOUR_UPKEEP).effect(&Effect::CumulativeUpkeep)
        }
    }

    /// Whether this ability is cumulative upkeep ([`Ability::cumulative_upkeep`]), whatever
    /// its cost.
    pub const fn is_cumulative_upkeep(&self) -> bool {
        matches!(self.body(), Behavior::Data(Effect::CumulativeUpkeep))
    }

    /// Ward ([CR 702.21a]): "Ward is a triggered ability. Ward [cost] means “Whenever this
    /// permanent becomes the target of a spell or ability an opponent controls, counter that
    /// spell or ability unless that player pays [cost].”" The ability holds the cost, which its
    /// effect ([`StackEffect::Ward`]) reads as it resolves: mana (Kappa Cannoneer's "Ward
    /// {4}"), life (Sire of Seven Deaths' "Ward—Pay 7 life."), the discard of a card, the
    /// sacrifice of one or more permanents, or mana and life together. The definition check
    /// refuses any other cost ([`crate::check::Malformed::WardCost`]).
    ///
    /// [CR 702.21a]: https://yawgatog.com/resources/magic-rules/#R70221a
    pub const fn ward(cost: Cost) -> Ability {
        Ability {
            cost,
            ..Ability::triggered(&WARD_TRIGGER).effect(&WARD_EFFECT)
        }
    }

    /// The cost of this ability if it is ward ([`Ability::ward`]).
    pub const fn ward_cost(&self) -> Option<Cost> {
        if matches!(
            self.body(),
            Behavior::Data(Effect::OnStack(StackEffect::Ward))
        ) {
            Some(self.cost)
        } else {
            None
        }
    }

    /// Annihilator N ([CR 702.86a]): "Annihilator is a triggered ability. “Annihilator N”
    /// means “Whenever this creature attacks, defending player sacrifices N permanents.”"
    /// Each instance triggers separately ([CR 702.86b]), which a creature with two gets by
    /// listing it twice. N runs from 1 to [`ANNIHILATOR_MOST`]; a larger N fails to build.
    ///
    /// [CR 702.86a]: https://yawgatog.com/resources/magic-rules/#R70286a
    /// [CR 702.86b]: https://yawgatog.com/resources/magic-rules/#R70286b
    pub const fn annihilator(n: u8) -> Ability {
        assert!(
            n >= 1 && n <= ANNIHILATOR_MOST,
            "annihilator runs from 1 to 15"
        );
        Ability::triggered(&Trigger::ATTACKS).effect(&ANNIHILATOR[n as usize])
    }

    /// The N of an annihilator ability ([`Ability::annihilator`]), or `None` for any other.
    pub const fn annihilator_count(&self) -> Option<u8> {
        match (self.body(), self.trigger()) {
            (
                Behavior::Data(Effect::SacrificeChosen {
                    player: Players::DefendingPlayer,
                    filter: Filter::Any,
                    count: Amount::Fixed(n),
                    distinct_types: Types::NONE,
                    other: false,
                }),
                Some(Trigger {
                    event: crate::TriggerEvent::Attacks,
                    subject: crate::Subject::This,
                    ..
                }),
            ) => Some(*n),
            _ => None,
        }
    }

    /// Toxic N ([CR 702.164a]): "Toxic is a static ability. It is written “toxic N,” where N is
    /// a number." Combat damage its creature deals to a player also gives that player N poison
    /// counters ([CR 702.164c]), and a creature with several adds their N together
    /// ([CR 702.164b]), which the rules read with [`Ability::toxic_value`]. Venerated Rotpriest
    /// and Bloated Contaminator have toxic 1, Ixhel, Scion of Atraxa toxic 2; Phyresis Roach's
    /// "gains toxic 1" grants the same ability.
    ///
    /// # Panics
    ///
    /// As the definition compiles, if `n` is 0.
    ///
    /// [CR 702.164a]: https://yawgatog.com/resources/magic-rules/#R702164a
    /// [CR 702.164b]: https://yawgatog.com/resources/magic-rules/#R702164b
    /// [CR 702.164c]: https://yawgatog.com/resources/magic-rules/#R702164c
    pub const fn toxic(n: u8) -> Ability {
        assert!(n >= 1, "toxic N has an N of at least 1");
        Ability {
            of_kind: OfKind::Toxic(n),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The N of a toxic ability ([`Ability::toxic`]), or `None` for any other.
    pub const fn toxic_value(&self) -> Option<u8> {
        if let OfKind::Toxic(n) = self.of_kind {
            Some(n)
        } else {
            None
        }
    }

    /// Split second ([CR 702.61a]): "Split second is a static ability that functions only
    /// while the spell with split second is on the stack. “Split second” means “As long as
    /// this spell is on the stack, players can't cast other spells or activate abilities that
    /// aren't mana abilities.”" Krosan Grip, Sudden Shock and Trickbind have it. It works
    /// only on the stack, so a permanent that was a split-second spell locks nothing, and the
    /// rules find it on a spell with [`Ability::is_split_second`].
    ///
    /// [CR 702.61a]: https://yawgatog.com/resources/magic-rules/#R70261a
    pub const fn split_second() -> Ability {
        Ability {
            of_kind: OfKind::SplitSecond,
            zones: ZoneSet::STACK,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Whether this is split second ([`Ability::split_second`]).
    pub const fn is_split_second(&self) -> bool {
        matches!(self.of_kind, OfKind::SplitSecond)
    }

    /// Evoke's triggered ability
    /// ([CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a)): "When this
    /// permanent enters, if its evoke cost was paid, its controller sacrifices it." The face
    /// lists [`CastingOption::Evoke`](crate::CastingOption::Evoke) too.
    pub const fn evoke() -> Ability {
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&Condition::Paid(CastingKind::Evoke))
            .effect(&Effect::Sacrifice(Objects::This))
    }
}
