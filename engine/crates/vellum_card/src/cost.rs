//! Costs: what activating an ability takes, and the alternative and additional costs a spell
//! may be cast with.

use crate::characteristics::Types;
use crate::counter::CounterKind;
use crate::filter::Filter;
use crate::ids::Zone;
use crate::mana::ManaCost;

mod casting;
pub use casting::{
    BARGAIN_PARTS, CASUALTY_PARTS, CastingKind, CastingKinds, CastingOption, Castings,
    ESCAPE_EXILES, OptionKind, OptionTrigger, RETRACE_PARTS,
};

/// A cost ([CR 118.1](https://yawgatog.com/resources/magic-rules/#R1181)): "A cost is an
/// action or payment necessary to take another action or to stop another action from taking
/// place." Mana, and the parts that are paid some other way, in the order the card prints
/// them. An activation cost is one
/// ([CR 602.1a](https://yawgatog.com/resources/magic-rules/#R6021a)): "The activation cost
/// is everything before the colon (:)."
///
/// An ability holds its cost, and the engine reads every ability of a face for each decision
/// it builds. So the parts lie behind a reference, and a cost keeps which kinds of part it
/// has, found as it is built: most costs have none, and what the engine asks of every cost
/// (does it tap its source?) is then one bit, with no part read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cost {
    pub mana: ManaCost,
    parts: &'static [CostPart],
    /// A bit of [`kinds`] for each kind of part among `parts`.
    kinds: u8,
}

/// The kinds of part a [`Cost`] says it has.
mod kinds {
    pub(super) const TAP: u8 = 1 << 0;
    pub(super) const SACRIFICE: u8 = 1 << 1;
    pub(super) const DISCARD: u8 = 1 << 2;
    /// Another thing done to the object the cost is on.
    pub(super) const THIS: u8 = 1 << 3;
    pub(super) const LOYALTY: u8 = 1 << 4;
    pub(super) const CHOSEN: u8 = 1 << 5;
    /// A payment of life or player counters, or a choice of costs.
    pub(super) const OTHER: u8 = 1 << 6;
    /// Discarding the whole hand.
    pub(super) const HAND: u8 = 1 << 7;
}

/// One part of a cost that is not mana: what is done, and to what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CostPart {
    /// Done to the object the cost is on: "{T}", "Sacrifice this artifact", "Discard this
    /// card", "Remove a story counter from this artifact".
    This(CostAction),
    /// Done to objects the player paying chooses: "Sacrifice a creature", "Exile six cards
    /// from your graveyard", crew's "Tap any number of other untapped creatures you control
    /// with total power N or greater".
    Chosen(CostAction, Chosen),
    /// A loyalty ability's cost: loyalty counters to put on (positive) or remove (negative)
    /// ([CR 606.4](https://yawgatog.com/resources/magic-rules/#R6064)): "The cost to activate
    /// a loyalty ability of a permanent is to put on or remove from that permanent a certain
    /// number of loyalty counters". `Loyalty(0)` is a loyalty ability's cost too.
    Loyalty(i8),
    /// "Pay N life" ([CR 119.4](https://yawgatog.com/resources/magic-rules/#R1194)): "If a
    /// player pays life, the payment is subtracted from their life total".
    Life(u8),
    /// One of these costs, as its payer chooses: "reveal an Elemental card from your hand or
    /// pay {3}", or to forage
    /// ([CR 701.61a](https://yawgatog.com/resources/magic-rules/#R70161a)): "To forage means
    /// 'Exile three cards from your graveyard or sacrifice a Food.'"
    OneOf(&'static [Cost]),
    /// "Discard your hand": every card in the hand of the player paying, each moved as
    /// discarding moves a card ([CR 701.9a](https://yawgatog.com/resources/magic-rules/#R7019a)):
    /// "To discard a card, move it from its owner's hand to that player's graveyard." No card
    /// is chosen, and an empty hand pays it.
    DiscardHand,
    /// Pay by removing this many counters of the given kind from the payer.
    PayCounters(CounterKind, u8),
    /// Craft's materials ([CR 702.167a]): "Exile [materials] from among permanents you control
    /// and/or cards in your graveyard". The objects are chosen from both zones together
    /// ([`Chosen::materials`]), and each one exiled is linked to the object the cost is on, as
    /// that object is (see [CR 702.167c]): "An ability of a permanent may refer to the exiled
    /// cards used to craft it." Tithing Blade's "Craft with creature", Altar of the Wretched's
    /// "Craft with one or more creatures" and Jade Seedstones' "Craft with three creatures".
    ///
    /// [CR 702.167a]: https://yawgatog.com/resources/magic-rules/#R702167a
    /// [CR 702.167c]: https://yawgatog.com/resources/magic-rules/#R702167c
    Materials(Chosen),
}

/// What paying a cost part does to an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CostAction {
    /// [CR 701.26a](https://yawgatog.com/resources/magic-rules/#R70126a): "To tap a
    /// permanent, turn it sideways from an upright position. Only untapped permanents can be
    /// tapped." Of the object the cost is on, the tap symbol
    /// ([CR 107.5](https://yawgatog.com/resources/magic-rules/#R1075)): "The tap symbol in an
    /// activation cost means 'Tap this permanent.'"
    Tap,
    /// [CR 701.21a](https://yawgatog.com/resources/magic-rules/#R70121a): "To sacrifice a
    /// permanent, its controller moves it from the battlefield directly to its owner's
    /// graveyard."
    Sacrifice,
    /// [CR 701.9a](https://yawgatog.com/resources/magic-rules/#R7019a): "To discard a card,
    /// move it from its owner's hand to that player's graveyard." Only a card in a hand can
    /// be discarded, so an ability that discards the card it is on is activated from its
    /// owner's hand, as cycling is.
    Discard,
    /// [CR 701.13a](https://yawgatog.com/resources/magic-rules/#R70113a): "To exile an
    /// object, move it to the exile zone from wherever it is."
    Exile,
    /// [CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a): "To reveal a card,
    /// show that card to all players for a brief time."
    Reveal,
    /// "Remove a [kind] counter from" it.
    RemoveCounter(CounterKind),
    /// Return a permanent to its owner's hand.
    ReturnToHand,
    /// "Remove N [kind] counters from" it, for N of 2 or more ([`CostAction::RemoveCounter`]
    /// is the one-counter form). It can be paid only if the object has N counters of the kind
    /// ([CR 118.3]): "A player can't pay a cost without having the necessary resources to pay
    /// it fully." Experiment One's "Remove two +1/+1 counters from this creature", Mindless
    /// Automaton's and Golem Foundry's "Remove three charge counters from this artifact".
    ///
    /// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
    RemoveCounters(CounterKind, u8),
    /// "Put N [kind] counters on" it: every counter on the one object chosen, as blight's
    /// ([CR 701.68a](https://yawgatog.com/resources/magic-rules/#R70168a)): "To “blight N”
    /// means to put N -1/-1 counters on a creature you control." Also "Put a +1/+1 counter on a
    /// creature you control" as a cost, as Blighted Blackthorn's and Bogslither's Embrace's
    /// blight and the +1/+1 cost of Ral's Reinforcements.
    PutCounters(CounterKind, u8),
}

/// The objects a cost part is paid with, which the player paying chooses as they pay
/// ([CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h)): "The player pays the
/// total cost."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chosen {
    /// Where they are: permanents the player controls for the battlefield, and for a hand
    /// or a graveyard the cards in the player's own.
    pub zone: Zone,
    /// Which of the objects there may pay.
    pub filter: Filter,
    /// "Another", "other": never the object the cost is on.
    pub other: bool,
    /// How many.
    pub measure: Measure,
}

/// How many objects pay a cost part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Measure {
    /// This many.
    Count(u8),
    /// Any number with at least this much total power, as crew's
    /// ([CR 702.122a](https://yawgatog.com/resources/magic-rules/#R702122a)): "'Crew N' means
    /// 'Tap any number of other untapped creatures you control with total power N or
    /// greater: This permanent becomes an artifact creature until end of turn.'"
    TotalPower(u8),
    /// Any number up to this, each rather than one generic mana of the cost, as a
    /// waterbend cost's
    /// ([CR 701.67a](https://yawgatog.com/resources/magic-rules/#R70167a)): "'Waterbend
    /// [cost]' means 'Pay [cost]. For each generic mana in that cost, you may tap an untapped
    /// artifact or creature you control rather than pay that mana.'" Only that much may be
    /// paid by tapping ([CR 701.67b](https://yawgatog.com/resources/magic-rules/#R70167b)):
    /// "the alternate method to pay for mana described in rule 701.67a may be used only to
    /// pay for the amount of generic mana in the waterbend cost".
    ForGeneric(u8),
    /// Any number, each rather than one mana of the total cost: one generic mana, or one
    /// colored mana of a color the object has, as convoke's
    /// ([CR 702.51a](https://yawgatog.com/resources/magic-rules/#R70251a)): "For each colored
    /// mana in this spell's total cost, you may tap an untapped creature of that color you
    /// control rather than pay that mana. For each generic mana in this spell's total cost,
    /// you may tap an untapped creature you control rather than pay that mana." An object
    /// never pays a colorless symbol ({C}) this way.
    ForMana,
    /// Any number with at least this many card types among them, as Nethergoyf's escape
    /// cost: "Exile any number of other cards from your graveyard with four or more card
    /// types among them." A card of two types counts for both
    /// (see [CR 205.2b](https://yawgatog.com/resources/magic-rules/#R2052b)).
    CardTypes(u8),
    /// This many or more, as Altar of the Wretched's craft materials "one or more creatures".
    AtLeast(u8),
}

impl Chosen {
    /// Craft's materials ([`CostPart::Materials`]): `measure` of the objects `filter` accepts
    /// among the permanents the player controls and the cards in their graveyard, never the
    /// object the cost is on. Materials named by a card type or subtype alone may be either
    /// (see [CR 702.167b](https://yawgatog.com/resources/magic-rules/#R702167b)): "If an object
    /// in the [materials] of a craft ability is described using only a card type or subtype without the word
    /// “card,” it refers to either a permanent on the battlefield that is that type or subtype
    /// or a card in a graveyard that is that type or subtype." `zone` is the graveyard, whose
    /// cards are offered first; the part says the battlefield too.
    pub const fn materials(filter: Filter, measure: Measure) -> Chosen {
        Chosen {
            zone: Zone::Graveyard,
            filter,
            other: true,
            measure,
        }
    }
}

impl CostPart {
    /// Whether paying this part moves a chosen permanent off the battlefield.
    pub const fn moves_permanent(&self) -> bool {
        matches!(
            self,
            Self::Chosen(CostAction::Sacrifice | CostAction::ReturnToHand, _)
        )
    }

    /// The action and the objects of a part that a permanent's controller may pay as it would
    /// enter ([`crate::Rewrite::EntersUnless`]): a number of cards discarded from their hand,
    /// or of permanents they control sacrificed. `None` for any other part.
    pub const fn paid_to_enter(&self) -> Option<(CostAction, &Chosen)> {
        match self {
            Self::Chosen(
                action @ CostAction::Discard,
                chosen @ Chosen {
                    zone: Zone::Hand,
                    measure: Measure::Count(1..),
                    ..
                },
            )
            | Self::Chosen(
                action @ CostAction::Sacrifice,
                chosen @ Chosen {
                    zone: Zone::Battlefield,
                    measure: Measure::Count(1..),
                    ..
                },
            ) => Some((*action, chosen)),
            Self::This(_)
            | Self::Chosen(..)
            | Self::Loyalty(_)
            | Self::Life(_)
            | Self::OneOf(_)
            | Self::DiscardHand
            | Self::PayCounters(..)
            | Self::Materials(_) => None,
        }
    }

    /// "{T}" (CR 107.5).
    pub const TAP: CostPart = CostPart::This(CostAction::Tap);
    /// "Sacrifice this permanent".
    pub const SACRIFICE: CostPart = CostPart::This(CostAction::Sacrifice);
    /// "Discard this card".
    pub const DISCARD: CostPart = CostPart::This(CostAction::Discard);

    /// "Remove a [kind] counter from this permanent".
    pub const fn remove(kind: CounterKind) -> CostPart {
        CostPart::This(CostAction::RemoveCounter(kind))
    }

    /// "Remove `n` [kind] counters from this permanent", for `n` of 2 or more.
    pub const fn remove_n(kind: CounterKind, n: u8) -> CostPart {
        assert!(n >= 2, "one counter is CostPart::remove");
        CostPart::This(CostAction::RemoveCounters(kind, n))
    }

    /// Station's cost ([CR 702.184a]): "Tap another untapped creature you control".
    ///
    /// [CR 702.184a]: https://yawgatog.com/resources/magic-rules/#R702184a
    pub const fn station() -> CostPart {
        CostPart::Chosen(
            CostAction::Tap,
            Chosen {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
                other: true,
                measure: Measure::Count(1),
            },
        )
    }

    /// Crew's cost (CR 702.122a): "Tap any number of other untapped creatures you control
    /// with total power N or greater".
    pub const fn crew(n: u8) -> CostPart {
        CostPart::Chosen(
            CostAction::Tap,
            Chosen {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
                other: true,
                measure: Measure::TotalPower(n),
            },
        )
    }

    /// The part of "Waterbend [cost]" paid by tapping (CR 701.67a), for a cost with `n`
    /// generic mana: "For each generic mana in that cost, you may tap an untapped artifact
    /// or creature you control rather than pay that mana."
    pub const fn waterbend(n: u8) -> CostPart {
        CostPart::Chosen(
            CostAction::Tap,
            Chosen {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::ARTIFACT.union(Types::CREATURE)),
                other: false,
                measure: Measure::ForGeneric(n),
            },
        )
    }

    /// "Exile N [filter] cards from your [zone]".
    pub const fn exile(count: u8, zone: Zone, filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone,
                filter,
                other: false,
                measure: Measure::Count(count),
            },
        )
    }

    /// "Exile N other [filter] cards from your [zone]".
    pub const fn exile_other(count: u8, zone: Zone, filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone,
                filter,
                other: true,
                measure: Measure::Count(count),
            },
        )
    }

    /// "Exile any number of other [filter] cards from your [zone] with N or more card types
    /// among them".
    pub const fn exile_other_with_card_types(types: u8, zone: Zone, filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone,
                filter,
                other: true,
                measure: Measure::CardTypes(types),
            },
        )
    }

    /// "Sacrifice a [filter]".
    pub const fn sacrifice(filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: Zone::Battlefield,
                filter,
                other: false,
                measure: Measure::Count(1),
            },
        )
    }

    /// "Sacrifice N [filter]s", sacrificed together as the cost is paid, as Dread Return's
    /// flashback cost "Sacrifice three creatures". [`CostPart::sacrifice`] is one.
    pub const fn sacrifice_n(filter: Filter, n: u8) -> CostPart {
        CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: Zone::Battlefield,
                filter,
                other: false,
                measure: Measure::Count(n),
            },
        )
    }

    /// "Return a [filter] you control to its owner's hand".
    pub const fn return_to_hand(filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::ReturnToHand,
            Chosen {
                zone: Zone::Battlefield,
                filter,
                other: false,
                measure: Measure::Count(1),
            },
        )
    }

    /// "Sacrifice another [filter]".
    pub const fn sacrifice_another(filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: Zone::Battlefield,
                filter,
                other: true,
                measure: Measure::Count(1),
            },
        )
    }

    /// "Discard a [filter] card".
    pub const fn discard(filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Discard,
            Chosen {
                zone: Zone::Hand,
                filter,
                other: false,
                measure: Measure::Count(1),
            },
        )
    }

    /// "Blight N" (CR 701.68a): N -1/-1 counters on one creature the payer controls, which
    /// need not survive them.
    pub const fn blight(n: u8) -> CostPart {
        CostPart::Chosen(
            CostAction::PutCounters(CounterKind::MinusOne, n),
            Chosen {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
                other: false,
                measure: Measure::Count(1),
            },
        )
    }

    /// The costs a [`CostPart::OneOf`] chooses among, or none for any other part.
    pub const fn alternatives(&self) -> &'static [Cost] {
        match self {
            Self::OneOf(costs) => costs,
            Self::This(_)
            | Self::Chosen(..)
            | Self::Loyalty(_)
            | Self::Life(_)
            | Self::DiscardHand
            | Self::PayCounters(..)
            | Self::Materials(_) => &[],
        }
    }

    /// "Reveal a [filter] card from your hand".
    pub const fn reveal(filter: Filter) -> CostPart {
        CostPart::Chosen(
            CostAction::Reveal,
            Chosen {
                zone: Zone::Hand,
                filter,
                other: false,
                measure: Measure::Count(1),
            },
        )
    }
}

/// [`CostPart::Loyalty`] for every loyalty cost, by its value as a byte, and
/// [`CostPart::crew`] for every N. A cost holds its parts by reference, and a `const fn`
/// cannot make a reference to a value it builds from an argument, so [`Cost::loyalty`] and
/// [`Cost::crew`] point here instead.
static LOYALTY: [[CostPart; 1]; 256] = {
    let mut table = [[CostPart::Loyalty(0)]; 256];
    let mut n = 0u8;
    loop {
        table[n as usize] = [CostPart::Loyalty(i8::from_ne_bytes([n]))];
        if n == u8::MAX {
            break;
        }
        n += 1;
    }
    table
};
static STATION: [CostPart; 1] = [CostPart::station()];
static CREW: [[CostPart; 1]; 256] = {
    let mut table = [[CostPart::crew(0)]; 256];
    let mut n = 0u8;
    loop {
        table[n as usize] = [CostPart::crew(n)];
        if n == u8::MAX {
            break;
        }
        n += 1;
    }
    table
};
static BLIGHT: [[CostPart; 1]; 256] = {
    let mut table = [[CostPart::blight(0)]; 256];
    let mut n = 0u8;
    loop {
        table[n as usize] = [CostPart::blight(n)];
        if n == u8::MAX {
            break;
        }
        n += 1;
    }
    table
};

impl Cost {
    pub const NONE: Cost = Cost::of(ManaCost::NONE, &[]);
    pub const TAP: Cost = Cost::of_parts(&[CostPart::TAP]);

    /// A cost of mana only.
    pub const fn mana(mana: ManaCost) -> Cost {
        Cost::of(mana, &[])
    }

    /// A cost of no mana and one part.
    pub const fn part(part: &'static CostPart) -> Cost {
        Cost::of_parts(std::slice::from_ref(part))
    }

    /// A cost of no mana: these parts, in the order printed.
    pub const fn of_parts(parts: &'static [CostPart]) -> Cost {
        Cost::of(ManaCost::NONE, parts)
    }

    /// Mana and parts, in the order printed.
    pub const fn of(mana: ManaCost, parts: &'static [CostPart]) -> Cost {
        let mut kinds = 0;
        let mut i = 0;
        while i < parts.len() {
            kinds |= match parts[i] {
                CostPart::This(CostAction::Tap) => kinds::TAP,
                CostPart::This(CostAction::Sacrifice) => kinds::SACRIFICE,
                CostPart::This(CostAction::Discard) => kinds::DISCARD,
                CostPart::This(_) => kinds::THIS,
                CostPart::Loyalty(_) => kinds::LOYALTY,
                CostPart::Chosen(..) | CostPart::Materials(_) => kinds::CHOSEN,
                CostPart::Life(_) | CostPart::PayCounters(..) | CostPart::OneOf(_) => kinds::OTHER,
                CostPart::DiscardHand => kinds::HAND,
            };
            i += 1;
        }
        Cost { mana, parts, kinds }
    }

    /// A loyalty ability's cost.
    pub const fn loyalty(n: i8) -> Cost {
        Cost::of_parts(&LOYALTY[n.to_ne_bytes()[0] as usize])
    }

    /// Crew N's cost (CR 702.122a).
    pub const fn crew(n: u8) -> Cost {
        Cost::of_parts(&CREW[n as usize])
    }

    /// Blight N's cost (CR 701.68a), as "blight 2 or pay {1}" has it among its alternatives.
    pub const fn blight(n: u8) -> Cost {
        Cost::of_parts(&BLIGHT[n as usize])
    }

    /// Saddle N's cost ([CR 702.171a]): "Tap any number of other untapped creatures you
    /// control with total power N or greater", crew's, whose ability says which it is
    /// ([`crate::Ability::saddle`]).
    ///
    /// [CR 702.171a]: https://yawgatog.com/resources/magic-rules/#R702171a
    pub const fn saddle(n: u8) -> Cost {
        Cost::of_parts(&CREW[n as usize])
    }

    /// Station's cost (CR 702.184a).
    pub const fn station() -> Cost {
        Cost::of_parts(&STATION)
    }

    /// Its parts that are not mana, in the order printed.
    #[inline]
    pub const fn parts(&self) -> &'static [CostPart] {
        self.parts
    }

    /// Whether paying it does `action` to the object it is on.
    #[inline]
    pub fn does(&self, action: CostAction) -> bool {
        match action {
            CostAction::Tap => self.kinds & kinds::TAP != 0,
            CostAction::Sacrifice => self.kinds & kinds::SACRIFICE != 0,
            CostAction::Discard => self.kinds & kinds::DISCARD != 0,
            CostAction::Exile
            | CostAction::Reveal
            | CostAction::RemoveCounter(_)
            | CostAction::RemoveCounters(..)
            | CostAction::PutCounters(..)
            | CostAction::ReturnToHand => {
                self.kinds & kinds::THIS != 0
                    && self
                        .parts
                        .iter()
                        .any(|part| matches!(part, CostPart::This(done) if *done == action))
            }
        }
    }

    /// Whether it is a loyalty ability's cost
    /// ([CR 606.1](https://yawgatog.com/resources/magic-rules/#R6061)).
    #[inline]
    pub const fn is_loyalty(&self) -> bool {
        self.kinds & kinds::LOYALTY != 0
    }

    /// Whether it has a part paid with objects its player chooses ([`CostPart::Chosen`]).
    #[inline]
    pub const fn chooses(&self) -> bool {
        self.kinds & kinds::CHOSEN != 0
    }

    /// The chosen permanent or permanents a sacrifice part takes.
    pub fn chosen_sacrifice(&self) -> Option<&'static Chosen> {
        if !self.chooses() {
            return None;
        }
        self.parts.iter().find_map(|part| {
            if let CostPart::Chosen(CostAction::Sacrifice, chosen) = part {
                Some(chosen)
            } else {
                None
            }
        })
    }

    /// Whether it has a payment of life, player counters or a choice of costs ([`CostPart::Life`],
    /// [`CostPart::OneOf`]): most costs have neither, so a caller may skip looking at the parts.
    #[inline]
    pub const fn pays_player_resources_or_chooses(&self) -> bool {
        self.kinds & kinds::OTHER != 0
    }

    /// Whether paying it discards the hand of the player paying ([`CostPart::DiscardHand`]).
    #[inline]
    pub const fn discards_hand(&self) -> bool {
        self.kinds & kinds::HAND != 0
    }

    /// The loyalty counters it puts on or removes, if it is a loyalty ability's (CR 606.4).
    #[inline]
    pub fn loyalty_change(&self) -> Option<i8> {
        if !self.is_loyalty() {
            return None;
        }
        self.parts.iter().find_map(|part| match part {
            CostPart::Loyalty(n) => Some(*n),
            CostPart::This(_)
            | CostPart::Chosen(..)
            | CostPart::Life(_)
            | CostPart::PayCounters(..)
            | CostPart::OneOf(_)
            | CostPart::DiscardHand
            | CostPart::Materials(_) => None,
        })
    }

    /// The kind and number of the counters it removes from the object it is on, if it
    /// removes any.
    #[inline]
    pub fn removes(&self) -> Option<(CounterKind, u8)> {
        if self.kinds & kinds::THIS == 0 {
            return None;
        }
        self.parts.iter().find_map(|part| match part {
            CostPart::This(CostAction::RemoveCounter(kind)) => Some((*kind, 1)),
            CostPart::This(CostAction::RemoveCounters(kind, n)) => Some((*kind, *n)),
            CostPart::This(_)
            | CostPart::Chosen(..)
            | CostPart::Loyalty(_)
            | CostPart::Life(_)
            | CostPart::PayCounters(..)
            | CostPart::OneOf(_)
            | CostPart::DiscardHand
            | CostPart::Materials(_) => None,
        })
    }

    /// The measure of the objects its player chooses to pay it with, if it has such a part:
    /// of the first one.
    #[inline]
    pub fn measure(&self) -> Option<Measure> {
        if !self.chooses() {
            return None;
        }
        self.parts.iter().find_map(|part| match part {
            CostPart::Chosen(_, chosen) | CostPart::Materials(chosen) => Some(chosen.measure),
            CostPart::This(_)
            | CostPart::Loyalty(_)
            | CostPart::Life(_)
            | CostPart::PayCounters(..)
            | CostPart::OneOf(_)
            | CostPart::DiscardHand => None,
        })
    }
}
