//! Conditions: whether an instruction is carried out, or an ability triggers.

use crate::Colors;
use crate::cost::CastingKind;
use crate::effect::{Amount, Objects, Players};
use crate::filter::Filter;
use crate::mana::ManaCost;

/// Something true or false of the game: the "if" of an [`crate::Effect::If`], or the intervening
/// "if" of a triggered ability ([CR 603.4]): "When the trigger event occurs, the ability checks
/// whether the stated condition is true. The ability triggers only if it is; otherwise it does
/// nothing. If the ability triggers, it checks the stated condition again as it resolves."
///
/// [CR 603.4]: https://yawgatog.com/resources/magic-rules/#R6034
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// "If you do", "if they do", "if a card was discarded this way": the instruction before
    /// did what it says (the [module](crate::effect) says which instruction that is).
    Did,
    /// "If it was kicked", "if its evoke cost was paid": the spell was cast with this kind of
    /// alternative or additional cost, or the permanent's spell was ([CR 702.33d]): "If a spell's
    /// controller declares the intention to pay any of that spell's kicker costs, that spell has
    /// been 'kicked.'"
    ///
    /// [CR 702.33d]: https://yawgatog.com/resources/magic-rules/#R70233d
    Paid(CastingKind),
    /// One amount against another: "if you control three or more artifacts", "if it has a
    /// time counter on it".
    Compare(Amount, Comparison, Amount),
    /// "If it's a [filter]": there is such an object and every one passes the filter, read
    /// for the ability's controller.
    Is(Objects, Filter),
    /// "If it entered this turn", "as long as this entered this turn": there is such an
    /// object, and every one is a permanent that entered the battlefield this turn.
    EnteredThisTurn(Objects),
    /// "If it's on the battlefield": there is such an object, on the battlefield. Of the
    /// ability's source, it is still the object that it was when the ability triggered: one
    /// that left and came back is a new object
    /// ([CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)).
    OnBattlefield(Objects),
    /// "If it's a token", and with [`Condition::Not`], "if it isn't a token": there is such an
    /// object, and every one is a token ([CR 111.1]): "Some effects put tokens onto the
    /// battlefield." Of the permanent whose leaving the battlefield triggered the ability, as it
    /// last was there ([CR 603.10a]): "Some zone-change triggers look back in time."
    ///
    /// [CR 111.1]: https://yawgatog.com/resources/magic-rules/#R1111
    /// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
    Token(Objects),
    /// "If you win the flip", and with [`Condition::Not`], "if you lose the flip": the instruction
    /// before was a coin flip ([`crate::Effect::FlipCoin`]) and the player won it ([CR 705.2]): "If
    /// the call matches the result, the player wins the flip. Otherwise, the player loses the
    /// flip."
    ///
    /// [CR 705.2]: https://yawgatog.com/resources/magic-rules/#R7052
    WonFlip,
    /// "If [player] has drawn the first card of their draw step this turn": there is such a player,
    /// and every one has drawn a card in their own draw step this turn. It tells the first card a
    /// player draws in their draw step ([CR 504.1]): "First, the active player draws a card." from
    /// every later one. Kept only in a game with a card that reads it (`vellum_kernel`'s `Count`).
    ///
    /// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
    DrewInDrawStep(Players),
    /// "If it's your turn", "if it's [player]'s turn": the active player ([CR 102.1]: "The
    /// active player is the player whose turn it is.") is one of `players`.
    ///
    /// [CR 102.1]: https://yawgatog.com/resources/magic-rules/#R1021
    TurnOf(Players),
    /// "If you're the starting player", and with [`Condition::Not`], "if you're not the
    /// starting player": the player who took or takes the game's first turn is one of
    /// `players` ([CR 103.1]): "The player chosen to take the first turn is the starting
    /// player." Gemstone Caverns asks it of its owner's opening hand.
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    StartingPlayer(Players),
    /// "If you attacked this turn", "unless you attacked this turn": there is such a player,
    /// and every one declared at least one creature as an attacker this turn. A creature put
    /// onto the battlefield attacking never "attacked" for effects ([CR 508.4]): "for the
    /// purposes of trigger events and effects, ... never 'attacked.'" Kept only in a game with
    /// a card that reads it (`vellum_kernel`'s `Count`).
    ///
    /// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
    AttackedThisTurn(Players),
    /// "If you lost life this turn", "an opponent who lost life this turn": there is such a
    /// player, and every one lost life this turn, to damage, to an effect or by paying it
    /// ([CR 119.3]): "If an effect causes a player to gain life or lose life, that player's
    /// life total is adjusted accordingly." Kept only in a game with a card that reads it
    /// (`vellum_kernel`'s `Count::LifeLost`). Light Up the Stage's spectacle and Bloodchief
    /// Ascension ask it of an opponent; Kaito, Bane of Nightmares counts the opponents it holds
    /// for ([`crate::Amount::PlayersWho`]).
    ///
    /// [CR 119.3]: https://yawgatog.com/resources/magic-rules/#R1193
    LostLifeThisTurn(Players),
    /// "If a permanent left the battlefield under your control this turn" (revolt): there is
    /// such a player, and for every one a permanent they controlled moved from the battlefield
    /// to another zone this turn, whatever moved it and wherever it went ([CR 603.6c]):
    /// "Leaves-the-battlefield abilities trigger when a permanent moves from the battlefield
    /// to another zone". A permanent that phases out does not leave ([CR 702.26d]). Kept only
    /// in a game with a card that reads it (`vellum_kernel`'s `TurnFlag::LeftBattlefield`).
    /// Fatal Push, Hidden Stockpile and Renegade Rallier ask it of their controller.
    ///
    /// [CR 603.6c]: https://yawgatog.com/resources/magic-rules/#R6036c
    /// [CR 702.26d]: https://yawgatog.com/resources/magic-rules/#R70226d
    PermanentLeftBattlefield(Players),
    /// "If you cast it": there is such an object, and every one is a permanent that was a
    /// spell its controller cast, which became that permanent as it resolved. A copy of a
    /// spell was not cast ([CR 707.10]): "a copy of a spell isn't cast". A permanent that was
    /// put onto the battlefield, or that left and came back, is a new object that was not
    /// (see [CR 400.7]). Kept only in a game with a card that asks (`vellum_kernel`'s
    /// `Memo::Cast`).
    ///
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    /// [CR 400.7]: https://yawgatog.com/resources/magic-rules/#R4007
    Cast(Objects),
    /// "As long as this is monstrous", "if it isn't monstrous" with [`Condition::Not`]: there
    /// is such an object, and every one is a monstrous permanent ([CR 701.37b]): "Once a
    /// permanent becomes monstrous, it stays monstrous until it leaves the battlefield."
    ///
    /// [CR 701.37b]: https://yawgatog.com/resources/magic-rules/#R70137b
    Monstrous(Objects),
    /// "If you both own and control this and a [filter] named [its partner]": the ability's
    /// controller owns and controls this permanent and a permanent the filter accepts that has
    /// the name of the other card of this card's meld pair
    /// ([`crate::definition::Shape::Meld`]). It is the condition of the ability that melds them
    /// ([CR 701.42a]): "Meld is a keyword action that appears in an ability on one card in a meld
    /// pair."
    ///
    /// [CR 701.42a]: https://yawgatog.com/resources/magic-rules/#R70142a
    MeldPair(Filter),
    /// "If a card with the chosen name was milled this way": at least one of the objects has
    /// the card name an [`crate::Effect::ChooseValue`] earlier in the same resolution chose
    /// ([CR 201.2a](https://yawgatog.com/resources/magic-rules/#R2012a)): "Two or more objects
    /// have the same name if they have at least one name in common". A milled card is found
    /// wherever it went, as long as that zone is public ([CR 701.17c]): "An effect that refers
    /// to a milled card can find that card in the zone it moved to from the library, as long
    /// as that zone is a public zone." With no name chosen, or "another card" chosen, no object
    /// has it.
    ///
    /// [CR 701.17c]: https://yawgatog.com/resources/magic-rules/#R70117c
    HasChosenName(Objects),
    /// "If you're the monarch", "if you have the initiative": there is such a player, and
    /// every one holds the designation ([CR 726.3]): "Only one player can be the monarch at
    /// a time." With no holder in the game, it is false.
    ///
    /// [CR 726.3]: https://yawgatog.com/resources/magic-rules/#R7263
    Holds(Players, crate::PlayerDesignation),
    /// "If you've completed a dungeon": there is such a player, and every one has completed
    /// at least one dungeon this game ([CR 309.7]): "A player completes a dungeon as that
    /// dungeon card is removed from the game."
    ///
    /// [CR 309.7]: https://yawgatog.com/resources/magic-rules/#R3097
    CompletedDungeon(Players),
    /// Whether the player has completed the dungeon with this printed name.
    CompletedDungeonNamed(Players, &'static str),
    /// "If {R}{R} was spent to cast it": at least each colored or colorless mana symbol in
    /// `ManaCost`, and at least its total mana, was spent to cast this spell or the spell that
    /// became this permanent. Vibrance checks `{R}{R}` and `{G}{G}` on its enters triggers (both
    /// at trigger time and on resolution, [CR 603.4]). A copy of a spell was not cast and
    /// fails the check ([CR 707.10]). Kept only in a game with a card that reads it
    /// (`vellum_kernel`'s `Capability::ManaSpent`).
    ///
    /// [CR 603.4]: https://yawgatog.com/resources/magic-rules/#R6034
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    SpentMana(ManaCost),
    Not(&'static Condition),
    /// Every one of them: "if ... and ...".
    All(&'static [Condition]),
    /// At least one of them: "if ... or ...".
    Any(&'static [Condition]),
    /// Whether this triggered ability's source has yet to perform the action this turn.
    /// The action is recorded by [`crate::Effect::MarkAbilityUsed`].
    AbilityNotUsedThisTurn,
    /// "If an opponent has cast a blue or black spell this turn": at least one of
    /// the named players cast a spell with any of these colors this turn.
    CastSpellOfColor(Players, Colors),
    /// Each named player gained a positive amount of life this turn.
    GainedLifeThisTurn(Players),
    /// "If an opponent was dealt damage this turn" (bloodthirst, see CR 702.54a): at least one
    /// of the named players was dealt more than 0 damage this turn, by any source, after
    /// prevention. Damage dealt to a planeswalker a player controls is not dealt to that
    /// player. Kept only in a game with a card that reads it (`vellum_kernel`'s
    /// `TurnFlag::DealtDamage`). Stormblood Berserker, Bloodrage Vampire and Bloodlord of
    /// Vaasgoth ask it of an opponent.
    DealtDamageThisTurn(Players),
    /// "If you win", and with [`Condition::Not`], "if you don't win" or "if you lose": the
    /// instruction before was a clash ([`crate::KeywordEffect::Clash`]) and the ability's
    /// controller won it ([CR 701.30d]): "A player wins a clash if that player revealed a card
    /// with a higher mana value than all other cards revealed in that clash." Whirlpool Whelm,
    /// Broken Ambitions, Captivating Glance.
    ///
    /// [CR 701.30d]: https://yawgatog.com/resources/magic-rules/#R70130d
    WonClash,
    /// Echo's "if this permanent came under your control since the beginning of your last
    /// upkeep" ([CR 702.30a]), asked of the ability's source. It reads a mark the rules keep
    /// only in a game with a card that has echo (`vellum_kernel`'s `ObjectMarks::ECHO_DUE`).
    /// Avalanche Riders, Deranged Hermit, Karmic Guide ([`crate::Ability::echo`]).
    ///
    /// [CR 702.30a]: https://yawgatog.com/resources/magic-rules/#R70230a
    EchoDue,
    /// "If it isn't renowned" with [`Condition::Not`], "as long as it's renowned": there is
    /// such an object, and every one is a renowned permanent ([CR 702.112b]): "Once a
    /// permanent becomes renowned, it stays renowned until it leaves the battlefield." Renown's
    /// intervening "if" ([`crate::Ability::renown`]), Consul's Lieutenant and Topan Freeblade
    /// ask it.
    ///
    /// [CR 702.112b]: https://yawgatog.com/resources/magic-rules/#R702112b
    Renowned(Objects),
    /// "If it's night", "if it's day", "if it's neither day nor night": the game has that
    /// designation (see CR 732.1). The Celestus, Brimstone Vandal and Tovolar, Dire Overlord.
    ItIs(super::TimeOfDay),
    /// "As long as this creature is paired with another creature": there is such an object,
    /// and every one is a creature paired by soulbond ([CR 702.95d]): "A creature can be
    /// paired with only one other creature." Wolfir Silverheart, Silverblade Paladin and
    /// Druid's Familiar ask it of themselves, and [`crate::Ability::soulbond`]'s intervening
    /// "if" asks, with [`Condition::Not`], whether its creatures are unpaired.
    ///
    /// [CR 702.95d]: https://yawgatog.com/resources/magic-rules/#R70295d
    Paired(Objects),
    /// "If the Ring has tempted you [N] or more times this game" (see CR 701.54c): each of the
    /// players has The Ring emblem at level `at_least` or higher. The emblem stops at level
    /// four, and no printed card counts past four. Frodo, Sauron's Bane and Bilbo's Ring.
    RingTempted {
        players: Players,
        at_least: u8,
    },
    /// "If you controlled it": each of the objects is, or was as it last existed on the
    /// battlefield, controlled by one of the players. An object an earlier instruction moved
    /// is read from its last known information ([CR 608.2h]): "if it's no longer in that zone,
    /// or if the effect has moved it from a public zone to a hidden zone, the effect uses the
    /// object's last known information." Unyielding Gatekeeper and Hotshot Investigators.
    ///
    /// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
    WasControlledBy(Objects, &'static Players),
}

impl Condition {
    /// Whether this means something only a resolving spell or ability has
    /// ([`Objects::needs_a_resolution`]): whether an instruction before did anything, or an
    /// expression of it that does. A cost paid is none: a permanent remembers what its spell
    /// paid.
    pub const fn needs_a_resolution(&self) -> bool {
        match self {
            Condition::Did
            | Condition::WonFlip
            | Condition::WonClash
            | Condition::HasChosenName(_) => true,
            Condition::Paid(_)
            | Condition::SpentMana(_)
            | Condition::AbilityNotUsedThisTurn
            | Condition::EchoDue
            | Condition::ItIs(_) => false,
            Condition::MeldPair(partner) => partner.needs_a_resolution(),
            Condition::DrewInDrawStep(players)
            | Condition::TurnOf(players)
            | Condition::StartingPlayer(players)
            | Condition::Holds(players, _)
            | Condition::RingTempted { players, .. }
            | Condition::CompletedDungeon(players)
            | Condition::CompletedDungeonNamed(players, _)
            | Condition::AttackedThisTurn(players)
            | Condition::GainedLifeThisTurn(players)
            | Condition::DealtDamageThisTurn(players)
            | Condition::LostLifeThisTurn(players)
            | Condition::CastSpellOfColor(players, _)
            | Condition::PermanentLeftBattlefield(players) => players.needs_a_resolution(),
            Condition::Compare(left, _, right) => {
                left.needs_a_resolution() || right.needs_a_resolution()
            }
            Condition::Is(objects, filter) => {
                objects.needs_a_resolution() || filter.needs_a_resolution()
            }
            Condition::EnteredThisTurn(objects)
            | Condition::Token(objects)
            | Condition::OnBattlefield(objects)
            | Condition::Cast(objects)
            | Condition::Monstrous(objects)
            | Condition::Renowned(objects)
            | Condition::Paired(objects)
            | Condition::WasControlledBy(objects, _) => objects.needs_a_resolution(),
            Condition::Not(condition) => condition.needs_a_resolution(),
            Condition::All(conditions) | Condition::Any(conditions) => {
                let mut i = 0;
                while i < conditions.len() {
                    if conditions[i].needs_a_resolution() {
                        return true;
                    }
                    i += 1;
                }
                false
            }
        }
    }
}

impl Condition {
    /// Whether it reads what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        match self {
            Condition::Did
            | Condition::WonFlip
            | Condition::WonClash
            | Condition::Paid(_)
            | Condition::SpentMana(_)
            | Condition::AbilityNotUsedThisTurn
            | Condition::EchoDue
            | Condition::ItIs(_)
            | Condition::MeldPair(_) => false,
            Condition::DrewInDrawStep(players)
            | Condition::TurnOf(players)
            | Condition::StartingPlayer(players)
            | Condition::Holds(players, _)
            | Condition::RingTempted { players, .. }
            | Condition::CompletedDungeon(players)
            | Condition::CompletedDungeonNamed(players, _)
            | Condition::AttackedThisTurn(players)
            | Condition::GainedLifeThisTurn(players)
            | Condition::DealtDamageThisTurn(players)
            | Condition::LostLifeThisTurn(players)
            | Condition::CastSpellOfColor(players, _)
            | Condition::PermanentLeftBattlefield(players) => players.names_paid(),
            Condition::Compare(left, _, right) => left.names_paid() || right.names_paid(),
            Condition::Is(objects, _)
            | Condition::EnteredThisTurn(objects)
            | Condition::Token(objects)
            | Condition::OnBattlefield(objects)
            | Condition::Cast(objects)
            | Condition::Monstrous(objects)
            | Condition::Renowned(objects)
            | Condition::Paired(objects)
            | Condition::WasControlledBy(objects, _)
            | Condition::HasChosenName(objects) => objects.names_paid(),
            Condition::Not(condition) => condition.names_paid(),
            Condition::All(conditions) | Condition::Any(conditions) => {
                let mut i = 0;
                while i < conditions.len() {
                    if conditions[i].names_paid() {
                        return true;
                    }
                    i += 1;
                }
                false
            }
        }
    }
}

impl Condition {
    /// Whether `test` holds of this condition or of one it is made of.
    pub fn any(&self, test: &impl Fn(&Condition) -> bool) -> bool {
        test(self)
            || match *self {
                Condition::Not(condition) => condition.any(test),
                Condition::All(conditions) | Condition::Any(conditions) => {
                    conditions.iter().any(|condition| condition.any(test))
                }
                Condition::Did
                | Condition::Paid(_)
                | Condition::SpentMana(_)
                | Condition::AbilityNotUsedThisTurn
                | Condition::EchoDue
                | Condition::ItIs(_)
                | Condition::Compare(..)
                | Condition::Is(..)
                | Condition::EnteredThisTurn(_)
                | Condition::OnBattlefield(_)
                | Condition::Token(_)
                | Condition::Cast(_)
                | Condition::Monstrous(_)
                | Condition::Renowned(_)
                | Condition::Paired(_)
                | Condition::WasControlledBy(..)
                | Condition::HasChosenName(_)
                | Condition::WonFlip
                | Condition::WonClash
                | Condition::MeldPair(_)
                | Condition::DrewInDrawStep(_)
                | Condition::TurnOf(_)
                | Condition::StartingPlayer(_)
                | Condition::Holds(..)
                | Condition::RingTempted { .. }
                | Condition::CompletedDungeon(_)
                | Condition::CompletedDungeonNamed(..)
                | Condition::AttackedThisTurn(_)
                | Condition::GainedLifeThisTurn(_)
                | Condition::DealtDamageThisTurn(_)
                | Condition::LostLifeThisTurn(_)
                | Condition::CastSpellOfColor(..)
                | Condition::PermanentLeftBattlefield(_) => false,
            }
    }
}

/// How one [`Amount`] is held against another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Comparison {
    /// "N or more", "at least", "greater than or equal to".
    AtLeast,
    /// "N or fewer", "N or less", "at most".
    AtMost,
    /// "Exactly", "equal to".
    Equal,
    /// "More than", "greater than".
    MoreThan,
    /// "Fewer than", "less than".
    LessThan,
}

impl Comparison {
    /// Whether `left` is this to `right`: 3 is [`Comparison::AtLeast`] 2. The amounts are as
    /// wide as any the game counts, a life total among them.
    #[inline]
    pub const fn holds(self, left: i32, right: i32) -> bool {
        self.holds_wide(left as i64, right as i64)
    }

    /// Compares evaluated quantities that can exceed a signed 32-bit integer.
    pub const fn holds_wide(self, left: i64, right: i64) -> bool {
        match self {
            Comparison::AtLeast => left >= right,
            Comparison::AtMost => left <= right,
            Comparison::Equal => left == right,
            Comparison::MoreThan => left > right,
            Comparison::LessThan => left < right,
        }
    }
}
