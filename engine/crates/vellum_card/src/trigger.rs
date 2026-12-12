//! Triggers: what a triggered ability triggers on, said as an event, the object it is about
//! and the player it happens to or who does it.

use crate::continuous::{Draws, Duration};
use crate::counter::CounterKind;
use crate::effect::{Condition, Players};
use crate::filter::Filter;
use crate::ids::{TurnStep, Zone};

mod counters;
mod damage;
mod event;
mod identity;
mod room;
mod subject;

pub use damage::DamageTaker;
pub use room::Room;
pub use subject::Subject;

/// What a triggered ability triggers on
/// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)): "Whenever a game event
/// or game state matches a triggered ability's trigger event, that ability automatically
/// triggers."
///
/// A product, so that a card says a new trigger with entries that exist: "whenever an
/// opponent casts a noncreature spell" is [`TriggerEvent::Casts`], a filter and
/// [`Players::EachOpponent`], not an entry of its own. The engine matches a trigger by its
/// event's kind, and a game's card table refuses a product no code of the engine matches
/// (`vellum_kernel`'s `TableError::Trigger`), so a definition that compiles and builds a
/// table triggers as it reads.
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "batching and delayed timing describe separate properties"
)]
pub struct Trigger {
    /// What happens.
    pub event: TriggerEvent,
    /// Which object it happens to or which does it, for an event that has one.
    pub subject: Subject,
    /// Which player it happens to or who does it, for an event that has one: any of these
    /// players, read for the ability's controller. [`Players::EachPlayer`] is "a player",
    /// whoever it is, and what a trigger says of an event that has no player.
    pub whose: Players,
    /// Whether one simultaneous zone change counts as a single occurrence for this ability.
    pub batched: bool,
    /// Whether this is a delayed triggered ability, which an effect makes and no object has
    /// printed ([CR 603.7](https://yawgatog.com/resources/magic-rules/#R6037)): "An effect
    /// may create a delayed triggered ability that can do something at a later time." It is
    /// said like any other, with the word "next", and triggers once
    /// ([CR 603.7b](https://yawgatog.com/resources/magic-rules/#R6037b)): "A delayed
    /// triggered ability will trigger only once--the next time its trigger event
    /// occurs--unless it has a stated duration".
    pub delayed: bool,
    /// Whether a delayed step trigger waits for the next turn's occurrence of that step.
    pub next_turn: bool,
    /// Whether this delayed ability can trigger only in the extra turn an effect schedules.
    pub exact_turn: bool,
    /// The ordinal and scope of a cast event, if this trigger counts spells this turn.
    pub cast_number: Option<CastNumber>,
    /// How long a delayed triggered ability with a stated duration lasts ([`Trigger::until`]):
    /// it triggers every time its event happens until then, not once
    /// ([CR 603.7b](https://yawgatog.com/resources/magic-rules/#R6037b)).
    pub until: Option<Duration>,
}

/// Which cast this turn a trigger listens for. In both cases all spells count, even ones
/// that don't pass the trigger's filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastNumber {
    /// "The fourth spell of a turn": count the casts of every player together.
    InTurn(u8),
    /// "Their first spell each turn": count the event's caster's spells separately.
    ByCaster(u8),
}

/// The recipients a combat damage trigger accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CombatDamageRecipient {
    Player,
    PlayerOrPlaneswalker,
}

/// The event of a trigger: one of the kinds of event the engine raises. An entry names what
/// happens and never which object or player it happens to ([`Subject`], [`Players`]).
///
/// Two events are the same when they are the same entry, and for [`TriggerEvent::State`] the
/// same condition: the same static, compared by address, since a [`Condition`] has no
/// equality of its own.
#[derive(Clone, Copy, Debug)]
pub enum TriggerEvent {
    /// "When [subject] enters"
    /// ([CR 603.6a](https://yawgatog.com/resources/magic-rules/#R6036a)).
    Enters,
    /// "Whenever [whose] play [subject]", a land: a player plays a land
    /// ([CR 305.1](https://yawgatog.com/resources/magic-rules/#R3051)): "Playing a land is a
    /// special action ... the player simply puts the land onto the battlefield." Only a land
    /// played: one an effect puts onto the battlefield was not played
    /// ([CR 305.4](https://yawgatog.com/resources/magic-rules/#R3054)): "Effects may also allow
    /// players to “put” lands onto the battlefield. This isn't the same as “playing a land”".
    /// The player is the one who played it, who controls it as it enters. City of Traitors'
    /// "When you play another land", Burgeoning's "Whenever an opponent plays a land" and Horn
    /// of Greed's "Whenever a player plays a land" say it.
    PlaysLand,
    /// "When [subject] enters untapped": it enters, and is untapped as it does. A permanent
    /// that enters tapped never triggers it, even if it untaps before the ability would
    /// trigger: an ability triggers as its event happens
    /// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)): "Whenever a game
    /// event or game state matches a triggered ability's trigger event, that ability
    /// automatically triggers."
    EntersUntapped,
    /// "When [subject] dies": a leaves-the-battlefield ability, which looks back in time
    /// ([CR 603.10a](https://yawgatog.com/resources/magic-rules/#R60310a)).
    Dies,
    /// "When [subject] leaves the battlefield", for any zone: a leaves-the-battlefield
    /// ability, which looks back in time (CR 603.10a).
    Leaves,
    /// "Whenever [subject] attacks"
    /// ([CR 508.3a](https://yawgatog.com/resources/magic-rules/#R5083a)): it "triggers if
    /// that creature is declared as an attacker." Once for each such creature.
    Attacks,
    /// "Whenever [whose] attack": once for a declaration of attackers, however many
    /// ([CR 508.3d](https://yawgatog.com/resources/magic-rules/#R5083d)): it "triggers if
    /// one or more creatures that player controls are declared as attackers." The subject is
    /// the attackers it counts: "whenever you attack with one or more [subject]".
    PlayerAttacks,
    /// "Whenever [subject] deals combat damage to [whose]": the player dealt it, or the
    /// controller of the planeswalker dealt it when the trigger also accepts planeswalkers.
    DealsCombatDamageToPlayer(CombatDamageRecipient),
    /// "At the beginning of [whose] [step]"
    /// ([CR 500.6](https://yawgatog.com/resources/magic-rules/#R5006)): "When a phase or
    /// step begins, any abilities that trigger 'at the beginning of' that phase or step
    /// trigger." The player is the one whose turn it is. No subject.
    Step(TurnStep),
    /// "At the beginning of [whose] main phase": either of a turn's two
    /// ([CR 505.1](https://yawgatog.com/resources/magic-rules/#R5051)): "There are two main
    /// phases in a turn." The first alone is [`TurnStep::PrecombatMain`]. No subject.
    MainPhase,
    /// "Whenever [whose] create one or more [subject] tokens": once per event, however many
    /// tokens it creates.
    CreatesTokens,
    /// "Whenever [whose] cast [subject]", a spell.
    Casts,
    /// "Whenever [whose] discard [subject]", a card: once for each card discarded
    /// ([CR 603.2c](https://yawgatog.com/resources/magic-rules/#R6032c)): "An ability triggers
    /// only once each time its trigger event occurs. However, it can trigger repeatedly if one
    /// event contains multiple occurrences." The discarding player is the card's owner
    /// ([CR 701.9a](https://yawgatog.com/resources/magic-rules/#R7019a)): "To discard a card,
    /// move it from its owner's hand to that player's graveyard."
    Discards,
    /// "Whenever [whose] draw a card": once for each card drawn (CR 603.2c), each draw one
    /// event of its own ([CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212)): "If a
    /// player is instructed to draw multiple cards, that player performs that many individual
    /// card draws." A draw that a replacement effect replaced never happens
    /// ([CR 614.6](https://yawgatog.com/resources/magic-rules/#R6146)), so it triggers nothing.
    /// No subject. The trigger may exclude the first card drawn in each draw step.
    Draws(Draws),
    /// "Whenever [subject] becomes the target of a spell or ability" ([CR 603.2e]): "Some
    /// trigger events use the word 'becomes' ... These trigger only at the time the named
    /// event happens". It happens as a spell or ability is put on the stack with the object
    /// among its targets: a spell's targets are chosen as it is cast ([CR 115.1a]), an
    /// activated ability's as it is activated, and a triggered ability's as it is put on the
    /// stack. Once for each spell or ability, however many of its targets the object is. The
    /// player is the spell's or ability's controller.
    ///
    /// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
    /// [CR 115.1a]: https://yawgatog.com/resources/magic-rules/#R1151a
    BecomesTarget,
    /// "Whenever [subject] mutates" ([CR 702.140d]): "An ability that triggers whenever a
    /// creature mutates triggers when a spell merges with a creature as a result of a
    /// resolving mutating creature spell." Every such ability of the merged permanent sees
    /// it, from its top card or from a card under it. The player is the spell's controller.
    ///
    /// [CR 702.140d]: https://yawgatog.com/resources/magic-rules/#R702140d
    Mutates,
    /// "When [condition]": a state trigger ([CR 603.8]): "Some triggered abilities trigger when
    /// a game state (such as a player controlling no permanents of a particular card type) is
    /// true, rather than triggering when an event occurs. These abilities trigger as soon as the
    /// game state matches the condition." The condition is read for the ability's controller and
    /// object, as an intervening "if" is, and only as it triggers: "A state-triggered ability
    /// doesn't trigger again until the ability has resolved, has been countered, or has
    /// otherwise left the stack." No subject.
    ///
    /// [CR 603.8]: https://yawgatog.com/resources/magic-rules/#R6038
    State(&'static Condition),
    /// When an object deals damage of any kind to any recipient.
    DealsDamage,
    /// When a face-down permanent turns face up (see CR 708.8).
    TurnedFaceUp,
    /// "When [subject] becomes monstrous" ([CR 701.37a]): the monstrosity action made it
    /// monstrous. One that was monstrous already does not become so again.
    ///
    /// [CR 701.37a]: https://yawgatog.com/resources/magic-rules/#R70137a
    BecomesMonstrous,
    /// A single chapter threshold or a consecutive range of thresholds for the same effect.
    /// Each threshold crossed upward by putting lore counters on the source triggers separately.
    Chapter { first: u8, last: u8 },
    /// "Whenever [subject] becomes the target of a spell." Like `BecomesTarget`, but the
    /// object the trigger records is the targeting spell and the player is its controller.
    BecomesTargetOfSpell,
    /// "At the beginning of [whose] first [step] each turn" (see [CR 500.6]).
    ///
    /// [CR 500.6]: https://yawgatog.com/resources/magic-rules/#R5006
    FirstStep(TurnStep),
    /// A permanent becomes a particular Class level (see CR 717.2a).
    ClassLevel(u8),
    /// "Whenever [whose] cast [subject] from [zone]", the zone it occupied before casting.
    CastsFrom(Zone),
    /// The event of a reflexive triggered ability, which no game event matches: an
    /// [`crate::Effect::Reflexive`] of its face makes it trigger as that instruction is
    /// carried out ([CR 603.12]): "These reflexive triggered abilities follow the rules for
    /// delayed triggered abilities (see rule 603.7), except that they're checked immediately
    /// after being created and trigger based on whether the trigger event or events occurred
    /// earlier during the resolution of the spell or ability that created them." Written only
    /// as [`Trigger::REFLEXIVE`], which is delayed, so no object has it printed.
    ///
    /// [CR 603.12]: https://yawgatog.com/resources/magic-rules/#R60312
    Reflexive,
    /// "Whenever [subject] blocks": once for each creature declared as a blocker, even if
    /// it blocks several attackers (see CR 509.3a).
    Blocks,
    /// "Whenever [whose] become the monarch", "whenever [whose] take the initiative": each
    /// time a player takes the designation, even one who already held it (see CR 727.5).
    /// No subject. The player is the one who takes it.
    Takes(crate::PlayerDesignation),
    /// "Whenever one or more [subject] deal combat damage to [whose]": once for the creatures
    /// of one controller that dealt combat damage to one player at the same time, however
    /// many (see [CR 510.2]): "all combat damage that's been assigned is dealt
    /// simultaneously." The player is the controller of those creatures, and the amount how
    /// many of them did.
    ///
    /// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
    CombatDamageBatch,
    /// "When you reveal this card this way", the triggered ability miracle's static ability is
    /// linked to ([CR 702.94a]): "You may reveal this card from your hand as you draw it if
    /// it's the first card you've drawn this turn. When you reveal this card this way, you may
    /// cast it by paying [cost] rather than its mana cost." Written only as
    /// [`Trigger::MIRACLE`] on an ability that works from the hand: the draw that reveals the
    /// card makes it trigger, so no object listens for it.
    ///
    /// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
    Miracle,
    /// "When you move your venture marker into this room", the trigger of the ability of the
    /// room it holds ([`crate::Ability::room`], see CR 309.4c). Venturing moves the marker and
    /// makes the room's ability trigger, so no object listens for it.
    Room(&'static Room),
    /// "When [subject] is put into [whose] graveyard from [zone]", or "from anywhere" when
    /// the zone is `None`: matched after the move, as most triggers are ([CR 603.10]):
    /// "Normally, objects that exist immediately after an event are checked to see if the
    /// event matched any trigger conditions". The player is the graveyard's owner. A card
    /// discarded into a graveyard is put into it too. Only a card matches: a token that
    /// reaches a graveyard is no card. "Put into your graveyard from your library" is
    /// Narcomoeba's and Gaea's Blessing's, "put into a graveyard from anywhere" Emrakul, the
    /// Aeons Torn's and Kozilek, Butcher of Truth's.
    ///
    /// [CR 603.10]: https://yawgatog.com/resources/magic-rules/#R60310
    PutIntoGraveyard { from: Option<Zone> },
    /// "Whenever [subject] leaves [whose] graveyard", a card, for any zone: it looks back in
    /// time ([CR 603.10a]): "Some zone-change triggers look back in time. These are ...
    /// abilities that trigger when a card leaves a graveyard". So it is matched before the card
    /// moves, against the card as it is in the graveyard. The player is the graveyard's owner.
    /// Murktide Regent's "whenever an instant or sorcery card leaves your graveyard", and Syr
    /// Konrad, the Grim's "a creature card leaves your graveyard".
    ///
    /// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
    LeavesGraveyard,
    /// "When [subject] dies or is put into exile." A synthetic delayed ability matches
    /// the departure of the object it carries (see CR 701.66a). A printed ability such as
    /// Kaya's Ghostform would need to look back at the source and its attachment.
    DiesOrExiled,
    /// "Whenever [subject] becomes blocked", an attacking creature, when `by` is `None`: once
    /// however many creatures block it ([CR 509.3c]): such an ability "generally triggers only
    /// once each combat for that creature, even if it's blocked by multiple creatures". With a
    /// filter, "becomes blocked by a [filter] creature": once for each blocking creature the
    /// filter accepts ([CR 509.3d]): such an ability "triggers once for each creature that
    /// blocks the specified creature." That blocker is the
    /// trigger's object, which effects name as [`crate::Objects::TriggeredOn`] ("that
    /// creature"); with no filter the object is the attacker. Both trigger only as blockers
    /// are declared, so an attacker whose blockers all leave combat stays blocked and does
    /// not trigger again. The player is the controller of the creature the object is.
    /// Deeproot Warrior's and Elvish Berserker's "becomes blocked", Gloom Sower's "becomes
    /// blocked by a creature", and Cave Tiger's "becomes blocked by a creature".
    ///
    /// [CR 509.3c]: https://yawgatog.com/resources/magic-rules/#R5093c
    /// [CR 509.3d]: https://yawgatog.com/resources/magic-rules/#R5093d
    BecomesBlocked { by: Option<&'static Filter> },
    /// "Whenever [subject] blocks or becomes blocked", once for each declaration of blockers
    /// it takes part in when `by` is `None` ([CR 509.3a]): a "blocks" ability "generally
    /// triggers only once each combat for that creature, even if it blocks multiple
    /// creatures". With a filter, "blocks or becomes blocked by a [filter] creature": once for
    /// each opposing creature the filter accepts ([CR 509.3b]): a "blocks a creature" ability
    /// "triggers once for each attacking creature the creature with the ability blocks." The
    /// opposing creature is the trigger's
    /// object ("that creature"), and the player its controller. Ashmouth Hound's, Cockatrice's,
    /// Abomination's and bushido's.
    ///
    /// [CR 509.3a]: https://yawgatog.com/resources/magic-rules/#R5093a
    /// [CR 509.3b]: https://yawgatog.com/resources/magic-rules/#R5093b
    BlocksOrBecomesBlocked { by: Option<&'static Filter> },
    /// "When the last [kind] counter is removed from [subject]": counters of that kind are
    /// removed and none is left, in whatever zone the object is. An object that changes zones
    /// loses its counters without any being removed, so that never triggers it. Suspend's
    /// "When the last time counter is removed from it" (see [CR 702.62a]), which works in exile
    /// ([`crate::Ability::in_zones`]), vanishing's, and a Siege's defense counters.
    ///
    /// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
    LastCounterRemoved(CounterKind),
    /// "Is dealt damage" seen from the recipient ([`DamageTaker`]): a permanent or a player is
    /// dealt damage, or a source deals damage to a player. `combat` limits it to combat damage
    /// ("is dealt combat damage"). An ability triggers once for each occurrence an event holds
    /// ([CR 603.2c]): "An ability triggers only once each time its trigger event occurs.
    /// However, it can trigger repeatedly if one event contains multiple occurrences." All the
    /// combat damage of one step is one event ([CR 510.2]): "all combat damage that's been
    /// assigned is dealt simultaneously." Damage that was prevented was never dealt
    /// ([CR 603.2g]): "An event that's prevented or replaced won't trigger anything." Boros
    /// Reckoner, Screaming Nemesis, Dread.
    ///
    /// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
    /// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
    /// [CR 603.2g]: https://yawgatog.com/resources/magic-rules/#R6032g
    IsDealtDamage { to: DamageTaker, combat: bool },
    /// "Whenever [subject] becomes the target of a spell or ability [whose] control[s]." Like
    /// `BecomesTarget`, but it records the spell or ability that targeted, which effects name
    /// as [`crate::Objects::TriggeredOn`] ("that spell or ability"), and the player is its
    /// controller ("that player"). A spell is recorded as its object; an activated or triggered
    /// ability, which is no object, by its place on the stack. Ward's trigger
    /// ([`crate::Ability::ward`]), Frost Titan's and Kira, Great Glass-Spinner's.
    BecomesTargetOfSpellOrAbility,
    /// "When [subject] exploits a creature" (see CR 702.110b): the controller of an exploit
    /// ability sacrifices a creature as it resolves. The object is the creature sacrificed
    /// ("the exploited creature") and the player the exploit ability's controller. No game
    /// event matches it: [`crate::KeywordEffect::Exploit`] makes it trigger. Sidisi, Undead
    /// Vizier's and Colonel Autumn's "Whenever a creature you control exploits a creature".
    Exploits,
    /// "Whenever [subject] attacks alone" ([CR 506.5]): "A creature attacks alone if it's the
    /// only creature declared as an attacker during the declare attackers step." Once for a
    /// declaration of attackers in which exactly one creature was declared, if the subject
    /// accepts it. A creature put onto the battlefield attacking was never declared, so it
    /// neither attacks nor stops another creature from attacking alone. The player is the
    /// attacking player (`whose`), and the trigger's object is the creature, which effects
    /// name as [`crate::Objects::TriggeredOn`] ("that creature"). Exalted's
    /// ([`crate::Ability::exalted`]), Rafiq of the Many's and Angelic Benediction's.
    ///
    /// [CR 506.5]: https://yawgatog.com/resources/magic-rules/#R5065
    AttacksAlone,
    /// "Whenever [subject] becomes tapped": a permanent the subject accepts turns from upright
    /// to sideways, by attacking, paying a {T} cost or an effect. A permanent that enters the
    /// battlefield tapped never became tapped ([CR 603.2e]): "An ability that triggers when a
    /// permanent “becomes tapped” or “becomes untapped” doesn't trigger if the permanent enters
    /// the battlefield in that state." The object is the permanent and the player its
    /// controller. Fallowsage's and Magda, Brazen Outlaw's.
    ///
    /// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
    BecomesTapped,
    /// "Whenever [subject] becomes untapped": a permanent the subject accepts turns from
    /// sideways to upright, in its controller's untap step or by an effect, never by entering
    /// the battlefield untapped (CR 603.2e). A stun counter removed instead of untapping
    /// replaced the untap, which then never happened. The object is the permanent and the
    /// player its controller. Hollowsage's and Pain Seer's inspired abilities
    /// ([`crate::Ability::inspired`]).
    BecomesUntapped,
    /// "Whenever [whose] sacrifice [subject]" ([CR 701.21a]): "To sacrifice a permanent, its
    /// controller moves it from the battlefield directly to its owner's graveyard." Such an
    /// ability looks back in time (see [CR 603.10a]), so the subject is read against the
    /// permanent as it last existed on the battlefield, and the ability triggers even when its
    /// own source is sacrificed at the same time. A permanent a replacement effect moves
    /// elsewhere was still sacrificed. The object is the permanent and the player the one who
    /// sacrificed it. Fleshtaker's and Baloth Prime's.
    ///
    /// [CR 701.21a]: https://yawgatog.com/resources/magic-rules/#R70121a
    /// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
    Sacrifices,
    /// "Whenever [whose] commit a crime" ([CR 700.13]): "A player commits a crime as that
    /// player casts a spell, activates an ability, or puts a triggered ability on the stack and
    /// that spell or ability targets at least one opponent; at least one permanent, spell, or
    /// ability an opponent controls; and/or at least one card in an opponent's graveyard."
    /// Once for each spell or ability, however many such targets it has; a copy is never cast
    /// and commits none. The player is the criminal, and the trigger's object the spell or the
    /// ability's source. No subject. Blood Hustler's and Magda, the Hoardmaster's.
    ///
    /// [CR 700.13]: https://yawgatog.com/resources/magic-rules/#R70013
    CommitsCrime,
    /// "Whenever [whose] cast or copy [subject]", a spell: as a player casts it, and as a copy
    /// of a spell is put on the stack under a player's control ([CR 707.10]): "To copy a spell,
    /// activated ability, or triggered ability means to put a copy of it onto the stack". The
    /// player is the caster or the copy's controller, and the trigger's object the spell or the
    /// copy. Each copy is an event of its own, so an effect that makes several copies triggers
    /// it once for each. Magecraft's ([`crate::Ability::magecraft`]): Witherbloom Apprentice, Archmage
    /// Emeritus.
    ///
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    CastsOrCopies,
    /// "Whenever [subject] deals damage to [whose]", combat damage or not: a source dealing
    /// damage to a player ([CR 120.1]): "Objects can deal damage to battles, creatures,
    /// planeswalkers, and players." The player is the one dealt the damage ("that player"), the
    /// object the source, and the amount the damage dealt. Damage to a planeswalker is dealt
    /// to it, not to its controller, and damage that was prevented was never dealt
    /// ([CR 603.2g]): "An event that's prevented or replaced won't trigger anything." Each
    /// event of damage triggers it once, so a creature with double strike that deals damage in
    /// both combat damage steps triggers it twice. Hypnotic Specter, Abyssal Specter and
    /// Stigma Lasher.
    ///
    /// [CR 120.1]: https://yawgatog.com/resources/magic-rules/#R1201
    /// [CR 603.2g]: https://yawgatog.com/resources/magic-rules/#R6032g
    DealsDamageToPlayer,
    /// "Whenever [whose] gain life": a player gains life, once for each life-gain event
    /// ([CR 119.9]): "Some triggered abilities are written, 'Whenever [a player] gains life,
    /// . . . .' Such abilities are treated as though they are written, 'Whenever a source
    /// causes [a player] to gain life, . . . .' If a player gains 0 life, no life gain event
    /// has occurred, and these abilities won't trigger." Each source with lifelink that deals
    /// damage causes its own event ([CR 702.15e]), and one that deals combat damage to several
    /// recipients at once causes one. No subject. The player is the one who gained life
    /// ("that player"), and the amount how much ("that much", [`crate::Amount::Carried`]).
    /// Ajani's Pridemate's "Whenever you gain life", Heliod, Sun-Crowned's and Archangel of
    /// Thune's.
    ///
    /// [CR 119.9]: https://yawgatog.com/resources/magic-rules/#R1199
    /// [CR 702.15e]: https://yawgatog.com/resources/magic-rules/#R70215e
    GainsLife,
    /// "Whenever [whose] loses life": a player loses life, once for each life loss event.
    /// Life lost to an effect ([CR 119.3]), to damage ([CR 119.2]): "Damage dealt to a player
    /// normally causes that player to lose that much life.", and to paying life ([CR 119.4]):
    /// "If a player pays life, the payment is subtracted from their life total; in other words,
    /// the player loses that much life." all count. A source's noncombat damage to a player is
    /// one event, and all the combat damage a player is dealt in one step is one, since it is
    /// dealt at once ([CR 510.2]): "all combat damage that's been assigned is dealt
    /// simultaneously." Losing 0 life is no event. No subject. The player is the one who lost
    /// life ("that player"), and the amount how much ("that much", [`crate::Amount::Carried`]).
    /// Exquisite Blood's and Bloodthirsty Conqueror's "Whenever an opponent loses life".
    ///
    /// [CR 119.2]: https://yawgatog.com/resources/magic-rules/#R1192
    /// [CR 119.3]: https://yawgatog.com/resources/magic-rules/#R1193
    /// [CR 119.4]: https://yawgatog.com/resources/magic-rules/#R1194
    /// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
    LosesLife,
    /// "Whenever one or more [kind] counters are put on [subject]", or with `None` any kind of
    /// counter: counters put on a permanent, including those it is given as it enters
    /// ([CR 122.6]). Without [`Trigger::batched`] it triggers once for each counter put
    /// ("whenever a +1/+1 counter is put on"); batched, once for each placement on a
    /// permanent, and for a subject other than `This`, once for each instruction across
    /// permanents. The object is the permanent, the player its controller and the amount the
    /// number of counters put. Sharktocrab's and Emperor of Bones's
    /// ([`Trigger::counters_put`]).
    ///
    /// [CR 122.6]: https://yawgatog.com/resources/magic-rules/#R1226
    CountersPut(Option<CounterKind>),
    /// "Whenever [subject] transforms into [name]" (see CR 701.27): the permanent turned over,
    /// and its face up now is the face that has the ability, so it triggers only on the
    /// transform to that face. The object is the permanent. Moonrage Brute's and the Crimson
    /// Vow werewolves', such as Howlpack Piper's.
    Transforms,
    /// "Whenever [subject] enters or transforms into [name]": it enters the battlefield with
    /// the face that has the ability up, or it transforms to that face (see CR 701.27).
    /// Brutal Cathar's, Tovolar's Huntmaster's and Hound Tamer's.
    EntersOrTransformsInto,
    /// "Whenever the Ring tempts [whose]" (see CR 701.54a), with no creature to choose too (see
    /// CR 701.54d). The player is the one tempted. Sméagol, Helpful Guide's.
    RingTempts,
}

impl Trigger {
    /// "When this enters."
    pub const ENTERS: Trigger = Trigger::of(TriggerEvent::Enters, Subject::This);
    /// "When this enters untapped."
    pub const ENTERS_UNTAPPED: Trigger = Trigger::of(TriggerEvent::EntersUntapped, Subject::This);
    /// "When you cast this spell", which works on the stack ([`crate::Ability::on_the_stack`]).
    pub const CAST: Trigger = Trigger::of(TriggerEvent::Casts, Subject::This);
    /// "When this dies."
    pub const DIES: Trigger = Trigger::of(TriggerEvent::Dies, Subject::This);
    /// "When this leaves the battlefield."
    pub const LEAVES: Trigger = Trigger::of(TriggerEvent::Leaves, Subject::This);
    /// "Whenever you gain life" ([`TriggerEvent::GainsLife`]): Ajani's Pridemate's and
    /// Heliod, Sun-Crowned's.
    pub const YOU_GAIN_LIFE: Trigger = Trigger::gains_life(Players::You);
    /// "Whenever this attacks."
    pub const ATTACKS: Trigger = Trigger::of(TriggerEvent::Attacks, Subject::This);

    /// Whether it triggers on one creature's attack, "Whenever this creature attacks" or
    /// "Whenever equipped creature attacks", and so records the player that creature attacks,
    /// which [`Players::DefendingPlayer`] names in its effect.
    pub const fn records_defending_player(&self) -> bool {
        matches!(self.event, TriggerEvent::Attacks)
            && matches!(self.subject, Subject::This | Subject::AttachedTo)
            && !self.delayed
    }
    /// "Whenever this blocks."
    pub const BLOCKS: Trigger = Trigger::of(TriggerEvent::Blocks, Subject::This);
    /// "Whenever this creature becomes blocked."
    pub const BECOMES_BLOCKED: Trigger =
        Trigger::of(TriggerEvent::BecomesBlocked { by: None }, Subject::This);
    /// "Whenever this creature blocks or becomes blocked."
    pub const BLOCKS_OR_BECOMES_BLOCKED: Trigger = Trigger::of(
        TriggerEvent::BlocksOrBecomesBlocked { by: None },
        Subject::This,
    );
    /// "When this becomes the target of a spell or ability."
    pub const BECOMES_TARGET: Trigger = Trigger::of(TriggerEvent::BecomesTarget, Subject::This);
    /// "Whenever this becomes the target of a spell."
    pub const BECOMES_TARGET_OF_SPELL: Trigger =
        Trigger::of(TriggerEvent::BecomesTargetOfSpell, Subject::This);
    /// "Whenever this becomes the target of a spell or ability."
    pub const BECOMES_TARGET_OF_SPELL_OR_ABILITY: Trigger =
        Trigger::of(TriggerEvent::BecomesTargetOfSpellOrAbility, Subject::This);
    /// "Whenever this creature mutates."
    pub const MUTATES: Trigger = Trigger::of(TriggerEvent::Mutates, Subject::This);
    /// "When you reveal this card this way" ([`TriggerEvent::Miracle`]).
    pub const MIRACLE: Trigger = Trigger::of(TriggerEvent::Miracle, Subject::This);
    /// "Whenever this deals damage."
    pub const DEALS_DAMAGE: Trigger = Trigger::of(TriggerEvent::DealsDamage, Subject::This);
    pub const TURNED_FACE_UP: Trigger = Trigger::of(TriggerEvent::TurnedFaceUp, Subject::This);
    /// "Whenever this becomes tapped."
    pub const BECOMES_TAPPED: Trigger = Trigger::becomes_tapped(Subject::This);
    /// "Whenever this becomes untapped."
    pub const BECOMES_UNTAPPED: Trigger = Trigger::becomes_untapped(Subject::This);
    /// "When this becomes monstrous."
    pub const BECOMES_MONSTROUS: Trigger =
        Trigger::of(TriggerEvent::BecomesMonstrous, Subject::This);

    /// "Whenever this deals combat damage to a player."
    pub const DEALS_COMBAT_DAMAGE_TO_A_PLAYER: Trigger = Trigger::of(
        TriggerEvent::DealsCombatDamageToPlayer(CombatDamageRecipient::Player),
        Subject::This,
    );
    /// "Whenever this deals damage to a player" ([`TriggerEvent::DealsDamageToPlayer`]).
    pub const DEALS_DAMAGE_TO_A_PLAYER: Trigger =
        Trigger::of(TriggerEvent::DealsDamageToPlayer, Subject::This);
    /// "Whenever this deals damage to an opponent" ([`TriggerEvent::DealsDamageToPlayer`]).
    pub const DEALS_DAMAGE_TO_AN_OPPONENT: Trigger =
        Trigger::of(TriggerEvent::DealsDamageToPlayer, Subject::This).whose(Players::EachOpponent);
    /// "Whenever this deals combat damage to a player or planeswalker."
    pub const DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER: Trigger = Trigger::of(
        TriggerEvent::DealsCombatDamageToPlayer(CombatDamageRecipient::PlayerOrPlaneswalker),
        Subject::This,
    );

    /// The trigger of a reflexive triggered ability, "when [something happens] this way",
    /// which an [`crate::Effect::Reflexive`] of its face names and makes trigger (CR 603.12).
    /// It is delayed: no object has it printed, and it waits for no event.
    pub const REFLEXIVE: Trigger =
        Trigger::of(TriggerEvent::Reflexive, Subject::A(Filter::Any)).next();

    /// `event` happening to `subject`, whoever the player.
    pub const fn of(event: TriggerEvent, subject: Subject) -> Trigger {
        Trigger {
            event,
            subject,
            whose: Players::EachPlayer,
            batched: false,
            delayed: false,
            next_turn: false,
            exact_turn: false,
            cast_number: None,
            until: None,
        }
    }

    /// "When lore put on this Saga crosses any chapter from `first` through `last`."
    pub(crate) const fn chapters(first: u8, last: u8) -> Trigger {
        Trigger::of(TriggerEvent::Chapter { first, last }, Subject::This)
    }

    /// "At the beginning of [whose] [step]."
    pub const fn step(step: TurnStep, whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::Step(step), Subject::A(Filter::Any)).whose(whose)
    }

    /// "At the beginning of [whose] first [step] each turn." A skipped step never begins
    /// and does not trigger the ability (see [CR 614.10a]).
    ///
    /// [CR 614.10a]: https://yawgatog.com/resources/magic-rules/#R61410a
    pub const fn first_step(step: TurnStep, whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::FirstStep(step), Subject::A(Filter::Any)).whose(whose)
    }

    /// "At the beginning of [whose] main phase."
    pub const fn main_phase(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::MainPhase, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever [whose] become the monarch", "whenever [whose] take the initiative".
    pub const fn takes(designation: crate::PlayerDesignation, whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::Takes(designation), Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever one or more" objects match a dies, leaves, or graveyard arrival event.
    #[must_use]
    pub const fn batched(self) -> Trigger {
        Trigger {
            batched: true,
            ..self
        }
    }

    /// "Whenever one or more [creatures] deal combat damage to [whose]", once for each
    /// controller of such creatures.
    pub const fn combat_damage_batch(creatures: Filter, whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::CombatDamageBatch, Subject::A(creatures)).whose(whose)
    }

    /// "Whenever [whose] gain life" ([`TriggerEvent::GainsLife`]).
    pub const fn gains_life(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::GainsLife, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever [whose] loses life" ([`TriggerEvent::LosesLife`]).
    pub const fn loses_life(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::LosesLife, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever [whose] attack."
    pub const fn attack(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::PlayerAttacks, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever [subject] attacks alone", a creature of an attack by [whose]
    /// ([`TriggerEvent::AttacksAlone`]).
    pub const fn attacks_alone(subject: Subject, whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::AttacksAlone, subject).whose(whose)
    }

    /// "Whenever [whose] create one or more tokens" that `tokens` accepts.
    pub const fn creates_tokens(whose: Players, tokens: Filter) -> Trigger {
        Trigger::of(TriggerEvent::CreatesTokens, Subject::A(tokens)).whose(whose)
    }

    /// "Whenever [whose] cast a spell" that `spell` accepts.
    pub const fn casts(whose: Players, spell: Filter) -> Trigger {
        Trigger::of(TriggerEvent::Casts, Subject::A(spell)).whose(whose)
    }

    /// "Whenever [whose] cast or copy a spell" that `spell` accepts
    /// ([`TriggerEvent::CastsOrCopies`]).
    pub const fn casts_or_copies(whose: Players, spell: Filter) -> Trigger {
        Trigger::of(TriggerEvent::CastsOrCopies, Subject::A(spell)).whose(whose)
    }

    /// "Whenever [whose] commit a crime" ([`TriggerEvent::CommitsCrime`]).
    pub const fn commits_crime(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::CommitsCrime, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever you commit a crime": Blood Hustler, Magda, the Hoardmaster.
    pub const YOU_COMMIT_A_CRIME: Trigger = Trigger::commits_crime(Players::You);

    /// "Whenever [whose] cast a spell" that `spell` accepts, from `zone`.
    pub const fn casts_from(whose: Players, spell: Filter, zone: Zone) -> Trigger {
        Trigger::of(TriggerEvent::CastsFrom(zone), Subject::A(spell)).whose(whose)
    }

    /// This cast trigger only matches the specified spell number in the turn.
    #[must_use]
    pub const fn numbered(self, cast_number: CastNumber) -> Trigger {
        Trigger {
            cast_number: Some(cast_number),
            ..self
        }
    }

    /// "When this card is put into [whose] graveyard from `from`", or "from anywhere" when
    /// `from` is `None` ([`TriggerEvent::PutIntoGraveyard`]).
    pub const fn put_into_graveyard(whose: Players, from: Option<Zone>) -> Trigger {
        Trigger::of(TriggerEvent::PutIntoGraveyard { from }, Subject::This).whose(whose)
    }

    /// "Whenever a card that `card` accepts leaves [whose] graveyard"
    /// ([`TriggerEvent::LeavesGraveyard`]).
    pub const fn leaves_graveyard(whose: Players, card: Filter) -> Trigger {
        Trigger::of(TriggerEvent::LeavesGraveyard, Subject::A(card)).whose(whose)
    }

    /// "Whenever [whose] discard a card."
    pub const fn discards(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::Discards, Subject::A(Filter::Any)).whose(whose)
    }

    /// Excludes the first card the player actually draws in each of their own draw steps.
    /// This modifier applies to a trigger built with [`Trigger::draws`].
    #[must_use]
    pub const fn except_first_in_draw_step(self) -> Trigger {
        assert!(matches!(self.event, TriggerEvent::Draws(_)));
        Trigger {
            event: TriggerEvent::Draws(Draws::ExceptFirstInDrawStep),
            ..self
        }
    }

    /// "Whenever [whose] draw [their] `n`th card each turn": once a turn, as the `n`th card
    /// is drawn.
    pub const fn draws_nth(whose: Players, n: u8) -> Trigger {
        assert!(n > 0, "the first card drawn is the first");
        Trigger::of(TriggerEvent::Draws(Draws::Nth(n)), Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever [whose] draw a card."
    pub const fn draws(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::Draws(Draws::Each), Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever this creature becomes blocked by a [filter] creature", once for each such
    /// blocker ([`TriggerEvent::BecomesBlocked`]).
    pub const fn becomes_blocked_by(by: &'static Filter) -> Trigger {
        Trigger::of(TriggerEvent::BecomesBlocked { by: Some(by) }, Subject::This)
    }

    /// "Whenever this creature blocks or becomes blocked by a [filter] creature", once for each
    /// such opposing creature ([`TriggerEvent::BlocksOrBecomesBlocked`]).
    pub const fn blocks_or_becomes_blocked_by(by: &'static Filter) -> Trigger {
        Trigger::of(
            TriggerEvent::BlocksOrBecomesBlocked { by: Some(by) },
            Subject::This,
        )
    }

    /// "When the last [kind] counter is removed from this" ([`TriggerEvent::LastCounterRemoved`]).
    pub const fn last_counter_removed(kind: CounterKind) -> Trigger {
        Trigger::of(TriggerEvent::LastCounterRemoved(kind), Subject::This)
    }

    /// "Whenever [subject] becomes tapped" ([`TriggerEvent::BecomesTapped`]).
    pub const fn becomes_tapped(subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::BecomesTapped, subject)
    }

    /// "Whenever [subject] becomes untapped" ([`TriggerEvent::BecomesUntapped`]).
    pub const fn becomes_untapped(subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::BecomesUntapped, subject)
    }

    /// "Whenever [whose] sacrifice [subject]" ([`TriggerEvent::Sacrifices`]).
    pub const fn sacrifices(whose: Players, subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::Sacrifices, subject).whose(whose)
    }

    /// "When [condition]", a state trigger (CR 603.8).
    pub const fn state(condition: &'static Condition) -> Trigger {
        Trigger::of(TriggerEvent::State(condition), Subject::A(Filter::Any))
    }

    /// This trigger, for these players.
    #[must_use]
    pub const fn whose(self, whose: Players) -> Trigger {
        Trigger { whose, ..self }
    }

    /// This trigger as a delayed one (CR 603.7), "the next time": "at the beginning of the
    /// next end step" is `Trigger::step(TurnStep::End, Players::EachPlayer).next()`.
    #[must_use]
    pub const fn next(self) -> Trigger {
        Trigger {
            delayed: true,
            ..self
        }
    }

    /// This trigger as a delayed one with a stated duration
    /// ([CR 603.7b](https://yawgatog.com/resources/magic-rules/#R6037b)): "A delayed
    /// triggered ability will trigger only once—the next time its trigger event occurs—unless
    /// it has a stated duration, such as “this turn.”" It triggers every time its event
    /// happens until `duration` ends: "until your next turn, whenever a creature attacks you
    /// or a planeswalker you control" is
    /// `Trigger::of(TriggerEvent::Attacks, Subject::AttackingYouOrYourPlaneswalkers)
    /// .until(Duration::UntilYourNextTurn)`, made by [`crate::Effect::GrantTrigger`].
    #[must_use]
    pub const fn until(self, duration: Duration) -> Trigger {
        Trigger {
            delayed: true,
            until: Some(duration),
            ..self
        }
    }

    /// "At the beginning of the next turn's [step]", even if this turn has another such step.
    pub const fn next_turn_step(step: TurnStep) -> Trigger {
        Trigger {
            next_turn: true,
            ..Trigger::step(step, Players::EachPlayer).next()
        }
    }

    /// "At the beginning of that turn's [step]": a delayed ability scheduled with an
    /// extra turn, expiring with it if that step never begins (CR 603.7b and CR 614.10a).
    pub const fn during_extra_turn(step: TurnStep) -> Trigger {
        Trigger {
            delayed: true,
            exact_turn: true,
            ..Trigger::step(step, Players::EachPlayer)
        }
    }

    /// Whether this is `event` happening to the object the ability is on, as
    /// [`Trigger::ENTERS`] is of [`TriggerEvent::Enters`].
    #[inline]
    pub fn is_this(&self, event: TriggerEvent) -> bool {
        matches!(self.subject, Subject::This) && self.event == event
    }
}
