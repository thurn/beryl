//! Replacement effects a static ability makes: what event they replace and what happens
//! instead.

use crate::Amount;
use crate::cost::CostPart;
use crate::counter::CounterKind;
use crate::effect::Players;
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::ExceptIx;
use crate::prompt::Purpose;

/// A replacement effect of a static ability
/// ([CR 614.1](https://yawgatog.com/resources/magic-rules/#R6141)): "Some continuous effects
/// are replacement effects." It is what it replaces ([`Replaced`]) and what happens instead
/// ([`Rewrite`]). Whether it applies at a given moment is also its ability's
/// [`condition`](crate::Ability::condition), and a [`Rewrite::Instead`] is its ability's
/// [`body`](crate::Ability::body).
///
/// The engine applies the pairs it has code for and refuses the rest when it builds a game's
/// card table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Replacement {
    pub replaces: Replaced,
    pub rewrite: Rewrite,
}

impl Replacement {
    /// No replacement: the ability is of another kind.
    pub const NONE: Replacement = Replacement {
        replaces: Replaced::None,
        rewrite: Rewrite::None,
    };

    /// "This enters tapped."
    pub const ENTERS_TAPPED: Replacement = Replacement::this_enters(Rewrite::EntersTapped);

    /// "This enters prepared" (see CR 723.3a).
    pub const ENTERS_PREPARED: Replacement = Replacement::this_enters(Rewrite::EntersPrepared);

    /// If you would begin your turn while this permanent is tapped, you may skip that turn
    /// instead. If you do, untap this permanent.
    pub const SKIP_TURN_TO_UNTAP: Replacement = Replacement {
        replaces: Replaced::BeginTurn,
        rewrite: Rewrite::MaySkipTurnToUntap,
    };

    /// A replacement of how the permanent with the ability enters.
    pub const fn this_enters(rewrite: Rewrite) -> Replacement {
        Replacement {
            replaces: Replaced::ThisEnters,
            rewrite,
        }
    }

    /// "This enters tapped unless you control N or fewer other lands." (Seachrome Coast)
    pub const fn enters_tapped_unless_few_lands(n: u8) -> Replacement {
        Replacement::this_enters(Rewrite::EntersTappedUnlessFewLands(n))
    }

    /// "This enters tapped unless you control N or more other [permanents the filter
    /// accepts]" (Mystic Sanctuary), or with N of one, "unless you control a [permanent the
    /// filter accepts]" (Castle Vantress). The filter is read for the entering permanent's
    /// controller and need not say "you control".
    pub const fn enters_tapped_unless_you_control(n: u8, filter: &'static Filter) -> Replacement {
        Replacement::this_enters(Rewrite::EntersTappedUnlessYouControl(n, filter))
    }

    /// "As this enters, you may pay N life. If you don't, it enters tapped." (Soporific
    /// Springs)
    pub const fn enters_tapped_unless_pay_life(n: u8) -> Replacement {
        Replacement::this_enters(Rewrite::EntersTappedUnlessPayLife(n))
    }

    /// "If this would enter, [cost] instead. If you do, put this onto the battlefield. If you
    /// don't, put it into its owner's graveyard." (Lotus Vale, Scorched Ruins: "sacrifice two
    /// untapped lands"). Its controller pays the cost if they can, and it never enters if they
    /// can't. The cost is the discard of cards from their hand or the sacrifice of permanents
    /// they control, a number of them that a filter accepts: the engine's card table refuses any
    /// other.
    pub const fn enters_unless(cost: &'static CostPart) -> Replacement {
        Replacement::this_enters(Rewrite::EntersUnless { cost, may: false })
    }

    /// "If this would enter, you may [cost] instead. If you do, put this onto the battlefield.
    /// If you don't, put it into its owner's graveyard." (Mox Diamond: "discard a land card").
    /// As [`Replacement::enters_unless`], but its controller may decline to pay.
    pub const fn enters_unless_you_may(cost: &'static CostPart) -> Replacement {
        Replacement::this_enters(Rewrite::EntersUnless { cost, may: true })
    }

    /// "This enters with N [kind] counters on it" (Dark Depths), or "with X [kind] counters"
    /// (Chalice of the Void, Walking Ballista), a replacement effect
    /// ([CR 614.1c]): "Effects that read '[This permanent] enters with . . . ,' 'As [this
    /// permanent] enters . . . ,' or '[This permanent] enters as . . . ' are replacement
    /// effects." A permanent that becomes a copy of it without entering does not get them.
    /// X is the X of the spell that became the permanent, and zero for a permanent that was
    /// not cast ([CR 107.3m]): "the value of X for that ability is the same as the value of X
    /// for that spell". The amount may also count the cards exiled with it, which as it
    /// enters are the cards exiled to pay the cost of the spell that became it (Murktide
    /// Regent's "for each instant and sorcery card exiled with it"; see [CR 607.2q]). The
    /// amount is [`Amount::Fixed`], [`Amount::X`] or [`Amount::Count`] of
    /// [`crate::Objects::ExiledWithThis`], directly or through
    /// [`crate::Objects::Matching`]: the card table refuses any other.
    ///
    /// [CR 614.1c]: https://yawgatog.com/resources/magic-rules/#R6141c
    /// [CR 107.3m]: https://yawgatog.com/resources/magic-rules/#R1073m
    /// [CR 607.2q]: https://yawgatog.com/resources/magic-rules/#R6072q
    pub const fn enters_with_counters(kind: CounterKind, n: &'static Amount) -> Replacement {
        Replacement::this_enters(Rewrite::EntersWithCounters(kind, n))
    }

    /// Devour N [quality] ([`Rewrite::Devour`]): "As this enters, you may sacrifice any number
    /// of [permanents `filter` accepts]. It enters with N +1/+1 counters on it for each one
    /// sacrificed this way." A card with devour [quality] keeps it in a static and hands it to
    /// [`crate::Ability::devour_filtered`]; plain devour is [`crate::Ability::devour`].
    pub const fn devour(per: u8, filter: &'static Filter) -> Replacement {
        Replacement::this_enters(Rewrite::Devour { per, filter })
    }

    /// "As this enters, choose a color" (or a creature type, or a card name)
    /// ([CR 614.12a](https://yawgatog.com/resources/magic-rules/#R61412a)): "If a replacement
    /// effect that modifies how a permanent enters the battlefield requires a choice, that
    /// choice is made before the permanent enters the battlefield." The permanent remembers
    /// the value for as long as it stays.
    pub const fn choose_as_enters(kind: ChosenKind) -> Replacement {
        Replacement::this_enters(Rewrite::Choose(kind, None))
    }

    /// "As this enters, choose a nonland card name": a card name, offered only among the names
    /// of cards `among` accepts, as Meddling Mage and Nevermore say. The permanent remembers
    /// the name for as long as it stays ([`Replacement::choose_as_enters`]).
    pub const fn choose_name_as_enters_among(among: &'static Filter) -> Replacement {
        Replacement::this_enters(Rewrite::Choose(ChosenKind::CardName, Some(among)))
    }

    /// "You may have this enter as a copy of any [permanent the filter accepts] on the
    /// battlefield", "except [the exception at `except` of the face's list]"
    /// ([CR 707.9]): "Copy effects may include modifications or exceptions to the copying
    /// process." It becomes a copy as it enters ([CR 707.5]): "It doesn't enter the
    /// battlefield, and then become a copy of that permanent." Such an effect is applied
    /// before the other replacements of entering ([CR 616.1c]): "If any of the replacement
    /// and/or prevention effects would cause an object to become a copy of another object as
    /// it enters the battlefield, one of them must be chosen." The permanent is chosen, not
    /// targeted ([CR 115.10a]): "Unless that object or player is identified by the word
    /// 'target' in the text of that spell or ability, or the rule for that keyword ability,
    /// it's not a target." Its controller may choose none.
    ///
    /// [CR 707.9]: https://yawgatog.com/resources/magic-rules/#R7079
    /// [CR 707.5]: https://yawgatog.com/resources/magic-rules/#R7075
    /// [CR 616.1c]: https://yawgatog.com/resources/magic-rules/#R6161c
    /// [CR 115.10a]: https://yawgatog.com/resources/magic-rules/#R11510a
    pub const fn enter_as_copy(of: &'static Filter, except: Option<ExceptIx>) -> Replacement {
        Replacement::this_enters(Rewrite::EnterAsCopy { of, except })
    }

    /// "If [players] would draw a card, [the ability's body] instead."
    pub const fn draws(players: Players) -> Replacement {
        Replacement {
            replaces: Replaced::Draw(players, Draws::Each),
            rewrite: Rewrite::Instead,
        }
    }

    /// "If [players] would draw a card except the first one they draw in each of their draw
    /// steps, [the ability's body] instead." In the body, "that player" is the player who
    /// would draw.
    pub const fn draws_except_first_in_draw_step(players: Players) -> Replacement {
        Replacement {
            replaces: Replaced::Draw(players, Draws::ExceptFirstInDrawStep),
            rewrite: Rewrite::Instead,
        }
    }

    /// "If [players] would draw one or more cards, they draw that many cards plus N instead."
    pub const fn draws_plus(players: Players, n: u8) -> Replacement {
        Replacement {
            replaces: Replaced::DrawOfAny(players),
            rewrite: Rewrite::Plus(n),
        }
    }

    /// Dredge N ([CR 702.52a]): "Dredge is a static ability that functions only while the
    /// card with dredge is in a player's graveyard. 'Dredge N' means 'As long as you have at
    /// least N cards in your library, if you would draw a card, you may instead mill N cards
    /// and return this card from your graveyard to your hand.'"
    ///
    /// [CR 702.52a]: https://yawgatog.com/resources/magic-rules/#R70252a
    pub const fn dredge(n: u8) -> Replacement {
        Replacement {
            replaces: Replaced::Draw(Players::You, Draws::Each),
            rewrite: Rewrite::Dredge(n),
        }
    }

    /// "If [objects] would be put into [zone] from anywhere, put it into [instead] instead":
    /// "If a card or token would be put into a graveyard from anywhere, exile it instead."
    pub const fn put_into(objects: &'static Filter, zone: Zone, instead: Zone) -> Replacement {
        Replacement {
            replaces: Replaced::PutInto(objects, zone),
            rewrite: Rewrite::ToZone(instead),
        }
    }

    /// Redirects a move and puts one counter on the object in its new zone.
    pub const fn put_into_with_counter(
        objects: &'static Filter,
        zone: Zone,
        instead: Zone,
        kind: CounterKind,
    ) -> Replacement {
        Replacement {
            replaces: Replaced::PutInto(objects, zone),
            rewrite: Rewrite::ToZoneWithCounter(instead, kind),
        }
    }

    /// "If [this card] would be put into [zone] from anywhere, reveal [this card] and shuffle
    /// it into its owner's library instead" ([`Replaced::ThisPutInto`],
    /// [`Rewrite::RevealAndShuffleIntoLibrary`]), as Darksteel Colossus, Blightsteel
    /// Colossus, Progenitus, Legacy Weapon and Nexus of Fate say of a graveyard. "From
    /// anywhere" names every zone ([CR 113.6b]): "An ability that states which zones it
    /// functions in functions only from those zones." So a card writes
    /// `Ability::replacing(&Replacement::this_shuffled_instead(Zone::Graveyard)).everywhere()`.
    /// Nexus of Fate's ruling: it applies "if it would be put into a graveyard in any way,
    /// including while it's resolving".
    ///
    /// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
    pub const fn this_shuffled_instead(zone: Zone) -> Replacement {
        Replacement {
            replaces: Replaced::ThisPutInto(zone),
            rewrite: Rewrite::RevealAndShuffleIntoLibrary,
        }
    }

    /// "If [objects] would enter and it wasn't cast, put it into [instead] instead": "If a
    /// nontoken creature would enter and it wasn't cast, exile it instead."
    pub const fn enters_not_cast(objects: &'static Filter, instead: Zone) -> Replacement {
        Replacement {
            replaces: Replaced::Enters {
                objects,
                not_cast: true,
            },
            rewrite: Rewrite::ToZone(instead),
        }
    }

    /// "Prevent all damage that would be dealt to [players]" (Glacial Chasm, Solitary
    /// Confinement), "you" being the permanent's controller.
    pub const fn prevents_damage_to(players: Players) -> Replacement {
        Replacement {
            replaces: Replaced::DamageTo(players),
            rewrite: Rewrite::PreventAll,
        }
    }

    /// "If a source would deal damage to a permanent or player, it deals [N times] that damage
    /// to that permanent or player instead." (Furnace of Rath)
    pub const fn multiplies_damage(n: u8) -> Replacement {
        Replacement {
            replaces: Replaced::Damage,
            rewrite: Rewrite::Multiply(n),
        }
    }

    /// "If an effect would create one or more tokens under [players'] control, it creates
    /// [rewrite] instead." (Parallel Lives)
    pub const fn tokens_created(players: Players, rewrite: Rewrite) -> Replacement {
        Replacement {
            replaces: Replaced::Tokens { players },
            rewrite,
        }
    }

    /// "If one or more [kind] counters would be put on [a permanent the filter accepts], [rewrite]
    /// instead", with `kind` `None` for counters of any kind. With `only_effects`, only counters
    /// an effect puts: "If an effect would put one or more counters on a permanent you
    /// control" (Doubling Season), and not those of a cost such as a loyalty ability's.
    /// Hardened Scales has `only_effects` false. When two replacements of the same counters
    /// rewrite the number differently, the controller of the permanent chooses which applies
    /// first, whoever controls their sources (see CR 616.1).
    pub const fn counters_put(
        objects: &'static Filter,
        kind: Option<CounterKind>,
        only_effects: bool,
        rewrite: Rewrite,
    ) -> Replacement {
        Replacement {
            replaces: Replaced::Counters {
                objects,
                kind,
                only_effects,
            },
            rewrite,
        }
    }
}

/// The event a replacement effect replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Replaced {
    /// No event.
    None,
    /// The permanent with the ability entering the battlefield
    /// ([CR 614.1c](https://yawgatog.com/resources/magic-rules/#R6141c)): "Effects that read
    /// '[This permanent] enters with . . . ,' 'As [this permanent] enters . . . ,' or '[This
    /// permanent] enters as . . . ' are replacement effects."
    /// ([CR 614.12](https://yawgatog.com/resources/magic-rules/#R61412)): "Some replacement
    /// effects modify how a permanent enters the battlefield. ... Such effects may come from
    /// the permanent itself if they affect only that permanent".
    ThisEnters,
    /// A card drawn by these players, "you" being the permanent's controller
    /// ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects that use the
    /// word 'instead' are replacement effects." It applies even to a draw from an empty
    /// library ([CR 121.6a](https://yawgatog.com/resources/magic-rules/#R1216a)): "An effect
    /// that replaces a card draw is applied even if no cards could be drawn because there are
    /// no cards in the affected player's library." Which of their draws it replaces is
    /// [`Draws`].
    Draw(Players, Draws),
    /// An object the filter accepts, read for the permanent's controller, being put into a
    /// zone from any zone.
    PutInto(&'static Filter, Zone),
    /// An object the filter accepts entering the battlefield from any zone, other than the
    /// permanent with the ability. The filter is read for the permanent's controller and asked
    /// of the object as it would exist on the battlefield
    /// ([CR 614.12](https://yawgatog.com/resources/magic-rules/#R61412)): "To determine which
    /// replacement effects apply and how they apply, check the characteristics of the
    /// permanent as it would exist on the battlefield". With `not_cast`, only an object that
    /// is not the permanent a resolving spell becomes ("and it wasn't cast").
    Enters {
        objects: &'static Filter,
        not_cast: bool,
    },
    /// The controller of this permanent beginning their turn.
    BeginTurn,
    /// Damage a source would deal to a permanent or a player, whichever the source and the
    /// recipient ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects
    /// that use the word 'instead' are replacement effects."
    Damage,
    /// Damage any source would deal to these players, "you" being the permanent's controller.
    /// With [`Rewrite::PreventAll`], a prevention effect
    /// ([CR 615.1a](https://yawgatog.com/resources/magic-rules/#R6151a)): "Effects that use
    /// the word “prevent” are prevention effects."
    DamageTo(Players),
    /// One or more tokens an effect would create under the control of `players`, "you" being
    /// the permanent's controller
    /// ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects that use the
    /// word 'instead' are replacement effects."
    Tokens { players: Players },
    /// One or more counters of `kind` (of any kind with `None`) being put on a permanent the
    /// filter accepts, read for the permanent with the ability's controller. With
    /// `only_effects`, only counters an effect puts: not those of a cost (a loyalty ability's)
    /// or of a turn-based action (a Saga's lore counter as its controller's precombat main phase
    /// begins) ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)): "Effects that
    /// use the word 'instead' are replacement effects."
    Counters {
        objects: &'static Filter,
        kind: Option<CounterKind>,
        only_effects: bool,
    },
    /// An instruction for these players to draw one or more cards, before its individual
    /// draws (see CR 121.2a).
    DrawOfAny(Players),
    /// The card the ability is on being discarded, from its owner's hand: madness's first
    /// ability ([CR 702.35a](https://yawgatog.com/resources/magic-rules/#R70235a)): "If a
    /// player would discard this card, that player discards it, but exiles it instead of
    /// putting it into their graveyard", as Fiery Temper and Anje's Ravager's cards say.
    Discarded,
    /// The object with the ability being put into this zone from any zone: "If [this card]
    /// would be put into a graveyard from anywhere" ([`Replacement::this_shuffled_instead`]).
    /// It applies to that object only, in each zone its ability works in
    /// ([`crate::Ability::zones`]), and a copy of it applies to the copy alone.
    ThisPutInto(Zone),
}

impl crate::Ability {
    /// Whether it replaces the move of the object it is on into a zone, from wherever it works
    /// ([`Replaced::ThisPutInto`]): a move reads it of the moving object in any zone.
    #[inline]
    pub const fn replaces_own_move(&self) -> bool {
        matches!(
            self.replacement(),
            Some(Replacement {
                replaces: Replaced::ThisPutInto(_),
                ..
            })
        )
    }

    /// Whether it replaces draws ([`Replaced::Draw`]). In its body, "that player"
    /// ([`crate::Players::ThatPlayer`]) is the player who would draw.
    #[inline]
    pub const fn replaces_draws(&self) -> bool {
        matches!(
            self.replacement(),
            Some(Replacement {
                replaces: Replaced::Draw(..),
                ..
            })
        )
    }
}

/// Which of a player's draws a replacement or triggered ability listens for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Draws {
    /// Every card drawn, or every would-be draw for a replacement effect.
    Each,
    /// Every card but the first one they draw in each of their draw steps
    /// ([CR 504.1](https://yawgatog.com/resources/magic-rules/#R5041)): "First, the active
    /// player draws a card." A draw that was replaced was never made, so the first card they
    /// do draw in their draw step is that first one.
    ExceptFirstInDrawStep,
    /// Only the player's `n`th card drawn this turn, counting from 1: "your third card each
    /// turn". A draw that was replaced was never made (see
    /// [CR 614.6](https://yawgatog.com/resources/magic-rules/#R6146)): "If an event is
    /// replaced, it never happens." So it is not counted, and the next card they do draw is
    /// the one it would have been. Of a draw of several cards, only the `n`th
    /// ([CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212)): "If a player is
    /// instructed to draw multiple cards, that player performs that many individual card
    /// draws."
    Nth(u8),
}

/// What a replacement effect has happen instead of the event it replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rewrite {
    /// Nothing.
    None,
    /// The object is put into this zone instead ("exile it instead").
    ToZone(Zone),
    /// The object goes to this zone instead with one counter on it.
    ToZoneWithCounter(Zone, CounterKind),
    /// It enters tapped.
    EntersTapped,
    /// It enters tapped unless its controller controls N or fewer other lands.
    EntersTappedUnlessFewLands(u8),
    /// It enters tapped unless its controller controls N or more permanents that the filter
    /// accepts, read for that controller. It checks as the permanent enters, before it is on
    /// the battlefield, so every permanent it counts is another one, and a permanent entering
    /// at the same time is not counted.
    EntersTappedUnlessYouControl(u8, &'static Filter),
    /// As it would enter, its controller pays `cost` instead, or may if `may`; if they don't
    /// or can't, it is put into its owner's graveyard and never enters
    /// ([`Replacement::enters_unless`]).
    EntersUnless { cost: &'static CostPart, may: bool },
    /// Its controller may pay N life as it enters; if they don't, it enters tapped. Whoever
    /// puts it onto the battlefield asks its controller first.
    EntersTappedUnlessPayLife(u8),
    /// It enters with an amount of counters of a kind on it
    /// ([`Replacement::enters_with_counters`]).
    EntersWithCounters(CounterKind, &'static Amount),
    /// While this permanent is tapped, its controller may skip the turn to untap it.
    MaySkipTurnToUntap,
    /// The ability's [`body`](crate::Ability::body) happens instead.
    Instead,
    /// Dredge N ([`Replacement::dredge`]): its owner may mill N cards instead of drawing, if
    /// their library has at least N, and the card returns from their graveyard to their
    /// hand. It works only from its owner's graveyard and is optional, so it is a choice even
    /// when it is the only replacement of the draw.
    Dredge(u8),
    /// Its controller chooses a value of this kind as it enters, which the permanent
    /// remembers ([`Replacement::choose_as_enters`]). With a filter, the kind is a card name
    /// and only the names of cards the filter accepts are offered
    /// ([`Replacement::choose_name_as_enters_among`]).
    Choose(ChosenKind, Option<&'static Filter>),
    /// Multiplies the replaced number by N, whatever it counts (damage dealt, tokens created or
    /// counters placed): "twice that many" or "double that damage" is 2.
    Multiply(u8),
    /// Adds N to the replaced number (tokens created or counters placed): "that many plus one"
    /// is 1.
    Plus(u8),
    /// "You may have this enter as a copy of [a permanent the filter accepts] on the
    /// battlefield", with the exception at `except` of the face's list
    /// ([`crate::Face::excepts`]) if it has one ([`Replacement::enter_as_copy`]).
    EnterAsCopy {
        of: &'static Filter,
        except: Option<ExceptIx>,
    },
    /// Gives an entering permanent its prepared designation (see CR 723.3a).
    EntersPrepared,
    /// Prevents all of the damage ([`Replaced::DamageTo`]): "Prevent all damage that would be
    /// dealt to you." Damage that can't be prevented is still dealt (see CR 615.12).
    PreventAll,
    /// Madness's discard ([`Replaced::Discarded`]): the card is discarded but put into exile
    /// rather than its owner's graveyard, and madness's triggered ability triggers
    /// ([CR 702.35a](https://yawgatog.com/resources/magic-rules/#R70235a)): "that player
    /// discards it, but exiles it instead of putting it into their graveyard".
    Madness,
    /// Sunburst ([CR 702.44a]): "Sunburst is a static ability that functions as an object is
    /// entering the battlefield. “Sunburst” means “If this object is entering as a creature,
    /// ignoring any type-changing effects that would affect it, it enters with a +1/+1 counter
    /// on it for each color of mana spent to cast it. Otherwise, it enters with a charge
    /// counter on it for each color of mana spent to cast it.”" Only the permanent a resolving
    /// spell becomes counts any color ([CR 702.44b]): "Sunburst adds counters only if the
    /// object with sunburst is entering the battlefield from the stack as a resolving spell".
    /// Pentad Prism, Arcbound Wanderer, Engineered Explosives and Etched Oracle have it.
    ///
    /// [CR 702.44a]: https://yawgatog.com/resources/magic-rules/#R70244a
    /// [CR 702.44b]: https://yawgatog.com/resources/magic-rules/#R70244b
    Sunburst,
    /// Devour `per` ([CR 702.82a]), of the permanents `filter` accepts: devour [quality]
    /// ([CR 702.82c]): "“Devour [quality] N” means “As this object enters, you may sacrifice
    /// any number of [quality] permanents. This permanent enters with N +1/+1 counters on it
    /// for each permanent sacrificed this way.”" `Filter::Types(Types::CREATURE)` is plain
    /// devour. The number sacrificed is what the permanent "devoured"
    /// ([CR 702.82b], [`crate::Amount::Devoured`]). Mycoloth and Thromok the Insatiable have
    /// devour, Caprichrome has devour artifact and Feasting Hobbit has devour Food.
    ///
    /// [CR 702.82a]: https://yawgatog.com/resources/magic-rules/#R70282a
    /// [CR 702.82b]: https://yawgatog.com/resources/magic-rules/#R70282b
    /// [CR 702.82c]: https://yawgatog.com/resources/magic-rules/#R70282c
    Devour { per: u8, filter: &'static Filter },
    /// The object is revealed and shuffled into its owner's library instead
    /// ([`Replacement::this_shuffled_instead`]). It is revealed only from a zone where its
    /// owner alone could see it ([CR 701.20a]): "To reveal a card, show that card to all
    /// players for a brief time." Its owner shuffles once after the move, however many cards
    /// of one move went there this way.
    ///
    /// [CR 701.20a]: https://yawgatog.com/resources/magic-rules/#R70120a
    RevealAndShuffleIntoLibrary,
}

impl Rewrite {
    /// Whether this rewrite of a permanent's own entering asks its controller a question as
    /// the permanent enters: a value to choose, a permanent to copy, whether to pay a cost, or
    /// which permanents to devour. Every place that decides whether an entering permanent may
    /// ask reads this one list, so a new entering choice cannot be missed by one of them.
    pub const fn asks_as_enters(&self) -> bool {
        matches!(
            self,
            Rewrite::Choose(..)
                | Rewrite::EnterAsCopy { .. }
                | Rewrite::EntersUnless { .. }
                | Rewrite::Devour { .. }
        )
    }
}

/// The kind of value a permanent chooses as it enters ([`Rewrite::Choose`]): one entry of a
/// catalog, asked in the catalog prompt shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChosenKind {
    /// One of the five colors ([CR 105.4](https://yawgatog.com/resources/magic-rules/#R1054)):
    /// "If a player is asked to choose a color, they must choose one of the five colors."
    Color,
    /// A creature type ([CR 205.3e](https://yawgatog.com/resources/magic-rules/#R2053e)): "If
    /// an effect instructs a player to choose a subtype, that player must choose one, and
    /// only one, existing subtype".
    CreatureType,
    /// A card name ([CR 201.4](https://yawgatog.com/resources/magic-rules/#R2014)): "If an
    /// effect instructs a player to choose a card name, the player must choose the name of a
    /// card in the Oracle card reference."
    CardName,
    /// A color word or a basic land type, as a text-changing effect names them
    /// ([`crate::TextWord`]): "replacing all instances of one color word with another or one
    /// basic land type with another". No permanent chooses one as it enters.
    Word,
}

impl ChosenKind {
    /// The purpose the choice is asked with.
    pub const fn purpose(self) -> Purpose {
        match self {
            ChosenKind::Color => Purpose::Color,
            ChosenKind::CreatureType => Purpose::CreatureType,
            ChosenKind::CardName => Purpose::CardName,
            ChosenKind::Word => Purpose::ReplaceWord,
        }
    }

    /// The kind a question with `purpose` asks for, if it asks for a chosen value.
    pub const fn of_purpose(purpose: Purpose) -> Option<ChosenKind> {
        match purpose {
            Purpose::Color | Purpose::ManaColor => Some(ChosenKind::Color),
            Purpose::CreatureType => Some(ChosenKind::CreatureType),
            Purpose::CardName | Purpose::CardNameOfKind => Some(ChosenKind::CardName),
            Purpose::ReplaceWord | Purpose::NewWord => Some(ChosenKind::Word),
            Purpose::Priority
            | Purpose::Proliferate
            | Purpose::CommandZone
            | Purpose::Learn
            | Purpose::Fabricate
            | Purpose::Pair
            | Purpose::Repeat
            | Purpose::Target
            | Purpose::Retarget
            | Purpose::ChangeTarget
            | Purpose::RingBearer
            | Purpose::Choose
            | Purpose::EnterAsCopy
            | Purpose::Discard
            | Purpose::Cleanup
            | Purpose::PutOnBottom
            | Purpose::LegendRule
            | Purpose::Look
            | Purpose::Search
            | Purpose::Untap
            | Purpose::ManifestDread
            | Purpose::ExileCost
            | Purpose::ExileOtherCost
            | Purpose::ReturnToHandCost
            | Purpose::CombatDamage
            | Purpose::TriggerOrder
            | Purpose::Scry
            | Purpose::Surveil
            | Purpose::Arrange
            | Purpose::PutBack
            | Purpose::May
            | Purpose::MaySearch
            | Purpose::MayDraw
            | Purpose::MayShuffle
            | Purpose::Room
            | Purpose::Dungeon
            | Purpose::Move
            | Purpose::Fateseal
            | Purpose::TopOrBottom
            | Purpose::Mutate
            | Purpose::Miracle
            | Purpose::Explore
            | Purpose::PayCounters
            | Purpose::PayAnyCounters
            | Purpose::MayPay
            | Purpose::UnlessPays
            | Purpose::UnlessPaysLife
            | Purpose::PayLife
            | Purpose::X
            | Purpose::PlayOrDraw
            | Purpose::Mulligan
            | Purpose::CastOffer
            | Purpose::Act
            | Purpose::DivideDamage
            | Purpose::DistributeCounters
            | Purpose::Mana
            | Purpose::Crew
            | Purpose::Saddle
            | Purpose::Station
            | Purpose::Waterbend
            | Purpose::Convoke
            | Purpose::Improvise
            | Purpose::Delve
            | Purpose::Attack
            | Purpose::Block
            | Purpose::EnterOrder
            | Purpose::PileOrder
            | Purpose::Replace
            | Purpose::Wish
            | Purpose::Companion
            | Purpose::OpeningHand
            | Purpose::Modes
            | Purpose::Sacrifice
            | Purpose::PhyrexianCost
            | Purpose::Replicate
            | Purpose::Multikicker
            | Purpose::Splice
            | Purpose::Madness
            | Purpose::Fight
            | Purpose::KeepByType
            | Purpose::TakeByType
            | Purpose::Blight
            | Purpose::CostChoice => None,
        }
    }
}
