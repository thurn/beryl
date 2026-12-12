//! References: which objects and which players an instruction means.

use crate::cost::CostAction;
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::SpecIx;

/// Which objects: none, one or several
/// ([CR 109.1](https://yawgatog.com/resources/magic-rules/#R1091)): "An object is an ability
/// on the stack, a card, a copy of a card, a token, a spell, a permanent, or an emblem."
///
/// An instruction acts on each of them. One that has left the zone the instruction expects
/// it in is not acted on, but what the effect needs to know of it is still known
/// ([CR 608.2h](https://yawgatog.com/resources/magic-rules/#R6082h)): "if it's no longer in
/// that zone, or if the effect has moved it from a public zone to a hidden zone, the effect
/// uses the object's last known information."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Objects {
    /// The object the ability is on, or the spell itself: "this creature", "this spell"
    /// ([CR 201.5](https://yawgatog.com/resources/magic-rules/#R2015)): "Text that refers to
    /// the object it's on by name means just that particular object".
    This,
    /// What was chosen for the `n`th instance of the word "target", counting from 0
    /// ([CR 115.1](https://yawgatog.com/resources/magic-rules/#R1151)): "The targets are
    /// object(s) and/or player(s) the spell or ability will affect." Only those still legal
    /// ([CR 608.2b](https://yawgatog.com/resources/magic-rules/#R6082b)): "A target that's no
    /// longer in the zone it was in when it was targeted is illegal."
    Target(SpecIx),
    /// The object this one is attached to: "enchanted creature", "equipped creature"
    /// ([CR 303.4b](https://yawgatog.com/resources/magic-rules/#R3034b)): "The object or
    /// player an Aura is attached to is called enchanted." Nothing while this is attached to
    /// nothing, or is no longer on the battlefield.
    AttachedTo,
    /// What the instruction before acted on: "it", "them", "that card", "those tokens" (the
    /// [module](crate::effect) says which instruction that is).
    Those,
    /// The card an [`crate::Effect::RevealUntil`] stopped at, the last of [`Objects::Those`]:
    /// "that card" in "reveal cards from the top of your library until you reveal a basic land
    /// card. Put that card into your hand". Nothing after any other instruction, and nothing
    /// when no revealed card matched.
    LastOfThose,
    /// "That card", "it": the one object an [`crate::Effect::ForEachObject`] is being done for,
    /// as [`Players::ThatPlayer`] is the player of an [`crate::Effect::ForEachPlayer`]. Nothing
    /// outside one.
    Each,
    /// What the ability's trigger event was about: "that card", "that spell", "that creature"
    /// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)): "Whenever a game
    /// event or game state matches a triggered ability's trigger event, that ability
    /// automatically triggers." The object as the event left it: one that has changed zones
    /// since is a new object
    /// ([CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)), and this is nothing.
    TriggeredOn,
    /// [`Objects::TriggeredOn`] while it is in its owner's `zone`: "that card from your
    /// graveyard". A discarded card that a replacement effect put somewhere else
    /// ([CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)) is not in the
    /// graveyard, and this is nothing.
    TriggeredOnIn(Zone),
    /// "The cards exiled with this": those in exile that an ability of this object exiled,
    /// linked to it ([`crate::Effect::ExileLinked`];
    /// [CR 607.2a](https://yawgatog.com/resources/magic-rules/#R6072a)): "The second ability
    /// refers only to cards in the exile zone that were put there as a result of an
    /// instruction to exile them in the first ability." Known whether or not this is still
    /// where it was.
    ExiledWithThis,
    /// The top `count` cards of each named player's library.
    LibraryTop {
        players: &'static Players,
        count: u8,
    },
    /// Objects in the set except those the preceding instruction acted on.
    ExceptThose(&'static Objects),
    /// The members of a set that pass a filter, read for the ability's controller: "a
    /// creature card from among them" of the cards just revealed from the top of a library,
    /// so a creature card below them is not among the choices.
    Matching(&'static Objects, Filter),
    /// "That creature" of an Aura that put a creature onto the battlefield: the permanents an
    /// ability of this object put there and said so ([`crate::effect::PutOnto::linked`]), as
    /// Animate Dead's delayed ability sacrifices. Known whether or not this is still where it
    /// was, as long as no new object has arrived in its place.
    PutOntoBattlefieldWithThis,
    /// "Each creature that convoked it": the creatures on the battlefield that were tapped to
    /// pay for this spell's convoke cost ([CR 702.51a]): "For each colored mana in this spell's
    /// total cost, you may tap an untapped creature of that color you control rather than pay
    /// that mana. For each generic mana in this spell's total cost, you may tap an untapped
    /// creature you control rather than pay that mana." Known whether or not this permanent is
    /// still on the battlefield; a creature that left the battlefield is no longer among them.
    ///
    /// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
    Convoked,
    /// "Cards in your hand drawn this turn": the cards in the named players' hands that they
    /// drew this turn ([CR 121.1]): "A player draws a card by putting the top card of their
    /// library into their hand." A card put into a hand any other way was not drawn, and one
    /// that left the hand and came back is a new object (CR 400.7) that was never drawn.
    ///
    /// [CR 121.1]: https://yawgatog.com/resources/magic-rules/#R1211
    DrawnThisTurn(&'static Players),
    /// The objects a delayed triggered ability carries from the effect that created it
    /// ([`crate::Effect::Delay`]): "that card" in "return that card to the battlefield at the
    /// beginning of the next end step". Each object must still be where it was when the delayed
    /// ability was created
    /// ([CR 603.7c](https://yawgatog.com/resources/magic-rules/#R6037c)): "if that object is
    /// no longer in the zone it's expected to be in at the time the delayed triggered ability
    /// resolves, the ability won't affect it."
    Carried,
    /// The carried objects the delayed triggered ability's controller still controls.
    CarriedYouControl,
    /// Every object in a zone that passes a filter, read for the ability's controller: "all
    /// creatures", "each artifact you control", "the cards in your graveyard". An effect
    /// means permanents unless it says otherwise
    /// ([CR 609.2](https://yawgatog.com/resources/magic-rules/#R6092)), so the zone is said.
    All { zone: Zone, filter: Filter },
    /// The cards in a zone each player has one of, of the players named, that pass a filter:
    /// "target opponent's hand", "a nonland card from it", "that player's graveyard"
    /// ([CR 400.1](https://yawgatog.com/resources/magic-rules/#R4001)): "Each player has their
    /// own library, hand, and graveyard." On the battlefield this selects permanents the
    /// named players control. The filter is read for the ability's controller.
    InZoneOf {
        zone: Zone,
        players: &'static Players,
        filter: Filter,
    },
    /// Every card in several zones of these players, as one set: "their hand and
    /// graveyard". Zones each player has one of
    /// ([CR 400.1](https://yawgatog.com/resources/magic-rules/#R4001)): "Each player has
    /// their own library, hand, and graveyard." One zone is [`Objects::InZoneOf`].
    CardsIn {
        players: &'static Players,
        zones: &'static [Zone],
    },
    /// Every card that isn't on the battlefield, every spell and every permanent that passes
    /// a filter, read for the ability's controller: "all cards that aren't on the
    /// battlefield, spells, and permanents", in every zone at once. Only a static ability's
    /// continuous effect says it ([`crate::LayerSpec::affected`]), and that effect applies
    /// to an object wherever it is ([CR 611.3b]): "The effect applies at all times that the
    /// permanent generating it is on the battlefield or the object generating it is in the
    /// appropriate zone." The filter reads "you control" of a card that isn't a permanent or
    /// spell as "you own" ([CR 108.4a]): "If anything asks for the controller of a card that
    /// doesn't have one (because it's not a permanent or spell), use its owner instead."
    ///
    /// [CR 611.3b]: https://yawgatog.com/resources/magic-rules/#R6113b
    /// [CR 108.4a]: https://yawgatog.com/resources/magic-rules/#R1084a
    Everywhere(Filter),
    /// What paying the cost of the spell or ability did this to: "the sacrificed creature",
    /// "the exiled card", "the revealed card"
    /// ([CR 608.2k](https://yawgatog.com/resources/magic-rules/#R6082k)): "If an ability's
    /// effect refers to a specific untargeted object that has been previously referred to by
    /// that ability's cost or trigger condition, it still affects that object even if the
    /// object has changed characteristics." What a cost moved is known as it last was
    /// (CR 608.2h).
    ///
    /// The engine does not keep what a cost took, so a card table refuses a definition that
    /// names it (`vellum_kernel`'s `Unpayable::Named`). When a card needs it, the step that
    /// pays a part with objects has each one remember, as a memo, the spell or the source
    /// it paid for, and this reads the objects that remember the one resolving.
    Paid(CostAction),
    /// The objects of a set but the one the ability is on: "each other creature", "other
    /// enchantments you control" ([CR 109.1]): "An object is an ability on the stack, a card,
    /// a copy of a card, a token, a spell, a permanent, or an emblem." So a permanent is never
    /// "other" than itself, and a static ability of one that is "each other [filter]" leaves
    /// it out whatever it becomes.
    ///
    /// [CR 109.1]: https://yawgatog.com/resources/magic-rules/#R1091
    Other(&'static Objects),
    /// "Each of those creatures" after "as long as this creature is paired with another
    /// creature": the object the ability is on and the creature it is paired with by soulbond
    /// (see CR 702.95d), or the object alone while it is unpaired. Wolfir Silverheart,
    /// Silverblade Paladin and Deadeye Navigator.
    Pair,
}

impl Objects {
    /// Whether it is what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        match self {
            Objects::Paid(_) => true,
            Objects::Other(objects)
            | Objects::ExceptThose(objects)
            | Objects::Matching(objects, _) => objects.names_paid(),
            Objects::LibraryTop { players, .. } | Objects::DrawnThisTurn(players) => {
                players.names_paid()
            }
            Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::All { .. }
            | Objects::InZoneOf { .. }
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_) => false,
        }
    }
}

/// Which players: none, one or several
/// ([CR 102.1](https://yawgatog.com/resources/magic-rules/#R1021)): "A player is one of the
/// people in the game."
///
/// Several players take an instruction in turn order from the active player
/// ([CR 101.4](https://yawgatog.com/resources/magic-rules/#R1014)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Players {
    /// "You"
    /// ([CR 109.5](https://yawgatog.com/resources/magic-rules/#R1095)): "The words 'you' and
    /// 'your' on an object refer to the object's controller".
    You,
    /// "Each opponent"
    /// ([CR 102.2](https://yawgatog.com/resources/magic-rules/#R1022)): "In a two-player
    /// game, a player's opponent is the other player." With more players, each of them
    /// ([CR 102.3](https://yawgatog.com/resources/magic-rules/#R1023)).
    EachOpponent,
    /// "Each player": everyone in the game (CR 102.1), whoever controls the effect.
    EachPlayer,
    /// The players chosen for the `n`th instance of the word "target", counting from 0 (CR
    /// 115.1): "target player", "target opponent". Its [`crate::TargetSpec`] says which
    /// players may be chosen: any for "target player", and for "target opponent" those a
    /// [`Filter::Whose`] of [`Players::EachOpponent`] accepts.
    Target(SpecIx),
    /// "Its controller", "their controllers"
    /// ([CR 110.2](https://yawgatog.com/resources/magic-rules/#R1102)): "A permanent's
    /// controller is, by default, the player under whose control it entered the battlefield."
    /// Of an object that has no controller where it is, its owner (CR 109.5). Of one an
    /// instruction of the same effect moved, its last controller (CR 608.2h), which is kept
    /// for a target ([`Objects::Target`]) and for what the instruction before moved
    /// ([`Objects::Those`]) and for nothing else: of the ability's source, what that is
    /// attached to or what it triggered on, once moved, it is refused
    /// ([`crate::Malformed::LastKnown`]).
    ControllerOf(Objects),
    /// "Its owner"
    /// ([CR 108.3](https://yawgatog.com/resources/magic-rules/#R1083)): "The owner of a card
    /// in the game is the player who started the game with it in their deck."
    OwnerOf(Objects),
    /// "That player", "they": the player an [`crate::Effect::ForEachPlayer`] is being done
    /// for or the player recorded by the event ([`crate::TriggerEvent::names_a_player`]).
    /// For combat damage, this is the player dealt damage, or the damaged planeswalker's
    /// controller for a trigger that also accepts planeswalkers.
    ThatPlayer,
    /// "Each player who doesn't win the subgame": the nonwinners recorded by the previous
    /// instruction, [`crate::Effect::Subgame`]. Every player is included when it ends in a draw.
    SubgameNonwinners,
    /// "Each player other than [players]", "each other player": everyone in the game (CR
    /// 102.1) but them.
    EachOther(&'static Players),
    /// "Enchanted player": the player the source Aura is attached to (see [CR 303.4b]).
    ///
    /// [CR 303.4b]: https://yawgatog.com/resources/magic-rules/#R3034b
    Enchanted,
    /// "Defending player", in an ability of an attacking creature: the player it attacks, or
    /// the controller of the planeswalker it attacks
    /// ([CR 508.5](https://yawgatog.com/resources/magic-rules/#R5085)): "If an ability of an
    /// attacking creature refers to a defending player, ... the defending player it's referring
    /// to is the player that creature is attacking, the controller of the planeswalker that
    /// creature is attacking, or the protector of the battle that creature is attacking. If
    /// that creature is no longer attacking, the defending player it's referring to is the
    /// player that creature was attacking before it was removed from combat". A trigger on its
    /// attack records that player as it triggers. Annihilator's
    /// ([`crate::Ability::annihilator`]), and Ulamog's Crusher's and Artisan of Kozilek's with it.
    DefendingPlayer,
    /// "They", "the chosen player" in a gift's effect ([CR 702.174d]): "“Gift a Food” means
    /// the effect is “The chosen player creates a Food token.”" The opponent chosen as the
    /// gift was promised, which the spell, and the permanent it becomes, remembers. Of a source
    /// whose gift was not promised, such as a permanent put onto the battlefield without
    /// being cast, nobody. Scrapshooter's "they draw a card" and Octomancer's "they create an
    /// 8/8 blue Octopus creature token".
    ///
    /// [CR 702.174d]: https://yawgatog.com/resources/magic-rules/#R702174d
    GiftRecipient,
}

/// What damage is dealt to
/// ([CR 120.1](https://yawgatog.com/resources/magic-rules/#R1201)): "Objects can deal damage
/// to battles, creatures, planeswalkers, and players."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipients {
    /// "To you", "to each opponent", "to that player".
    Players(Players),
    /// "To target creature", "to each creature": the permanents among them.
    Permanents(Objects),
    /// "To each creature and each player", or, with [`Players::Target`] and
    /// [`Objects::Target`] of one spec, "to any target": the players and the permanents
    /// together. [`Recipients::target`] makes the second.
    Both(Players, Objects),
    /// The targets that share a fixed total of damage. Each receives at least one point
    /// as the player announces the division (see [CR 601.2d]).
    ///
    /// [CR 601.2d]: https://yawgatog.com/resources/magic-rules/#R6012d
    Divided { spec: SpecIx, total: u8 },
}

impl Recipients {
    /// Whether it reads what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        match self {
            Recipients::Players(players) => players.names_paid(),
            Recipients::Permanents(objects) => objects.names_paid(),
            Recipients::Both(players, objects) => players.names_paid() || objects.names_paid(),
            Recipients::Divided { .. } => false,
        }
    }

    /// The target of the `spec`th instance of the word "target", which may be a player or a
    /// permanent, as "any target" is ([`crate::TargetKind::PermanentOrPlayer`]).
    pub const fn target(spec: SpecIx) -> Recipients {
        Recipients::Both(Players::Target(spec), Objects::Target(spec))
    }
}

impl Objects {
    /// Whether this means something only a resolving spell or ability has: its targets, or
    /// what an instruction before acted on. An expression that does can be read for a
    /// resolution and for nothing else, a static ability least of all
    /// ([`crate::LayerSpec::needs_a_resolution`]).
    pub const fn needs_a_resolution(&self) -> bool {
        match self {
            Objects::This
            | Objects::AttachedTo
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked => false,
            Objects::Target(_)
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::Paid(_)
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::LibraryTop { .. }
            | Objects::ExceptThose(_) => true,
            Objects::Matching(objects, filter) => {
                objects.needs_a_resolution() || filter.needs_a_resolution()
            }
            Objects::All { filter, .. } | Objects::Everywhere(filter) => {
                filter.needs_a_resolution()
            }
            Objects::InZoneOf {
                players, filter, ..
            } => players.needs_a_resolution() || filter.needs_a_resolution(),
            Objects::CardsIn { players, .. } | Objects::DrawnThisTurn(players) => {
                players.needs_a_resolution()
            }
            Objects::Other(objects) => objects.needs_a_resolution(),
        }
    }
}

impl Players {
    /// Whether this means something only a resolving spell or ability has
    /// ([`Objects::needs_a_resolution`]): its targets, or the player an instruction is being
    /// done for.
    pub const fn needs_a_resolution(&self) -> bool {
        match self {
            Players::You | Players::EachOpponent | Players::EachPlayer | Players::Enchanted => {
                false
            }
            Players::Target(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::DefendingPlayer
            | Players::GiftRecipient => true,
            Players::ControllerOf(objects) | Players::OwnerOf(objects) => {
                objects.needs_a_resolution()
            }
            Players::EachOther(players) => players.needs_a_resolution(),
        }
    }
}

impl Players {
    /// Whether it reads what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        match self {
            Players::ControllerOf(objects) | Players::OwnerOf(objects) => objects.names_paid(),
            Players::EachOther(players) => players.names_paid(),
            Players::You
            | Players::EachOpponent
            | Players::EachPlayer
            | Players::Target(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient => false,
        }
    }
}
