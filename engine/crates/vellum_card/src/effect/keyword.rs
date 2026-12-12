//! [`KeywordEffect`]: the instructions that a keyword ability, a keyword action or a
//! predefined token type defines, reached through [`Effect::Keyword`].
//!
//! Each walker of [`Effect`] has one arm for [`Effect::Keyword`], which calls a method here,
//! so that adding a variant touches this file, its rendering and its interpreter only.

use crate::CardDef;
use crate::counter::CounterKind;
use crate::effect::{Amount, Effect, Objects, Operands, Players};

/// An instruction whose rules a keyword ability, a keyword action or a predefined token type
/// defines (CR 701, CR 702, CR 111.10): bolster, connive, learn, clash, fabricate, exploit,
/// populate, incubate, creating a token attached to an object, face-down exile, the exile
/// replacement of a returned permanent, becoming renowned and pairing.
#[derive(Clone, Copy, Debug)]
pub enum KeywordEffect {
    /// "[Player] bolsters [count]" (CR 701.39a): the player chooses a creature they control
    /// with the least toughness among creatures they control, or tied for it, as the
    /// instruction resolves, and puts `count` +1/+1 counters on it. The choice is not a
    /// target. Sandsteppe Scavenger, Abzan Skycaptain, Dromoka's Gift.
    Bolster { player: Players, count: Amount },
    /// "Exile [cards] face down", which their owner may look at while they remain exiled
    /// (see CR 406.3), as foretell and Beseech the Mirror exile a card.
    ExileFaceDown(Objects),
    /// "If [permanents] would leave the battlefield, exile [them] instead of putting [them]
    /// anywhere else" (see CR 614.1a), as unearth and Whip of Erebos say.
    ExiledIfItLeaves(Objects),
    /// "[Objects] connives [count]" ([CR 701.50a], [CR 701.50e]): for each permanent, its
    /// controller draws `count` cards, then discards `count` cards, then puts a +1/+1 counter
    /// on it for each nonland card discarded this way. A permanent that has left the
    /// battlefield still connives, through its last-known information, and gets no counter.
    /// Ledger Shredder, Raffine's Informant, Body Launderer.
    ///
    /// [CR 701.50a]: https://yawgatog.com/resources/magic-rules/#R70150a
    /// [CR 701.50e]: https://yawgatog.com/resources/magic-rules/#R70150e
    Connive { objects: Objects, count: Amount },
    /// "[Player] learns" ([CR 701.48a]): the player may discard a card to draw a card, or may
    /// reveal a Lesson card they own from outside the game and put it into their hand, or do
    /// neither. Eyetwitch, Retriever Phoenix, Sparring Regimen.
    ///
    /// [CR 701.48a]: https://yawgatog.com/resources/magic-rules/#R70148a
    Learn(Players),
    /// "Clash with [an opponent]" ([CR 701.30a]): the ability's controller and the opponent
    /// each reveal the top card of their library and put it on the top or the bottom, and the
    /// controller wins if their card had the greater mana value, which
    /// [`crate::Condition::WonClash`] reads later in the same resolution. With more than one
    /// opponent, the controller chooses one. Whirlpool Whelm, Broken Ambitions, Captivating
    /// Glance.
    ///
    /// [CR 701.30a]: https://yawgatog.com/resources/magic-rules/#R70130a
    Clash { opponent: Players },
    /// Fabricate's instruction ([CR 702.123a]): "you may put N +1/+1 counters on it. If you
    /// don’t, create N 1/1 colorless Servo artifact creature tokens", with `count` N and
    /// `token` the Servo. The
    /// controller chooses as it resolves; a creature no longer on the battlefield gets the
    /// tokens. Marionette Apprentice, Glint-Sleeve Artisan and Angel of Invention.
    ///
    /// [CR 702.123a]: https://yawgatog.com/resources/magic-rules/#R702123a
    Fabricate {
        count: u8,
        token: &'static crate::CardDef,
    },
    /// "[This creature] exploits" ([CR 702.110a]): its controller may sacrifice a creature, and
    /// if they do, the creature "exploits" the one sacrificed ([CR 702.110b]), which makes its
    /// [`crate::TriggerEvent::Exploits`] abilities trigger. Sidisi, Undead Vizier and Silumgar
    /// Butcher.
    ///
    /// [CR 702.110a]: https://yawgatog.com/resources/magic-rules/#R702110a
    /// [CR 702.110b]: https://yawgatog.com/resources/magic-rules/#R702110b
    Exploit,
    /// "[Player] populates" (CR 701.36a): the player chooses a creature token they control as
    /// the instruction resolves, which is no target, and creates a token that is a copy of
    /// it. A player who controls no creature token creates nothing (CR 701.36b). Rootborn
    /// Defenses, Vitu-Ghazi Guildmage, Sundering Growth.
    Populate { player: Players },
    /// "[Player] incubates [count]" (CR 701.53a): the player creates `token`, the predefined
    /// double-faced Incubator token, which enters with `count` +1/+1 counters on it. A count
    /// of 0 still creates the token. Sunfall, Blighted Burgeoning, Assimilate Essence.
    Incubate {
        player: Players,
        count: Amount,
        token: &'static CardDef,
    },
    /// "[Player] creates a [token] attached to [object]": the token, an Aura, enters
    /// attached to the object without targeting it (see CR 303.4f). If the object is gone or
    /// the Aura could not legally enchant it, the token is not created (see CR 303.4i). Role
    /// tokens are made so: Monstrous Rage, Charmed Clothier, Become Brutes, Cursed Courtier.
    CreateAttached {
        player: Players,
        token: &'static CardDef,
        to: Objects,
    },
    /// Echo's instruction ([CR 702.30a]): "sacrifice it unless you pay [cost]", where the
    /// cost is the ability's own ([`crate::Ability::echo`]), read as it resolves, as
    /// cumulative upkeep reads its own. Only a controller who can pay is asked (see CR 118.3).
    /// Avalanche Riders, Deranged Hermit, Karmic Guide.
    ///
    /// [CR 702.30a]: https://yawgatog.com/resources/magic-rules/#R70230a
    Echo,
    /// "[Permanents] become renowned" ([CR 702.112b]): "Renowned is a designation that has no
    /// rules meaning other than to act as a marker that the renown ability and other spells and
    /// abilities can identify. Only permanents can be or become renowned." An object that is
    /// not on the battlefield is not affected, and a renowned permanent stays so until it
    /// leaves. Renown's instruction ([`crate::Ability::renown`]): Topan Freeblade, Consul's
    /// Lieutenant, Rhox Maulers.
    ///
    /// [CR 702.112b]: https://yawgatog.com/resources/magic-rules/#R702112b
    BecomeRenowned(Objects),
    /// "Pair this creature with [creature]" (soulbond, [CR 702.95a]): the creature the
    /// ability is on and one of `with` become paired, while both are still unpaired creatures
    /// on the battlefield under the ability controller's control ([CR 702.95c]). With
    /// [`Objects::TriggeredOn`] the controller is asked whether to pair with that creature;
    /// with a set, which one of it, if any. Wolfir Silverheart, Deadeye Navigator, Druid's
    /// Familiar and Silverblade Paladin ([`crate::Ability::soulbond`]).
    ///
    /// [CR 702.95a]: https://yawgatog.com/resources/magic-rules/#R70295a
    /// [CR 702.95c]: https://yawgatog.com/resources/magic-rules/#R70295c
    Pair { with: Objects },
    /// "[Player] blights [count]" ([CR 701.68a]): "To “blight N” means to put N -1/-1 counters
    /// on a creature you control." The player chooses one creature they control as the
    /// instruction resolves, which is no target, and puts every counter on it; it need not
    /// survive them. A player who controls no creature puts none. Blight as a cost is
    /// [`crate::CostPart::blight`]. Bogslither's Embrace's and Wild Unraveling's blight is a
    /// cost; "When this creature enters, blight 1." (Blighted Blackthorn's kin) says this.
    ///
    /// [CR 701.68a]: https://yawgatog.com/resources/magic-rules/#R70168a
    Blight { player: Players, count: Amount },
    /// "[Permanents] become saddled until end of turn" ([CR 702.171b]): "Saddled is a
    /// designation that has no rules meaning other than to act as a marker that spells and
    /// abilities can identify. Only permanents can be or become saddled. Once a permanent has
    /// become saddled, it stays saddled until the end of the turn or it leaves the battlefield.
    /// Being saddled is not a part of the permanent's copiable values." Saddle's effect
    /// ([`crate::Ability::saddle`]): Caustic Bronco, Guardian Sunmare, District Mascot.
    ///
    /// [CR 702.171b]: https://yawgatog.com/resources/magic-rules/#R702171b
    BecomeSaddled(Objects),
}

impl KeywordEffect {
    /// Whether carrying it out may ask a player to choose ([`Effect::asks`]).
    pub const fn asks(&self) -> bool {
        match self {
            // Bolster: which of the creatures tied for the least toughness. Blight: which
            // creature gets the counters. Connive: which
            // cards to discard. Learn: which of its actions to take. Clash: top or bottom.
            // Fabricate: counters or tokens. Exploit: which creature to sacrifice. Populate:
            // which creature token to copy. Pair: whether and with which creature. A Role:
            // which of several created at once to keep, as Doubling Season can make.
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::Pair { .. } => true,
            KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Incubate { .. }
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::BecomeSaddled(_) => false,
        }
    }

    /// The expressions it holds ([`Effect::operands`]).
    pub const fn operands(&self) -> Operands<'_> {
        match self {
            KeywordEffect::Learn(player) | KeywordEffect::Populate { player } => Operands {
                players: Some(player),
                ..Operands::NONE
            },
            KeywordEffect::Bolster { player, count }
            | KeywordEffect::Blight { player, count }
            | KeywordEffect::Incubate { player, count, .. } => Operands {
                players: Some(player),
                amount: Some(count),
                ..Operands::NONE
            },
            KeywordEffect::ExileFaceDown(objects)
            | KeywordEffect::ExiledIfItLeaves(objects)
            | KeywordEffect::BecomeRenowned(objects)
            | KeywordEffect::Pair { with: objects }
            | KeywordEffect::BecomeSaddled(objects) => Operands {
                objects: Some(objects),
                ..Operands::NONE
            },
            KeywordEffect::Connive { objects, count } => Operands {
                objects: Some(objects),
                amount: Some(count),
                ..Operands::NONE
            },
            KeywordEffect::Clash { opponent } => Operands {
                others: Some(opponent),
                ..Operands::NONE
            },
            KeywordEffect::Fabricate { .. } | KeywordEffect::Exploit | KeywordEffect::Echo => {
                Operands::NONE
            }
            KeywordEffect::CreateAttached { player, to, .. } => Operands {
                players: Some(player),
                objects: Some(to),
                ..Operands::NONE
            },
        }
    }

    /// Whether it may put a permanent onto the battlefield ([`Effect::enters_itself`]).
    pub const fn enters_itself(&self) -> bool {
        match self {
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::Incubate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => false,
        }
    }

    /// Whether it may make a player draw a card ([`Effect::draws_itself`]).
    pub const fn draws_itself(&self) -> bool {
        match self {
            KeywordEffect::Connive { .. } | KeywordEffect::Learn(_) => true,
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::Incubate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => false,
        }
    }

    /// The player who carries it out, for rendering a clause about them.
    pub const fn subject(&self) -> Option<Players> {
        match self {
            KeywordEffect::Bolster { player, .. }
            | KeywordEffect::Blight { player, .. }
            | KeywordEffect::Learn(player)
            | KeywordEffect::Populate { player }
            | KeywordEffect::Incubate { player, .. }
            | KeywordEffect::CreateAttached { player, .. } => Some(*player),
            KeywordEffect::Clash { .. } => Some(Players::You),
            KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => None,
        }
    }

    /// What the definition check asks of the entry alone, apart from its operands
    /// ([`crate::Malformed`]). Bolster, face-down exile, connive, learn, clash, populate,
    /// incubate, attached creation and the exile replacement of a returned permanent ask
    /// nothing more.
    pub const fn check(&self) -> Result<(), crate::Malformed> {
        match self {
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::Incubate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => Ok(()),
        }
    }

    /// The kind of counter it places on an object or player, if any.
    pub const fn placed_counter(&self) -> Option<CounterKind> {
        match self {
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Fabricate { .. }
            | KeywordEffect::Incubate { .. } => Some(CounterKind::PlusOne),
            KeywordEffect::Blight { .. } => Some(CounterKind::MinusOne),
            KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => None,
        }
    }

    /// The predefined token it creates, which its card lists among what it creates
    /// ([`CardDef::creates`]).
    pub const fn token(&self) -> Option<&'static CardDef> {
        match *self {
            KeywordEffect::Incubate { token, .. }
            | KeywordEffect::CreateAttached { token, .. }
            | KeywordEffect::Fabricate { token, .. } => Some(token),
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::Exploit
            | KeywordEffect::Populate { .. }
            | KeywordEffect::Echo
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeSaddled(_) => None,
        }
    }
}

// `Effect::Keyword` holds a reference, so adding it left `Effect` at its size.
const _: () = assert!(size_of::<Effect>() == 176);
