//! Listeners: a game's triggered abilities, each under the kind of event it listens to
//! (architecture §6.4), and the triggers the engine has no code to match.
//!
//! A [`Trigger`] is a product of an event, a subject and players, and says more than the
//! engine matches. What it matches is said here, in one place: [`listens_to`] gives a
//! trigger's kind or refuses it, and a game's card table is built only from triggers it
//! gives a kind ([`crate::table::TableError::Trigger`]). The rules' matcher then reads a
//! subject with no case for what was refused, and the players through
//! [`crate::filter::is_for`].
//!
//! Implements: none. Indexes supported triggers for the rules to match.

use vellum_card::{
    Ability, AbilityIx, AbilityKind, CardDef, CopyChange, DamageTaker, Face, FaceIx, Filter,
    Governed, Players, Subject, Trigger, TriggerEvent, Zone, ZoneSet,
};

use crate::event::{EventKind, Listens};
use crate::filter::reads;

mod classify;
pub use classify::{
    AttackTrigger, BlockedTrigger, CastTrigger, ClassifiedTrigger, DamageTrigger, EntersTrigger,
    EventlessTrigger, StepTrigger, TargetedTrigger,
};

/// One triggered ability of a card of the game, under the kind of event it listens to.
#[derive(Clone, Copy, Debug)]
pub struct Listener {
    /// The kind of event it listens to.
    pub kind: EventKind,
    pub face: FaceIx,
    pub ability: AbilityIx,
    pub trigger: &'static Trigger,
    /// The zones its ability works in ([`Ability::zones`]).
    pub zones: ZoneSet,
}

/// The zones other than the battlefield in which the engine matches a triggered ability: the
/// public ones an object of a player is in, where its card is known
/// (see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Graveyard, battlefield,
/// stack, exile, ante, and command are public zones." A card in a library or a hand may yet
/// be dealt anew among its owner's hidden cards, so no ability is matched there.
pub const AWAY: ZoneSet = ZoneSet::GRAVEYARD
    .union(ZoneSet::of(Zone::Exile))
    .union(ZoneSet::STACK);

/// Why the engine cannot match a trigger: the part of it no code reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unmatched {
    /// Its event is not matched against that subject: an object other than the one the
    /// ability is on attacking or dealing damage, the object itself being cast or
    /// discarded, a subject for an event that is about no object, or a mana value compared
    /// with an amount ([`Filter::ManaValueIs`]) for anything but a spell being cast.
    Subject,
    /// Its event is not matched for those players: any but "you", "each opponent" and "each
    /// player", or any but "each player" for an event no player does.
    Whose,
    /// It is delayed and waits for an event other than the beginning of a step or phase, or
    /// its own source leaving the battlefield.
    Delayed,
    /// A cast number was set on another kind of event, or is zero.
    CastNumber,
    /// It works in a zone the engine matches no ability in ([`AWAY`]): a library or a hand.
    Zone,
}

/// What a kind of event is about, as the engine matches it.
enum About {
    /// One object, matched only as the object the ability is on.
    This,
    /// One object or a set of them, matched by a filter.
    Filtered,
    /// One object, matched either way: an ability that looks back in time at the
    /// permanents leaving the battlefield sees each of them, its own permanent among them,
    /// and an ability that triggers on a permanent entering sees each one that enters, its
    /// own permanent or another its filter accepts, as "Whenever a land you control enters"
    /// does.
    Either,
    /// No object.
    Nothing,
}

/// The kind of event a trigger listens to, or why the engine cannot match it. A delayed trigger
/// listens to none (`None`): it waits in the state, not in the table, for the beginning of a step,
/// for its source to leave the battlefield, as Animate Dead's "When this Aura leaves the
/// battlefield", or for another event that names no source permanent, as "until your next turn,
/// whenever a creature attacks you" (see [CR 603.7]): "An effect may create a delayed triggered
/// ability that can do something at a later time."
///
/// [CR 603.7]: https://yawgatog.com/resources/magic-rules/#R6037
///
/// A spell's own "when you cast this spell" is matched where the ability works on the stack
/// (see [CR 113.6k]): "A trigger condition that can't trigger from the battlefield functions in all
/// zones it can trigger from."
///
/// [CR 113.6k]: https://yawgatog.com/resources/magic-rules/#R1136k
#[allow(clippy::too_many_lines)] // One arm per trigger event, subject and player.
pub fn listens_to(trigger: &Trigger, zones: ZoneSet) -> Result<Option<EventKind>, Unmatched> {
    if trigger.next_turn
        && !(trigger.delayed
            && !trigger.exact_turn
            && matches!(trigger.event, TriggerEvent::Step(_))
            && trigger.whose == Players::EachPlayer)
    {
        return Err(Unmatched::Delayed);
    }
    if let Some(number) = trigger.cast_number
        && (!matches!(trigger.event, TriggerEvent::Casts)
            || matches!(
                number,
                vellum_card::trigger::CastNumber::InTurn(0)
                    | vellum_card::trigger::CastNumber::ByCaster(0)
            ))
    {
        return Err(Unmatched::CastNumber);
    }
    let classified = match ClassifiedTrigger::classify(trigger.event) {
        Ok(classified) => classified,
        // Miracle's triggered ability waits for no event: the draw that reveals the card from
        // its owner's hand makes it trigger (see CR 702.94a), so no object listens for it.
        Err(EventlessTrigger::Miracle) if zones == ZoneSet::of(Zone::Hand) => return Ok(None),
        Err(EventlessTrigger::Miracle) => return Err(Unmatched::Zone),
        // A reflexive ability waits for no event: the instruction that names it makes it
        // trigger (see CR 603.12), so no object listens for it.
        Err(EventlessTrigger::Reflexive) if trigger.delayed => return Ok(None),
        // The synthetic departure matches its carried object in `fire_on_leaving`.
        // Printed abilities would need a look-back matcher for their battlefield subject.
        Err(EventlessTrigger::Reflexive | EventlessTrigger::DiesOrExiled) => {
            return Err(Unmatched::Delayed);
        }
        // A room ability waits for no event: venturing moves the venture marker into its room
        // and makes it trigger (see CR 309.4c), so no object listens for it.
        Err(EventlessTrigger::Room) => return Ok(None),
    };
    let kind = classified.kind();
    let (about, has_player) = match classified {
        ClassifiedTrigger::Enters(EntersTrigger::Enters | EntersTrigger::EntersUntapped)
        | ClassifiedTrigger::TurnedFaceUp
        // The permanent tapped or untapped, or counters are put on, any player's.
        | ClassifiedTrigger::Tapped
        | ClassifiedTrigger::Untapped
        // Each blocking pair is an event of its own, so a filter may say which attacker.
        | ClassifiedTrigger::Blocked(_)
        | ClassifiedTrigger::CountersPut(_) => (About::Either, false),
        ClassifiedTrigger::Dies | ClassifiedTrigger::Leaves => (About::Either, trigger.batched),
        ClassifiedTrigger::Attack(AttackTrigger::Attacks)
        | ClassifiedTrigger::Block
        | ClassifiedTrigger::CountersRemoved(_)
        | ClassifiedTrigger::Damage(DamageTrigger::DealsDamage)
        | ClassifiedTrigger::ClassLevel(_)
        | ClassifiedTrigger::BecomesMonstrous
        // The face with the ability is the one up after the event, so only "this" is matched.
        | ClassifiedTrigger::Enters(EntersTrigger::EntersOrTransforms)
        | ClassifiedTrigger::Transformed => (About::This, false),
        // A land played enters the battlefield (see CR 305.1): the matcher reads why it moved.
        ClassifiedTrigger::Enters(EntersTrigger::PlaysLand)
        | ClassifiedTrigger::Attack(AttackTrigger::PlayerAttacks | AttackTrigger::AttacksAlone)
        | ClassifiedTrigger::Tokens
        | ClassifiedTrigger::Cast(_)
        | ClassifiedTrigger::Discard
        | ClassifiedTrigger::CombatDamageBatch
        // The permanent sacrificed, and the player who sacrificed it.
        | ClassifiedTrigger::Sacrificed
        // The spell cast or copied, and its caster or copier.
        | ClassifiedTrigger::CastOrCopy => (About::Filtered, true),
        ClassifiedTrigger::Damage(
            DamageTrigger::DealsCombatDamageToPlayer(_) | DamageTrigger::DealsDamageToPlayer,
        )
        | ClassifiedTrigger::PutIntoGraveyard { .. }
        | ClassifiedTrigger::LeavesGraveyard
        | ClassifiedTrigger::Targeted(_)
        // The exploiting creature, and the exploit ability's controller.
        | ClassifiedTrigger::Exploits
        // The cycled card, "this card" or another, and the cycler.
        | ClassifiedTrigger::Cycled => (About::Either, true),
        ClassifiedTrigger::Step(_)
        | ClassifiedTrigger::Draw(_)
        | ClassifiedTrigger::DesignationTaken(_)
        | ClassifiedTrigger::LifeGained
        | ClassifiedTrigger::LifeLost
        // The criminal.
        | ClassifiedTrigger::Crime
        // The player the Ring tempted.
        | ClassifiedTrigger::RingTempted => (About::Nothing, true),
        ClassifiedTrigger::State(_) => (About::Nothing, false),
        // The permanent dealt damage, any player's; the player dealt damage; the source that
        // dealt damage to the player.
        ClassifiedTrigger::DealtDamage { to, .. } => match to {
            DamageTaker::Permanent => (About::Either, false),
            DamageTaker::Player => (About::Nothing, true),
            DamageTaker::PlayerBySource => (About::Filtered, true),
        },
        ClassifiedTrigger::Chapter { .. } if zones == ZoneSet::BATTLEFIELD => (About::This, false),
        ClassifiedTrigger::Chapter { .. } => return Err(Unmatched::Zone),
        ClassifiedTrigger::Mutated => (About::This, true),
    };
    if !AWAY.union(ZoneSet::BATTLEFIELD).includes(zones) {
        return Err(Unmatched::Zone);
    }
    if matches!(trigger.subject, Subject::AttachedTo) && zones != ZoneSet::BATTLEFIELD {
        return Err(Unmatched::Zone);
    }
    let cast_on_the_stack = trigger.event.is_cast() && zones.contains(Zone::Stack);
    let subject = match (about, trigger.subject) {
        // A delayed ability matched against each attacker of a declaration in turn, in the
        // delayed-trigger store (`vellum_rules`' `delayed_triggers`).
        (
            About::This,
            Subject::A(_) | Subject::Another(_) | Subject::AttackingYouOrYourPlaneswalkers,
        ) if trigger.delayed && kind == EventKind::Attack => Ok(()),
        (About::Filtered, Subject::This) if cast_on_the_stack => Ok(()),
        // "Whenever your Ring-bearer attacks": a filter that accepts one creature at most of
        // each player's, so one declaration of attackers triggers it once at most.
        (About::This, Subject::A(filter))
            if kind == EventKind::Attack && filter.at_most_one_each() =>
        {
            Ok(())
        }
        (About::This | About::Either, Subject::AttachedTo)
            if !matches!(
                kind,
                EventKind::Chapter | EventKind::ClassLevel | EventKind::BecomesMonstrous
            ) =>
        {
            Ok(())
        }
        (About::This | About::Either, Subject::This)
        | (About::Either, Subject::ThisOr(_))
        | (About::Filtered | About::Either, Subject::A(_) | Subject::Another(_))
        | (About::Nothing, Subject::A(Filter::Any)) => Ok(()),
        (About::Filtered | About::Nothing, Subject::This)
        | (About::This | About::Nothing, Subject::A(_) | Subject::Another(_))
        | (About::This | About::Filtered | About::Nothing, Subject::ThisOr(_))
        | (
            _,
            Subject::AttachedTo | Subject::Carried(_) | Subject::AttackingYouOrYourPlaneswalkers,
        ) => Err(Unmatched::Subject),
    };
    let whose = match trigger.whose {
        Players::EachPlayer => Ok(()),
        Players::Enchanted
            if kind == EventKind::Step && !trigger.delayed && zones == ZoneSet::BATTLEFIELD =>
        {
            Ok(())
        }
        ref players if has_player && reads(players) => Ok(()),
        Players::You
        | Players::EachOpponent
        | Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::GiftRecipient
        | Players::SubgameNonwinners
        | Players::EachOther(_) => Err(Unmatched::Whose),
    };
    subject.and(whose)?;
    // Only the matcher of a cast reads the amount a spell's mana value is compared with
    // (`vellum_rules`' trigger matcher, [`Filter::ManaValueIs`]).
    if let Subject::A(filter) | Subject::Another(filter) | Subject::ThisOr(filter) = trigger.subject
        && filter.reads_amount().is_some()
        && kind != EventKind::Cast
    {
        return Err(Unmatched::Subject);
    }
    if trigger.delayed {
        delayed(trigger, kind)
    } else {
        Ok(Some(kind))
    }
}

/// Where a delayed trigger whose event is of `kind` waits: in the state (`None`), for a step's
/// beginning or its source's leaving, which their own paths match, or for another event, which
/// is offered to the delayed-trigger store as it happens (`vellum_rules`' `trigger`).
fn delayed(trigger: &Trigger, kind: EventKind) -> Result<Option<EventKind>, Unmatched> {
    let once = trigger.until.is_none();
    match kind {
        EventKind::Step if once && !matches!(trigger.event, TriggerEvent::FirstStep(_)) => Ok(None),
        EventKind::Leaves if once && matches!(trigger.subject, Subject::This) => Ok(None),
        // Other events are offered to the delayed-trigger store as they happen, matched as a
        // permanent's ability is but with no source permanent to name ("this").
        EventKind::Enters
        | EventKind::Attack
        | EventKind::Block
        | EventKind::Damage
        | EventKind::Tokens
        | EventKind::Cast
        | EventKind::Discard
        | EventKind::Draw
        | EventKind::Targeted
        | EventKind::TurnedFaceUp
        | EventKind::DesignationTaken
        | EventKind::CombatDamageBatch
            if !matches!(trigger.subject, Subject::This | Subject::AttachedTo) =>
        {
            Ok(None)
        }
        EventKind::Enters
        | EventKind::Attack
        | EventKind::Block
        | EventKind::Damage
        | EventKind::Tokens
        | EventKind::Cast
        | EventKind::Discard
        | EventKind::Draw
        | EventKind::Targeted
        | EventKind::TurnedFaceUp
        | EventKind::DesignationTaken
        | EventKind::CombatDamageBatch
        | EventKind::Step
        | EventKind::Leaves
        | EventKind::Dies
        | EventKind::State
        | EventKind::Mutated
        | EventKind::Chapter
        | EventKind::ClassLevel
        | EventKind::BecomesMonstrous
        | EventKind::PutIntoGraveyard
        | EventKind::LeavesGraveyard
        | EventKind::Blocked
        | EventKind::CountersRemoved
        | EventKind::DealtDamage
        | EventKind::Tapped
        | EventKind::Untapped
        | EventKind::LifeGained
        | EventKind::LifeLost
        | EventKind::Sacrificed
        | EventKind::Cycled
        | EventKind::CountersPut
        | EventKind::Crime
        | EventKind::SpellCopied
        | EventKind::Transformed
        | EventKind::RingTempted => Err(Unmatched::Delayed),
    }
}

/// The listeners of a card's faces, and the events the game must produce for its
/// delayed triggers and for its abilities that are matched against an event of a kind other
/// than the one they are indexed under. Delayed abilities wait in state (see CR 603.7); they do not
/// belong in the index of abilities that work in a zone.
pub(crate) fn of(def: &CardDef) -> Result<(Vec<Listener>, Listens), Unmatched> {
    let mut listeners = Vec::new();
    let mut delayed_events = Listens::NONE;
    for (face, at) in def.face_ixs().zip(def.faces) {
        for (index, ability) in at.abilities.iter().enumerate() {
            let Some(trigger) = ability.trigger() else {
                continue;
            };
            if let Some(kind) = listens_to(trigger, ability.zones())? {
                // An "enters or transforms into" ability is indexed under entries, and the
                // game must also produce the transform events it is matched against.
                if trigger.event == TriggerEvent::EntersOrTransformsInto {
                    delayed_events |= Listens::event(EventKind::Transformed);
                }
                let index = u8::try_from(index).expect("a face of at most 64 abilities");
                listeners.push(Listener {
                    kind,
                    face,
                    ability: AbilityIx::new(index),
                    trigger,
                    zones: ability.zones(),
                });
            } else if trigger.delayed && trigger.event == TriggerEvent::CombatDamageBatch {
                // Combat only emits damage batches in games with a subscriber.
                delayed_events |= Listens::event(EventKind::CombatDamageBatch);
            }
        }
    }
    Ok((listeners, delayed_events))
}

/// The grants of `face` that a copy exception of it gives ([`CopyChange::Has`]): read as part of
/// a copy's copiable values (see [CR 707.9a]), not through what a continuous effect grants.
///
/// [CR 707.9a]: https://yawgatog.com/resources/magic-rules/#R7079a
pub(crate) fn given_by_exception(face: &Face, grant: usize) -> bool {
    (face.excepts.iter())
        .flat_map(|exception| exception.0)
        .any(|change| matches!(*change, CopyChange::Has(ix) if ix.index() == grant))
}

/// The kinds of event the triggered abilities that the copy exceptions of `def` give listen
/// to ([`given_by_exception`]), matched for each permanent whose copiable values carry the
/// exception (`vellum_rules`' `trigger`), and the first of them the engine cannot match.
pub(crate) fn given(def: &CardDef) -> Result<Listens, Unmatched> {
    let mut kinds = Listens::NONE;
    for face in def.faces {
        for (i, ability) in face.grants.iter().enumerate() {
            let Some(trigger) = ability.trigger() else {
                continue;
            };
            if !given_by_exception(face, i) {
                continue;
            }
            if let Some(kind) = listens_to(trigger, ability.zones())? {
                kinds |= Listens::event(kind);
            }
        }
    }
    Ok(kinds)
}

/// Whether the engine finds `ability` wherever it says it works (see [CR 113.6b]): "An ability
/// that states which zones it functions in functions only from those zones." A triggered
/// ability is matched on the battlefield and in the zones of [`AWAY`] ([`listens_to`]).
/// Priority decisions find activated abilities on the battlefield and in hands, graveyards,
/// and exile, and a card's own permissions in its graveyard. Casting reads a spell's own
/// cost changes and mana spending prohibition on the stack, and priority its split second. A search finds the casting permissions
/// of cards in the library. The mana solver finds a mana ability that exiles its card from its
/// owner's hand ([`crate::table::is_hand_mana`]) in the payer's hand. Other abilities are found
/// in the usual zone for their kind.
///
/// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
pub fn found_where_it_works(ability: &Ability) -> bool {
    const ACTIVATION_ZONES: ZoneSet = ZoneSet::BATTLEFIELD
        .union(ZoneSet::of(Zone::Hand))
        .union(ZoneSet::GRAVEYARD)
        .union(ZoneSet::EXILE);
    match ability.kind() {
        AbilityKind::Triggered => true,
        AbilityKind::Activated => {
            let zones = ability.zones();
            !zones.is_empty() && ACTIVATION_ZONES.includes(zones)
        }
        AbilityKind::Static => {
            ability.works_where_its_kind_does()
                || (ability.permits_cast_while_searching()
                    && ability.zones() == ZoneSet::of(Zone::Library))
                || ((ability.is_escape()
                    || ability.self_cast_zone() == Some(Zone::Graveyard)
                    || ability.self_cast_using().is_some())
                    && ability.zones() == ZoneSet::GRAVEYARD)
                // A spell's own change to what it costs is read of its face as its cost is
                // determined, when it is on the stack (see CR 601.2a).
                // Priority reads a spell's split second while it is on the stack (see
                // CR 702.61a).
                || (ability.zones() == ZoneSet::STACK
                    && (ability.forbids_spending_mana()
                        || ability.is_split_second()
                        || ability.rule().is_some_and(|rule| {
                            matches!(rule.what, Governed::SpellCosts { .. })
                        })))
                // A companion ability works outside the game, which is no zone: the rules read
                // it of the sideboard's cards before the game begins.
                || (ability.companion_condition().is_some() && ability.zones().is_empty())
                // An action from an opening hand works in no zone either: the rules read it of
                // the cards in the opening hands, once, before the first turn (see CR 103.6).
                || (ability.acts_from_opening_hand() && ability.zones().is_empty())
                // A keyword that lets a card be one of two commanders works before a Commander
                // game begins (see CR 702.124a), so in no zone of a game of two.
                || (ability.commander_keyword_of().is_some() && ability.zones().is_empty())
                // Casting reads a splice ability of the cards in the caster's hand (see
                // CR 702.47a).
                || (ability.splice().is_some() && ability.zones() == ZoneSet::of(Zone::Hand))
        }
        AbilityKind::Mana => {
            ability.works_where_its_kind_does() || crate::table::is_hand_mana(ability)
        }
        // A discard reads madness of the card it moves from a hand (see CR 702.35a), and a
        // move reads the moving card's own replacement of its move, "from anywhere", in every
        // zone it says it works in (see CR 113.6b).
        AbilityKind::Replacement => {
            ability.works_where_its_kind_does()
                || (ability.is_madness() && ability.zones() == ZoneSet::of(Zone::Hand))
                || (ability.replaces_own_move() && !ability.zones().is_empty())
        }
        AbilityKind::Spell | AbilityKind::ManaChange => ability.works_where_its_kind_does(),
    }
}

/// The kind of event a triggered ability that another object grants to a permanent listens
/// to, if the engine matches it as a granted one (`vellum_rules`' `trigger`): one that works on
/// the battlefield and listens to an event matched against each permanent as the event happens
/// (see [CR 603.2]): "Whenever a game event or game state matches a triggered ability's trigger
/// event, that ability automatically triggers."
///
/// A trigger that looks back in time, "dies" or "leaves the battlefield", is refused: it is
/// matched against the permanent just before it left (see [CR 603.10a]), when what a permanent
/// was granted would have to be kept for the permanent that left. A state trigger, a chapter
/// ability, a Class level and a mutation are matched on paths of their own, which read only a
/// face's own abilities, so they are refused too.
///
/// [CR 603.2]: https://yawgatog.com/resources/magic-rules/#R6032
/// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
pub fn granted_kind(ability: &Ability) -> Option<EventKind> {
    let trigger = ability.trigger()?;
    if ability.zones() != ZoneSet::BATTLEFIELD {
        return None;
    }
    match listens_to(trigger, ability.zones()) {
        Ok(Some(
            kind @ (EventKind::Enters
            | EventKind::Attack
            | EventKind::Block
            | EventKind::Damage
            | EventKind::Step
            | EventKind::Tokens
            | EventKind::Cast
            | EventKind::Discard
            | EventKind::Draw
            | EventKind::Targeted
            | EventKind::TurnedFaceUp
            | EventKind::Blocked),
        )) => Some(kind),
        Ok(
            Some(
                EventKind::Dies
                | EventKind::Leaves
                | EventKind::State
                | EventKind::Mutated
                | EventKind::Chapter
                | EventKind::ClassLevel
                | EventKind::BecomesMonstrous
                | EventKind::DesignationTaken
                | EventKind::CombatDamageBatch
                | EventKind::PutIntoGraveyard
                | EventKind::LeavesGraveyard
                | EventKind::CountersRemoved
                | EventKind::DealtDamage
                | EventKind::Tapped
                | EventKind::Untapped
                | EventKind::LifeGained
                | EventKind::LifeLost
                | EventKind::Sacrificed
                | EventKind::Cycled
                | EventKind::CountersPut
                | EventKind::Crime
                | EventKind::SpellCopied
                | EventKind::Transformed
                | EventKind::RingTempted,
            )
            | None,
        )
        | Err(_) => None,
    }
}

/// Whether the engine reads `ability` when another object grants it to a permanent
/// (see [CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters, ability-removing
/// effects, and effects that say an object can't have an ability are applied." An activated
/// ability or a plain mana ability (`table::is_simple`) is offered from the abilities the
/// permanent has ([`crate::State::abilities`]), a static ability's continuous effect is
/// applied by the layers, and a triggered ability of [`granted_kind`] is matched from the rows
/// of the table of grants each permanent has. Every other kind is found only through what the
/// card table records of each face's own abilities, so a granted one would silently do
/// nothing: another triggered ability is matched only from the listeners of the faces' own
/// abilities ([`of`]), and a replacement effect or a rule change only through the faces'
/// replacement and rule masks.
///
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
pub fn read_when_granted(ability: &Ability) -> bool {
    match ability.kind() {
        AbilityKind::Activated => ability.works_where_its_kind_does(),
        // A granted effect on objects in every zone would leave the battlefield's layers for
        // reads the kernel makes from the face of the permanent with it (`crate::query::zone_characteristics`),
        // and the granted one is on no face.
        // Toxic is read from the abilities a creature has (`crate::State::abilities`) as its
        // combat damage is dealt. See CR 702.164c: "Combat damage dealt to a player by a
        // creature with toxic causes that creature's controller to give the player a number of
        // poison counters equal to that creature's total toxic value, in addition to the
        // damage's other results."
        AbilityKind::Static if ability.toxic_value().is_some() => true,
        AbilityKind::Static => {
            ability
                .layer()
                .is_some_and(|spec| !matches!(spec.affected, vellum_card::Objects::Everywhere(_)))
                && ability.rule().is_none()
                && ability.replacement().is_none()
        }
        // An Aura's enchant ability is what its spell ability targets. See CR 702.5a:
        // "The enchant ability restricts what an Aura spell can target and what an Aura can
        // enchant." The rules read the enchant abilities an Aura has through the query of its
        // abilities (`State::abilities`), as Animate Dead gains "enchant creature put onto the
        // battlefield with this Aura".
        AbilityKind::Spell => !ability.targets().is_empty(),
        AbilityKind::Mana => crate::table::is_simple(ability),
        AbilityKind::Triggered => granted_kind(ability).is_some(),
        AbilityKind::Replacement | AbilityKind::ManaChange => false,
    }
}

#[cfg(test)]
mod tests {
    use vellum_card::{Objects, TurnStep, Types};

    use super::*;

    const B: ZoneSet = ZoneSet::BATTLEFIELD;

    #[test]
    fn a_trigger_listens_to_the_kind_of_its_event() {
        let creature = Filter::Types(Types::CREATURE);
        for (trigger, kind) in [
            (Trigger::ENTERS, EventKind::Enters),
            (
                Trigger::of(TriggerEvent::Enters, Subject::A(creature)),
                EventKind::Enters,
            ),
            (Trigger::DIES, EventKind::Dies),
            (
                Trigger::of(TriggerEvent::Dies, Subject::A(creature)),
                EventKind::Dies,
            ),
            (
                Trigger::of(TriggerEvent::Leaves, Subject::This),
                EventKind::Leaves,
            ),
            (Trigger::ATTACKS, EventKind::Attack),
            (Trigger::attack(Players::EachOpponent), EventKind::Attack),
            (Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER, EventKind::Damage),
            (
                Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER.whose(Players::EachOpponent),
                EventKind::Damage,
            ),
            (
                Trigger::step(TurnStep::Upkeep, Players::EachPlayer),
                EventKind::Step,
            ),
            (Trigger::main_phase(Players::You), EventKind::Step),
            (
                Trigger::creates_tokens(Players::You, creature),
                EventKind::Tokens,
            ),
            (
                Trigger::casts(Players::EachOpponent, creature),
                EventKind::Cast,
            ),
            (Trigger::discards(Players::You), EventKind::Discard),
            (Trigger::draws(Players::EachPlayer), EventKind::Draw),
            (
                Trigger::state(&vellum_card::Condition::WonFlip),
                EventKind::State,
            ),
        ] {
            assert_eq!(listens_to(&trigger, B), Ok(Some(kind)), "{trigger:?}");
        }
    }

    /// A delayed trigger is in no index: it waits in the state for its step.
    #[test]
    fn a_delayed_trigger_waits_for_a_step_and_listens_to_nothing() {
        let end = Trigger::step(TurnStep::End, Players::EachPlayer).next();
        assert_eq!(listens_to(&end, B), Ok(None));
        assert_eq!(
            listens_to(&Trigger::main_phase(Players::You).next(), B),
            Ok(None)
        );
        // Another event is offered to the delayed-trigger store as it happens, so long as the
        // trigger names no source permanent, which a delayed ability has none of.
        assert_eq!(
            listens_to(&Trigger::draws(Players::You).next(), B),
            Ok(None)
        );
        assert_eq!(
            listens_to(&Trigger::ENTERS.next(), B),
            Err(Unmatched::Delayed)
        );
    }

    #[test]
    fn a_delayed_trigger_with_a_duration_waits_for_its_event_in_the_state() {
        let attacks = Trigger::of(
            TriggerEvent::Attacks,
            Subject::AttackingYouOrYourPlaneswalkers,
        );
        let until = attacks.until(vellum_card::Duration::UntilYourNextTurn);
        assert_eq!(listens_to(&until, B), Ok(None));
        let creature = Subject::A(Filter::Types(Types::CREATURE));
        assert_eq!(
            listens_to(
                &Trigger::of(TriggerEvent::Attacks, creature)
                    .until(vellum_card::Duration::EndOfTurn),
                B
            ),
            Ok(None)
        );
        // A permanent's ability is matched on its own attacks only.
        assert_eq!(listens_to(&attacks, B), Err(Unmatched::Subject));
        // A step's beginning is matched by `fire_step`, which removes what fires.
        assert_eq!(
            listens_to(
                &Trigger::step(TurnStep::Upkeep, Players::EachPlayer)
                    .until(vellum_card::Duration::UntilYourNextTurn),
                B
            ),
            Err(Unmatched::Delayed)
        );
    }

    #[test]
    fn synthetic_departure_is_refused_in_card_abilities() {
        let printed = Trigger::of(TriggerEvent::DiesOrExiled, Subject::AttachedTo);
        assert_eq!(listens_to(&printed, B), Err(Unmatched::Delayed));
    }

    #[test]
    fn a_subject_the_engine_does_not_match_is_refused() {
        let creature = Subject::A(Filter::Types(Types::CREATURE));
        for trigger in [
            // Another object attacking.
            Trigger::of(TriggerEvent::Attacks, creature),
            // The object itself where the event is matched by a filter.
            Trigger::of(TriggerEvent::Casts, Subject::This),
            Trigger::of(TriggerEvent::Discards, Subject::This),
            Trigger::of(TriggerEvent::CreatesTokens, Subject::This),
            Trigger::of(TriggerEvent::PlayerAttacks, Subject::This),
            // A subject where the event is about no object.
            Trigger::of(TriggerEvent::Step(TurnStep::Upkeep), creature),
            Trigger::of(TriggerEvent::MainPhase, Subject::This),
            Trigger::of(TriggerEvent::Draws(vellum_card::Draws::Each), creature),
        ] {
            assert_eq!(
                listens_to(&trigger, B),
                Err(Unmatched::Subject),
                "{trigger:?}"
            );
        }
    }

    /// Combat damage to a player is matched against a filter of the creature that dealt it, as
    /// the monarch's "whenever a creature deals combat damage to the monarch" says.
    #[test]
    fn a_filtered_creature_dealing_combat_damage_is_matched() {
        let trigger = Trigger {
            subject: Subject::A(Filter::Types(Types::CREATURE)),
            ..Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER
        };
        assert_eq!(listens_to(&trigger, B), Ok(Some(EventKind::Damage)));
    }

    #[test]
    fn players_the_engine_does_not_match_are_refused() {
        for trigger in [
            // An event no player does.
            Trigger::ENTERS.whose(Players::You),
            Trigger::DIES.whose(Players::EachOpponent),
            Trigger::ATTACKS.whose(Players::You),
            // Players a trigger event cannot be read for.
            Trigger::casts(Players::ThatPlayer, Filter::Any),
            Trigger::draws(Players::ControllerOf(Objects::This)),
            Trigger::step(TurnStep::Upkeep, Players::OwnerOf(Objects::This)),
        ] {
            assert_eq!(
                listens_to(&trigger, B),
                Err(Unmatched::Whose),
                "{trigger:?}"
            );
        }
    }

    /// A spell's own cast is matched only where its ability works on the stack, and nothing
    /// is matched in a hidden zone.
    #[test]
    fn where_an_ability_works_decides_what_is_matched() {
        let cast_this = Trigger::of(TriggerEvent::Casts, Subject::This);
        assert_eq!(listens_to(&cast_this, B), Err(Unmatched::Subject));
        assert_eq!(
            listens_to(&cast_this, ZoneSet::STACK),
            Ok(Some(EventKind::Cast))
        );
        let draws = Trigger::draws(Players::You);
        assert_eq!(
            listens_to(&draws, ZoneSet::GRAVEYARD),
            Ok(Some(EventKind::Draw))
        );
        assert_eq!(listens_to(&draws, ZoneSet::ALL), Err(Unmatched::Zone));
    }
}
