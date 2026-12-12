//! Amounts: how many, or how much.

use crate::counter::CounterKind;
use crate::effect::{Objects, Players};
use crate::{Colors, Types};

/// A number an instruction uses, read as the instruction is reached ([CR 608.2h]): "If an effect
/// requires information from the game (such as the number of creatures on the battlefield), the
/// answer is determined only once, when the effect is applied." It is never less than zero
/// ([CR 107.1b]): "If a calculation that would determine the result of an effect yields a negative
/// number, zero is used instead".
///
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
/// [CR 107.1b]: https://yawgatog.com/resources/magic-rules/#R1071b
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Amount {
    /// A number printed on the card: "two cards", "3 life".
    Fixed(u8),
    /// X ([CR 107.3]): "Many objects use the letter X as a placeholder for a number that needs to
    /// be determined." The value announced for the spell or ability ([CR 107.3a]).
    ///
    /// [CR 107.3]: https://yawgatog.com/resources/magic-rules/#R1073
    /// [CR 107.3a]: https://yawgatog.com/resources/magic-rules/#R1073a
    X,
    /// "That many", "that much": how many or how much the instruction before did (the
    /// [module](crate::effect) says which instruction that is): the cards it drew or
    /// discarded, the life gained or lost, the counters put or removed, the objects it moved.
    ThatMany,
    /// "That much", or "that spell's mana value" of a spell long gone, in a delayed triggered
    /// ability: the number it carries from the effect that made it ([`crate::Effect::Delay`]),
    /// settled as that effect was applied (CR 608.2h). A damage trigger can also carry the
    /// amount of damage that triggered it. [CR 603.7c]: "A delayed triggered ability
    /// that refers to a particular object still affects it even if the object changes
    /// characteristics."
    ///
    /// [CR 603.7c]: https://yawgatog.com/resources/magic-rules/#R6037c
    Carried,
    /// "For each [of them] [player] controlled": how many of the permanents the instruction before
    /// took from the battlefield these players controlled as it did, as "for each creature exiled
    /// this way, its controller searches" counts for each controller ([CR 608.2h]): "the effect
    /// uses the object's last known information."
    ///
    /// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
    ThoseOf(Players),
    /// "The number of [objects]", "for each [object]".
    Count(&'static Objects),
    /// "[n] for each ...": `n` times an amount, as "you lose 2 life for each card in your
    /// hand".
    Times(u8, &'static Amount),
    /// "[amount] plus [n]", as "its toughness is equal to that number plus 1".
    Plus(u8, &'static Amount),
    /// "Half [amount], rounded up" (or "rounded down" when `round_up` is false).
    Half { of: &'static Amount, round_up: bool },
    /// "The number of card types among [objects]": each card type ([CR 300.1]) counted once,
    /// however many of the cards have it. Tokens are not cards and count for nothing.
    ///
    /// [CR 300.1]: https://yawgatog.com/resources/magic-rules/#R3001
    CardTypesAmong(&'static Objects),
    /// "Its power", or of several objects, their total power. A power below zero counts as it
    /// is until the result is used (CR 107.1b).
    Power(Objects),
    /// "Its toughness", or their total toughness.
    Toughness(Objects),
    /// "Its mana value" ([CR 202.3]): "The mana value of an object is a number equal to the total
    /// amount of mana in its mana cost, regardless of color." Or their total mana value.
    /// A target this effect has already moved is read as it last was in its previous zone
    /// (CR 608.2h). X in a mana cost counts as zero outside the stack (CR 202.3e).
    ///
    /// [CR 202.3]: https://yawgatog.com/resources/magic-rules/#R2023
    ManaValue(Objects),
    /// "The number of [kind] counters on [objects]".
    Counters(Objects, CounterKind),
    /// "Your life total", "their life total" ([CR 119.1]): "Each player begins the game with a
    /// starting life total of 20." Of several players, their total.
    ///
    /// [CR 119.1]: https://yawgatog.com/resources/magic-rules/#R1191
    Life(Players),
    /// The most any of the players has of an amount, as "an opponent controls more lands
    /// than you" holds the most lands any opponent controls against yours. The amount is
    /// read for each of them in your place: its "you" is that player. Zero with no such
    /// player.
    Most(Players, &'static Amount),
    /// "The number of spells [players] cast this turn", or of several players, their total. A spell
    /// counts from the moment it becomes cast ([CR 601.2i]): "the spell becomes cast." Kept only in
    /// a game with a card that reads it (`vellum_kernel`'s `Count`).
    ///
    /// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
    SpellsCast(Players),
    /// Spells these players have cast since the game began, including countered spells.
    SpellsCastThisGame(Players),
    /// "The number of cards [players] drew this turn", or of several players, their total
    /// ([CR 121.1]): "A player draws a card by putting the top card of their library into their
    /// hand." A draw that was replaced never happened and does not count ([CR 614.6]): "If an event
    /// is replaced, it never happens."
    ///
    /// [CR 121.1]: https://yawgatog.com/resources/magic-rules/#R1211
    /// [CR 614.6]: https://yawgatog.com/resources/magic-rules/#R6146
    CardsDrawn(Players),
    /// "For each other spell that was cast before it this turn", storm's count ([CR 702.40a]):
    /// "When you cast this spell, copy it for each other spell that was cast before it this
    /// turn." Every player's spells count. It is read as a "when you cast" ability triggers
    /// and kept with the trigger, since spells cast after the ability triggered are not
    /// before the spell; in any other ability it is 0. Kept only in a game with a card that
    /// reads it, as [`Amount::SpellsCast`] is.
    ///
    /// [CR 702.40a]: https://yawgatog.com/resources/magic-rules/#R70240a
    SpellsCastBefore,
    /// The total number of counters of this kind the players have.
    PlayerCounters(Players, CounterKind),
    /// "The number of [players] who [condition]", or "for each opponent who lost life this
    /// turn": how many of the players the condition holds for, each read in the place of
    /// "you", as [`Amount::Most`] reads its amount. Kaito, Bane of Nightmares draws a card for
    /// each opponent who lost life this turn
    /// ([`crate::Condition::LostLifeThisTurn`] of [`Players::You`]). Tymna the Weaver reads
    /// the same count with another condition: "the number of opponents that were dealt combat
    /// damage this turn".
    PlayersWho(Players, &'static crate::Condition),
    /// "Your devotion to [color]" ([CR 700.5]): "A player's devotion to [color] is equal to the
    /// number of mana symbols of that color among the mana costs of permanents that player
    /// controls. A player's devotion to [color 1] and [color 2] is equal to the number of mana
    /// symbols among the mana costs of permanents that player controls that are [color 1],
    /// [color 2], or both colors." Each symbol counts once if any of its colors is one of
    /// `colors`, so a hybrid symbol counts toward each of its colors. The mana costs are the
    /// permanents' copiable ones ([CR 700.5a]): "calculated after considering any copy,
    /// control, or text-changing effects but before any other effects". Of several players,
    /// their total. Gray Merchant of Asphodel, Nykthos, Shrine to Nyx and the Theros gods read
    /// it.
    ///
    /// [CR 700.5]: https://yawgatog.com/resources/magic-rules/#R7005
    /// [CR 700.5a]: https://yawgatog.com/resources/magic-rules/#R7005a
    Devotion { players: Players, colors: Colors },
    /// One of two amounts: `then` while the condition holds, else `otherwise`, as "Add {C}. If a
    /// card is exiled with Ugin's Labyrinth, add {C}{C} instead." makes two colorless mana or
    /// one. Gemstone Caverns, Incubation Druid and Ilysian Caryatid make mana this way.
    If {
        condition: &'static crate::Condition,
        then: &'static Amount,
        otherwise: &'static Amount,
    },
    /// "The number of colors of mana spent to cast this spell", what converge spells read (an
    /// ability word, [CR 207.2c]): each of white, blue, black, red and green counted once
    /// however much of it was spent, and colorless mana not at all, as sunburst counts
    /// ([CR 702.44a]): "for each color of mana spent to cast it." A copy of the spell was not
    /// cast and reads 0 ([CR 707.10]): "a copy of a spell isn't cast". Prismatic Ending, Radiant
    /// Flames and Painful Truths read it. Kept only in a game with a card that reads it
    /// (`vellum_kernel`'s `Capability::ColorsSpent`).
    ///
    /// [CR 207.2c]: https://yawgatog.com/resources/magic-rules/#R2072c
    /// [CR 702.44a]: https://yawgatog.com/resources/magic-rules/#R70244a
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    ColorsSpent,
    /// "The amount of mana spent to cast [objects]": the total amount of mana spent to cast
    /// the spell, or the spell that became that permanent, regardless of color. A copy of a
    /// spell was not cast and reads 0 ([CR 707.10]): "a copy of a spell isn't cast". A spell
    /// cast without spending mana (such as for an alternative cost of {0} or under Omniscience)
    /// reads 0. Mockingbird reads it of `Objects::This` as it enters; Lavinia, Azorius Renegade
    /// and Nix read it of the spell being cast or targeted. Kept only in a game with a card
    /// that reads it (`vellum_kernel`'s `Capability::ManaSpent` / `Capability::ManaSpentOnAnySpell`).
    ///
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    ManaSpent(Objects),
    /// The nonnegative value of `of` divided by `by`, rounded down.
    DividedBy { of: &'static Amount, by: u8 },
    /// "For each time its replicate cost was paid", replicate's copy count ([CR 702.56a]):
    /// "When you cast this spell, if a replicate cost was paid for it, copy it for each time
    /// its replicate cost was paid." Recorded on the cast trigger as the spell becomes cast;
    /// in any other ability it is 0.
    ///
    /// [CR 702.56a]: https://yawgatog.com/resources/magic-rules/#R70256a
    TimesReplicated,
    /// "For each time it was kicked", a multikicker spell's or its permanent's count
    /// ([CR 702.33d]): "If a spell has two kicker costs or has multikicker, it may be kicked
    /// multiple times." Gnarlid Colony-style and Everflowing Chalice's "enters with a charge
    /// counter on it for each time it was kicked".
    ///
    /// [CR 702.33d]: https://yawgatog.com/resources/magic-rules/#R70233d
    TimesKicked,
    /// "The number of different powers among [objects]": each power counted once, however
    /// many of the objects have it. Coven ([CR 207.2c], an ability word) compares it for the
    /// creatures its controller controls, as Augur of Autumn and Sigardian Evangel do.
    ///
    /// [CR 207.2c]: https://yawgatog.com/resources/magic-rules/#R2072c
    DifferentPowers(&'static Objects),
    /// "The number of creatures in [player]'s party" ([CR 700.8]): "A player's party consists of
    /// up to one Cleric creature that player controls, up to one Rogue creature they control, up
    /// to one Warrior creature they control, and up to one Wizard creature they control." A
    /// creature with several of those types counts once, for the type that gives the largest
    /// party ([CR 700.8b]). Archpriest of Iona, Tazri, Beacon of Unity and Kabira Outrider read
    /// it.
    ///
    /// [CR 700.8]: https://yawgatog.com/resources/magic-rules/#R7008
    /// [CR 700.8b]: https://yawgatog.com/resources/magic-rules/#R7008b
    Party(Players),
    /// "The number of creatures [objects] devoured" ([CR 702.82b]): "Some objects have
    /// abilities that refer to the number of creatures the permanent devoured. “It devoured”
    /// means “sacrificed as a result of its devour ability as it entered the battlefield.”" A
    /// permanent that devoured nothing, or never had devour, reads 0. Hellkite Hatchling's "if
    /// it devoured a creature" compares it with 1, and Skullmulcher's "draw a card for each
    /// creature it devoured" counts it.
    ///
    /// [CR 702.82b]: https://yawgatog.com/resources/magic-rules/#R70282b
    Devoured(Objects),
    /// The fewest any of the players has of an amount, the mirror of [`Amount::Most`]: the
    /// amount is read for each of them in your place. Shelldock Isle's "if a library has
    /// twenty or fewer cards in it" holds the smallest library against twenty, and
    /// Bloodghast's "as long as an opponent has 10 or less life" holds the lowest life total
    /// among its controller's opponents against ten. Zero with no such player.
    Fewest(Players, &'static Amount),
    /// "Your speed" ([CR 702.179f]): "If that player has no speed, their speed is 0 for the
    /// purpose of an effect that refers to speed." Of several players, their total. Walking
    /// Sarcophagus's max speed compares it with 4, and Point the Way and Samut, the Driving
    /// Force read it.
    ///
    /// [CR 702.179f]: https://yawgatog.com/resources/magic-rules/#R702179f
    Speed(Players),
}

impl Amount {
    /// Whether a cast restriction compares mana value with the lands its prospective caster
    /// controls. The cast filter binds `ThatPlayer` to the caster.
    pub const fn counts_casters_lands(&self) -> bool {
        let Amount::Count(Objects::All {
            zone: crate::Zone::Battlefield,
            filter: crate::Filter::All(filters),
        }) = self
        else {
            return false;
        };
        matches!(
            filters,
            [
                crate::Filter::Types(Types::LAND),
                crate::Filter::Whose(Players::ThatPlayer)
            ] | [
                crate::Filter::Whose(Players::ThatPlayer),
                crate::Filter::Types(Types::LAND)
            ]
        )
    }

    /// Whether this means something only a resolving spell or ability has
    /// ([`Objects::needs_a_resolution`]): its X, or how much an instruction before did.
    pub const fn needs_a_resolution(&self) -> bool {
        match self {
            Amount::Fixed(_) | Amount::TimesReplicated | Amount::TimesKicked => false,
            Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::SpellsCastBefore
            | Amount::ColorsSpent => true,
            Amount::Count(objects)
            | Amount::CardTypesAmong(objects)
            | Amount::DifferentPowers(objects) => objects.needs_a_resolution(),
            Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::DividedBy { of: amount, .. }
            | Amount::Half { of: amount, .. } => amount.needs_a_resolution(),
            Amount::PlayerCounters(players, _)
            | Amount::Life(players)
            | Amount::Devotion { players, .. }
            | Amount::SpellsCast(players)
            | Amount::SpellsCastThisGame(players)
            | Amount::Speed(players)
            | Amount::CardsDrawn(players)
            | Amount::Party(players) => players.needs_a_resolution(),
            Amount::Most(players, amount) | Amount::Fewest(players, amount) => {
                players.needs_a_resolution() || amount.needs_a_resolution()
            }
            Amount::PlayersWho(players, condition) => {
                players.needs_a_resolution() || condition.needs_a_resolution()
            }
            Amount::If {
                condition,
                then,
                otherwise,
            } => {
                condition.needs_a_resolution()
                    || then.needs_a_resolution()
                    || otherwise.needs_a_resolution()
            }
            Amount::Power(objects)
            | Amount::Toughness(objects)
            | Amount::ManaValue(objects)
            | Amount::Counters(objects, _)
            | Amount::ManaSpent(objects)
            | Amount::Devoured(objects) => objects.needs_a_resolution(),
        }
    }
}

impl Amount {
    /// Whether it reads what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        match self {
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent => false,
            Amount::Count(objects)
            | Amount::CardTypesAmong(objects)
            | Amount::DifferentPowers(objects) => objects.names_paid(),
            Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::DividedBy { of: amount, .. }
            | Amount::Half { of: amount, .. } => amount.names_paid(),
            Amount::Life(players)
            | Amount::Devotion { players, .. }
            | Amount::PlayerCounters(players, _)
            | Amount::ThoseOf(players)
            | Amount::SpellsCast(players)
            | Amount::SpellsCastThisGame(players)
            | Amount::Speed(players)
            | Amount::CardsDrawn(players)
            | Amount::Party(players) => players.names_paid(),
            Amount::Most(players, amount) | Amount::Fewest(players, amount) => {
                players.names_paid() || amount.names_paid()
            }
            Amount::PlayersWho(players, condition) => {
                players.names_paid() || condition.names_paid()
            }
            Amount::If {
                condition,
                then,
                otherwise,
            } => condition.names_paid() || then.names_paid() || otherwise.names_paid(),
            Amount::Power(objects)
            | Amount::Toughness(objects)
            | Amount::ManaValue(objects)
            | Amount::Counters(objects, _)
            | Amount::ManaSpent(objects)
            | Amount::Devoured(objects) => objects.names_paid(),
        }
    }
}
