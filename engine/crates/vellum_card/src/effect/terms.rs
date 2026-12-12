//! The parameters an entry has of its own: where, in what order and on what terms.

use crate::characteristics::{Colors, Subtype, Supertypes};
use crate::counter::CounterKind;
use crate::definition::CardDef;
use crate::effect::{Amount, Condition, Effect, Objects, Players};
use crate::filter::Filter;
use crate::index::GrantIx;
use crate::words::ColorWords;

/// Whether it is day or night, or neither ([CR 732.1]): "Day and night are designations that
/// the game itself can have. The game starts with neither designation." Read by
/// [`Condition::ItIs`] and set by [`Effect::ItBecomes`]: The Celestus's "If it's night, it
/// becomes day. Otherwise, it becomes night." and Brimstone Vandal's "If it's neither day nor
/// night, it becomes day as this creature enters." The vocabulary's twin of the kernel's
/// `DayNight`, which this crate does not depend on.
///
/// [CR 732.1]: https://yawgatog.com/resources/magic-rules/#R7321
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TimeOfDay {
    Neither,
    Day,
    Night,
}

/// What stops an [`Effect::ExileUntil`] instruction.
#[derive(Clone, Copy, Debug)]
pub enum ExileMatch {
    /// Stop at a card accepted by `filter` with mana value less than `below` (see CR 702.85a).
    ManaValueBelow { filter: Filter, below: Amount },
    /// Exile the spell that caused the cast trigger first, if it is still on the stack.
    /// Stop at a card sharing at least one card type with that spell, using its last known
    /// types if it already left the stack. The original spell joins the instruction's outcome
    /// if still in exile.
    SharesTypeWithTriggeringSpell,
}

/// What ends an [`Effect::Repeat`] after each pass of its process. A pass that brings
/// a player to 0 life does not end the loop: they lose as a state-based action after
/// resolution.
#[derive(Clone, Copy, Debug)]
pub enum Stop {
    /// "You may repeat this process any number of times": before each further pass the
    /// player is asked ([`crate::Purpose::Repeat`]), and the loop ends when they decline.
    PlayerChooses,
    /// "If [condition], repeat this process": the condition is read after each pass, with
    /// [`Objects::Those`] and [`Condition::Did`] reading what the pass did, and the loop ends
    /// unless it holds.
    Unless(&'static Condition),
    /// "If [condition], [then] and repeat this process." The action's outcome does not
    /// decide whether the process repeats.
    UnlessThen {
        condition: &'static Condition,
        then: &'static Effect,
    },
}

impl Stop {
    /// The condition checked after a pass, if the repeat does not ask a player.
    pub const fn condition(self) -> Option<&'static Condition> {
        match self {
            Self::PlayerChooses => None,
            Self::Unless(condition) | Self::UnlessThen { condition, .. } => Some(condition),
        }
    }

    /// The instruction carried out after the condition holds and before the next pass.
    pub const fn action(self) -> Option<&'static Effect> {
        match self {
            Self::UnlessThen { then, .. } => Some(then),
            Self::PlayerChooses | Self::Unless(_) => None,
        }
    }
}

/// Where in a library a card is put.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibraryPosition {
    /// "On top of".
    Top,
    /// "On the bottom of".
    Bottom,
    /// "On the bottom of, in a random order".
    BottomRandom,
    /// "On their choice of the top or bottom of": each card's owner chooses as the
    /// instruction is reached (CR 608.2d).
    TopOrBottom,
    /// "Nth from the top", the top card being first
    /// ([CR 401.7](https://yawgatog.com/resources/magic-rules/#R4017)): "If an effect causes
    /// a player to put a card into a library 'Nth from the top,' and that library has fewer
    /// than N cards in it, the player puts that card on the bottom of that library."
    FromTop(u8),
    /// "On top of, in any order": each owner arranges their own cards, in turn order
    /// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "If an effect puts two
    /// or more cards in a specific position in a library at the same time, the owner of those
    /// cards may arrange them in any order." As Doomsday puts the chosen cards back.
    TopAnyOrder,
    /// "On the bottom of", with each owner arranging their own cards in turn order (CR 401.4),
    /// as Terminus and Hallowed Burial put all creatures there.
    BottomAnyOrder,
}

/// What a permission to cast says of a spell cast by it ([`Effect::PermitCast`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate phrase of the permission's Oracle text"
)]
pub struct CastTerms {
    /// "A spell cast this way costs {N} more to cast": a cost increase
    /// ([CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f)): the total cost is
    /// the mana cost "plus all additional costs and cost increases". Generic mana.
    pub costs_more: u8,
    /// "If that spell would be put into your graveyard, exile it instead": a replacement
    /// effect on the spell
    /// ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects that use
    /// the word 'instead' are replacement effects."
    pub exiled_instead: bool,
    /// "May play it" rather than "may cast it"
    /// ([CR 701.18b](https://yawgatog.com/resources/magic-rules/#R70118b)): "To play a card
    /// means to play that card as a land or to cast that card as a spell, whichever is
    /// appropriate." For a nonland card the two are the same. A land card may be played under
    /// it, which uses one of the player's land plays and only at the time they could play a
    /// land from their hand.
    pub played: bool,
    /// "On a later turn": the permission starts after the turn that granted it ends.
    pub later_turns: bool,
    /// "Without paying its mana cost", as Mind's Desire and Urza, Lord High Artificer let the
    /// exiled card be played: an alternative cost
    /// ([CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)), so the face's own
    /// alternative costs can't be chosen with it, and X is zero.
    pub free: bool,
    /// Whether the card is plotted or foretold while the permission lasts, as plot and
    /// foretell make it ([`PermitStatus`]).
    pub status: PermitStatus,
}

/// What a permission to cast makes the exiled card it is about: nothing more, plotted or
/// foretold. A card is plotted or foretold only while such a permission is on it.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PermitStatus {
    #[default]
    None,
    /// A plotted card ([CR 702.170d](https://yawgatog.com/resources/magic-rules/#R702170d)):
    /// "A plotted card's owner may cast it from exile without paying its mana cost during their
    /// main phase while the stack is empty during any turn after the turn in which it became
    /// plotted."
    Plotted,
    /// A foretold card ([CR 702.143a](https://yawgatog.com/resources/magic-rules/#R702143a)):
    /// "They may cast that card after the current turn has ended by paying any foretell cost it
    /// has rather than paying that spell's mana cost."
    Foretold,
}

impl CastTerms {
    /// A permission that says nothing more of the spell.
    pub const PLAIN: CastTerms = CastTerms {
        costs_more: 0,
        exiled_instead: false,
        played: false,
        later_turns: false,
        free: false,
        status: PermitStatus::None,
    };

    /// A plotted card's permission: on a later turn, without paying its mana cost (see
    /// CR 702.170d).
    pub const PLOTTED: CastTerms = CastTerms {
        later_turns: true,
        free: true,
        status: PermitStatus::Plotted,
        ..CastTerms::PLAIN
    };

    /// A foretold card's permission: on a later turn, for its foretell cost (see
    /// CR 702.143a).
    pub const FORETOLD: CastTerms = CastTerms {
        later_turns: true,
        status: PermitStatus::Foretold,
        ..CastTerms::PLAIN
    };

    /// These terms, with "on a later turn".
    #[must_use]
    pub const fn from_later_turns(self) -> CastTerms {
        CastTerms {
            later_turns: true,
            ..self
        }
    }

    /// These terms, with "a spell cast this way costs {`generic`} more to cast".
    #[must_use]
    pub const fn costing_more(self, generic: u8) -> CastTerms {
        CastTerms {
            costs_more: generic,
            ..self
        }
    }

    /// These terms, worded "may play it" (CR 701.18b).
    #[must_use]
    pub const fn played(self) -> CastTerms {
        CastTerms {
            played: true,
            ..self
        }
    }

    /// These terms, with "without paying its mana cost" (CR 118.9).
    #[must_use]
    pub const fn free(self) -> CastTerms {
        CastTerms { free: true, ..self }
    }

    /// These terms, with "if that spell would be put into your graveyard, exile it instead".
    #[must_use]
    pub const fn exiled_instead(self) -> CastTerms {
        CastTerms {
            exiled_instead: true,
            ..self
        }
    }
}

/// Which way up a resolution's offer casts a card ([`Effect::MayCast`]).
///
/// [`Effect::MayCast`]: crate::Effect::MayCast
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastFace {
    /// As one of the faces its caster may choose.
    Up,
    /// "Face down as a 2/2 creature spell", which has "no text, no name, no subtypes, and no
    /// mana cost" ([CR 708.2a](https://yawgatog.com/resources/magic-rules/#R7082a)), whatever
    /// card it is. The permanent it becomes has a replacement effect of its own, which
    /// outlasts what made the offer: "if the creature that spell becomes as it resolves has
    /// not been turned face up and would assign or deal damage, be dealt damage, or become
    /// tapped, instead it's turned face up and assigns or deals damage, is dealt damage, or
    /// becomes tapped".
    DownTurnedUpWhenUsed,
    /// "Play it" ([CR 701.18b](https://yawgatog.com/resources/magic-rules/#R70118b)): "To play
    /// a card means to play that card as a land or to cast that card as a spell, whichever is
    /// appropriate." A spell is cast as with [`CastFace::Up`]. A land is played: it uses one of
    /// the player's land plays, and only during their own turn
    /// ([CR 305.3](https://yawgatog.com/resources/magic-rules/#R3053)): "A player can't play a
    /// land, for any reason, if it isn't their turn." Shelldock Isle's and Mosswort Bridge's
    /// "you may play the exiled card without paying its mana cost", and Windbrisk Heights'.
    Played,
    /// "Cast it transformed": its back face is up on the stack
    /// ([CR 712.8a](https://yawgatog.com/resources/magic-rules/#R7128a)): "If a double-faced
    /// card or a copy of a double-faced card is cast as a spell “transformed” or “converted,”
    /// it's put on the stack with its back face up." Only that face is evaluated to see
    /// whether it can be cast (see CR 712.8c), and a card with no transforming back face can't
    /// be cast this way. Every Siege's intrinsic ability ([`crate::Ability::siege`]) casts its
    /// card so, as Invasion of Zendikar's and Invasion of Gobakhan's do.
    Transformed,
}

/// How a copy differs from what it copies
/// ([CR 707.9](https://yawgatog.com/resources/magic-rules/#R7079)): "Copy effects may include
/// modifications or exceptions to the copying process." Its changes, applied in order, set
/// values that become part of the copy's copiable values
/// ([CR 707.9b](https://yawgatog.com/resources/magic-rules/#R7079b)): "Some copy effects
/// modify a characteristic as part of the copying process. The final set of values for that
/// characteristic becomes part of the copiable values of the copy." A face lists its
/// exceptions ([`crate::Face::excepts`]), and an effect names one by its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CopyException(pub &'static [CopyChange]);

impl CopyException {
    /// "Except it's 1/1", as offspring's copy is made
    /// ([CR 702.175a](https://yawgatog.com/resources/magic-rules/#R702175a)): "create a token
    /// that's a copy of it, except it's 1/1."
    pub const ONE_ONE: CopyException = CopyException(&[CopyChange::PowerToughness(1, 1)]);

    /// "Except that the copy is red", as Fork copies a spell.
    pub const RED: CopyException =
        CopyException(&[CopyChange::Colors(ColorWords::new(Colors::RED))]);

    /// "Except it isn't legendary if the spell is legendary", as Double Major copies a
    /// creature spell.
    pub const NOT_LEGENDARY: CopyException =
        CopyException(&[CopyChange::WithoutSupertypes(Supertypes::LEGENDARY)]);
}

/// One change a [`CopyException`] makes to the values a copy takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyChange {
    /// "Except it's [power]/[toughness]" (CR 707.9b).
    PowerToughness(i8, i8),
    /// "Except that the copy is [colors]", as Fork's copy is red (CR 707.9b): the copy's
    /// colors are these, whatever its mana cost says. They are color words of the copier's
    /// text, which a text-changing effect on the spell or ability that makes the copy
    /// changes ([CR 612.1]): Fork whose "red" reads "blue" makes a blue copy.
    ///
    /// [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
    Colors(ColorWords),
    /// "Except it's a [subtype] in addition to its other types" (CR 707.9b).
    AddSubtype(Subtype),
    /// "Except it isn't legendary if the spell is legendary", as Double Major's copy is made
    /// (CR 707.9b): the copy has none of these supertypes, whether or not the original had
    /// them, so only the legendary spell's copy is changed.
    WithoutSupertypes(Supertypes),
    /// "Except it has [the ability at this index of the face's grants]"
    /// ([CR 707.9a](https://yawgatog.com/resources/magic-rules/#R7079a)): "Some copy effects
    /// cause the copy to gain an ability as part of the copying process. This ability becomes
    /// part of the copiable values for the copy, along with any other abilities that were
    /// copied." The face that lists the exception lists the ability in
    /// [`crate::Face::grants`].
    Has(GrantIx),
    /// "Except it has [keywords]", such as haste. These abilities are copiable (CR 707.9a).
    AddKeywords(crate::Keywords),
    /// "Except it has no mana cost", as embalm's and eternalize's tokens are made
    /// ([CR 702.128a](https://yawgatog.com/resources/magic-rules/#R702128a)): "Create a token
    /// that's a copy of this card, except it's white, it has no mana cost, and it's a Zombie in
    /// addition to its other types."
    WithoutManaCost,
}

/// Which of the cards a player looks at they take into their hand ([`Effect::Dig`]).
#[derive(Clone, Copy, Debug)]
pub enum Taken {
    /// Take none into your hand.
    None,
    /// "Put [n] of them into your hand": that many, of the player's choice, or all of them
    /// if there are no more (CR 609.3).
    Put(u8),
    /// Put `base` cards into hand, or `instead` if the condition holds before taking any.
    PutIf {
        base: u8,
        condition: &'static Condition,
        instead: u8,
    },
    /// "You may reveal a [filter] card from among them and put it into your hand": one the
    /// filter accepts, or none
    /// ([CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a
    /// card, show that card to all players for a brief time."
    MayReveal(Filter),
    /// Reveal all the cards, then optionally put one card the filter accepts into hand.
    MayTakeRevealed(Filter),
    /// Reveal all the cards, then for each card type, optionally put a card of that type
    /// into hand. A card with multiple types can count for any one of them.
    OneOfEachType,
    /// "Exile one of them face down", as hideaway says
    /// ([CR 702.75a](https://yawgatog.com/resources/magic-rules/#R70275a)): "look at the top N
    /// cards of your library. Exile one of them face down and put the rest on the bottom of
    /// your library in a random order." The player chooses one of the cards looked at, and it
    /// is linked to the ability's source as [`crate::Effect::ExileLinked`] links a card, so the
    /// source's other abilities find it as [`crate::Objects::ExiledWithThis`]. The player who
    /// exiled it keeps knowing it (see CR 406.3). Shelldock Isle, Mosswort Bridge, Fight
    /// Rigging and Rabble Rousing.
    ExileFaceDown,
}

/// The order cards put on the bottom of a library at the same time go there in
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "If an effect puts two or
/// more cards in a specific position in a library at the same time, the owner of those cards
/// may arrange them in any order. That library's owner doesn't reveal the order in which the
/// cards go into the library."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibraryOrder {
    /// "In any order": the player chooses.
    Any,
    /// "In a random order".
    Random,
}

/// Where the remaining cards of an [`Effect::Dig`] go and in what order (CR 401.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibraryRest {
    /// "On the bottom of [their] library in [order]".
    Bottom(LibraryOrder),
    /// Back on top of their library in any order.
    Top,
    /// Into their graveyard.
    Graveyard,
    /// "Exile the rest": into exile, face up, together.
    Exile,
}

/// Where the cards a search finds go ([`Effect::Search`], [`Effect::SearchZones`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    /// "Put that card into your hand", without revealing it
    /// ([CR 701.23e](https://yawgatog.com/resources/magic-rules/#R70123e)): "If the effect that
    /// contains the search instruction doesn't also contain instructions to reveal the found
    /// card(s), then they're not revealed."
    ToHand,
    /// "Reveal it, put it into your hand"
    /// ([CR 701.23e](https://yawgatog.com/resources/magic-rules/#R70123e)).
    RevealToHand,
    /// "Put it onto the battlefield", under the control of the player searching
    /// ([CR 110.2a](https://yawgatog.com/resources/magic-rules/#R1102a)).
    OntoBattlefield,
    /// "Put it onto the battlefield tapped", under the control of the player searching
    /// ([CR 110.2a](https://yawgatog.com/resources/magic-rules/#R1102a)).
    OntoBattlefieldTapped,
    /// "Put that card into your graveyard, then shuffle."
    IntoGraveyard,
    /// "Then shuffle and put that card on top." The card stays hidden and is set
    /// aside from the shuffle (see CR 701.24b).
    OnTopAfterShuffle,
    /// "Reveal it, then shuffle and put that card on top" (see CR 701.23e and CR 701.24b).
    RevealOnTopAfterShuffle,
    /// "Exile them", face up, as Ugin, Eye of the Storms' "Search your library for any
    /// number of colorless nonland cards, exile them, then shuffle" and Surgical Extraction's
    /// search.
    Exile,
    /// "Exile it face down", as Beseech the Mirror's search does
    /// ([CR 406.3](https://yawgatog.com/resources/magic-rules/#R4063)): "if a player is
    /// instructed to look at a card and then exile it face down, ... that player may continue
    /// to look at that card until it leaves the exile zone".
    ExileFaceDown,
}

/// "Put [objects] onto the battlefield", or "return" them there from a graveyard or exile:
/// the general zone change to the battlefield ([`crate::Effect::PutOntoBattlefield`]).
/// Each object goes from whatever zone it is in, all at once, as a new object (CR 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PutOnto {
    pub objects: Objects,
    /// Under whose control: one player, such as [`Players::You`] for "under your control",
    /// or `None` for "under its owner's control"
    /// ([CR 110.2a](https://yawgatog.com/resources/magic-rules/#R1102a)): "If an effect
    /// instructs a player to put an object onto the battlefield, that object enters the
    /// battlefield under that player's control unless the effect states otherwise."
    pub under: Option<Players>,
    /// "Tapped".
    pub tapped: bool,
    /// Each permanent remembers that an ability of this object put it onto the battlefield,
    /// for [`crate::TargetSpec::put_with_this`] and [`Objects::PutOntoBattlefieldWithThis`].
    pub linked: bool,
    /// "And attacking": what each permanent attacks as it enters, or `None` for not in combat
    /// ([CR 508.4]): "If a creature is put onto the battlefield attacking, its controller
    /// chooses which defending player, planeswalker a defending player controls, or battle a
    /// defending player protects it's attacking as it enters the battlefield (unless the effect
    /// that put it onto the battlefield specifies what it's attacking)." It was never declared
    /// as an attacker, so nothing that triggers on attacking does.
    ///
    /// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
    pub attacking: Option<Attacking>,
    /// "With a [kind] counter on it": counters each permanent enters with, there as it
    /// arrives ([CR 122.6]): "Some spells and abilities refer to counters being put on an
    /// object. This refers to putting counters on that object while it’s on the battlefield
    /// and also to an object that’s given counters as it enters the battlefield." Gemstone
    /// Caverns enters with a luck counter this way.
    ///
    /// [CR 122.6]: https://yawgatog.com/resources/magic-rules/#R1226
    pub counters: Option<(CounterKind, u8)>,
}

/// What a permanent put onto the battlefield attacking attacks ([`PutOnto::attacking`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Attacking {
    /// What the creature returned to its owner's hand to pay the ability's cost was attacking,
    /// as ninjutsu says ([CR 702.49c]): "The creature put onto the battlefield with the ninjutsu
    /// ability enters attacking the same player, planeswalker, or battle as the creature that
    /// was returned to its owner's hand." Ninja of the Deep Hours and Moon-Circuit Hacker put
    /// themselves onto the battlefield this way.
    ///
    /// [CR 702.49c]: https://yawgatog.com/resources/magic-rules/#R70249c
    WhatCostAttacked,
}

/// How much damage a prevention shield prevents
/// ([`crate::Effect::PreventDamage`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prevention {
    /// All matching damage until the shield expires.
    All,
    /// "The next time [a source] would deal damage ..., prevent that damage": all the damage
    /// of the next event, after which the shield is used up.
    NextTime,
    /// "Prevent the next N damage that would be dealt ...": N damage in all, over as many
    /// events as it takes ([CR 615.7](https://yawgatog.com/resources/magic-rules/#R6157)):
    /// "Some prevention effects generated by the resolution of a spell or ability refer to a
    /// specific amount of damage". Each event uses up what it prevents.
    Next(u8),
}

/// Which side of a damage event the shielded player or permanent must be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreventSide {
    /// Damage dealt to the shielded player or permanent.
    To,
    /// Damage dealt by the shielded permanent.
    By,
    /// Damage dealt to or by the shielded permanent.
    ToAndBy,
}

/// Whether a destroyed permanent may be regenerated
/// ([CR 701.19c](https://yawgatog.com/resources/magic-rules/#R70119c)): "Effects that say that a
/// permanent can't be regenerated don't preclude such abilities from being activated or such
/// spells from being cast; rather, they cause regeneration shields to not be applied."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Regeneration {
    /// A regeneration shield applies, as it does to most destruction.
    Allowed,
    /// "[It] can't be regenerated": no regeneration shield applies.
    Forbidden,
}

/// What [`Effect::CreateSizedTokens`] creates: "[player] creates [count] X/X [token] tokens,
/// where X is [size]". `size` is read once, as the instruction begins (see CR 608.2h), and
/// each token remembers it as its X, which its characteristic-defining ability
/// ([`crate::Ability::sized_by_x`], which `token` must have) makes its power and toughness
/// (see CR 111.3: "The spell or ability that creates a token may define the values of any
/// number of characteristics for the token. This becomes the token's "text." The
/// characteristic values defined this way are the token's copiable values."). A copy of
/// the token copies that X. Shark Typhoon's Shark, Hydra Broodmaster's Hydras, Grakmaw,
/// Skyclave Ravager's Hydra and Quartzwood Crasher's Dinosaur.
#[derive(Clone, Copy, Debug)]
pub struct SizedTokens {
    pub player: Players,
    pub token: &'static CardDef,
    pub count: Amount,
    pub size: Amount,
}
