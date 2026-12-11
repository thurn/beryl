//! Attach ([CR 701.3](https://yawgatog.com/resources/magic-rules/#R7013)).
//!
//! Implements: CR 301.5c, CR 303.4d, CR 701.3, CR 702.5a, CR 702.5c, CR 702.16c, CR 702.16d, CR 702.103b, CR 702.151b

use vellum_card::{AbilityKind, ObjectAbility, Objects, TargetKind, TargetSpec};
use vellum_kernel::event::Event;
use vellum_kernel::memos::LinkKind;
use vellum_kernel::reference::Permanent;

use crate::card::{Subtype, Types};
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::protection;
use crate::state::{Continuous, Duration, LayerChange, State};
use crate::table::{Capability, GameTable};

/// Whether the Aura in `aura`, on the battlefield, may enchant the object in `host`, on the
/// battlefield or in a graveyard.
///
/// [CR 702.5c](https://yawgatog.com/resources/magic-rules/#R7025c): "If an Aura has
/// multiple instances of enchant, all of them apply. ... The Aura can enchant only objects or
/// players that match all of its enchant abilities." An
/// Aura's enchant abilities are what the spell abilities it has now target
/// ([`State::abilities`](crate::state::State::abilities)): its own, less one an effect
/// removed, and one an effect granted, as Animate Dead loses "enchant creature card in a
/// graveyard" and gains "enchant creature put onto the battlefield with this Aura". An Aura
/// with none left is restricted by none.
///
/// [CR 303.4d](https://yawgatog.com/resources/magic-rules/#R3034d): "An Aura can't enchant
/// itself. ... An Aura that's also a creature can't enchant anything."
pub fn may_enchant<L: Layout>(s: &State<L>, t: &GameTable, aura: L::Slot, host: L::Slot) -> bool {
    if aura == host || is_creature(s, aura) {
        return false;
    }
    may_enchant_host(s, t, aura, |ability, spec| {
        enchantable(s, t, spec, aura, host, ability)
    })
}

/// Whether the Aura in `aura` is also a creature, which can't enchant anything (CR 303.4d).
fn is_creature<L: Layout>(s: &State<L>, aura: L::Slot) -> bool {
    s.derived(aura).types.contains(Types::CREATURE)
}

/// Whether an Aura can enchant a player. Enchant abilities govern the attachment
/// ([CR 702.5a]): "The enchant ability restricts what an Aura spell can target
/// and what an Aura can enchant." Protection also restricts the attachment, even
/// if the Aura entered without targeting (see [CR 702.16j]): "Such a permanent or
/// player can't be targeted by spells or abilities and can't be enchanted by Auras."
///
/// [CR 702.5a]: https://yawgatog.com/resources/magic-rules/#R7025a
/// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
pub(crate) fn may_enchant_player<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    aura: L::Slot,
    player: Seat,
) -> bool {
    s.players().contains(player)
        && !is_creature(s, aura)
        && !crate::continuous::rule_change::protected_from_everything(s, t, player)
        && may_enchant_host(s, t, aura, |_, spec| {
            !spec.put_with_this && crate::casting::player_matches(spec, player, s.controller(aura))
        })
}

fn may_enchant_host<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    aura: L::Slot,
    allows: impl Fn(ObjectAbility, &TargetSpec) -> bool,
) -> bool {
    if s.derived(aura).types.contains(Types::CREATURE) {
        return false;
    }
    s.abilities(t, aura)
        .filter(|(_, ability)| ability.kind() == AbilityKind::Spell)
        .all(|(ability, printed)| {
            crate::coverage::hit(printed);
            printed.targets().iter().all(|spec| allows(ability, spec))
        })
        && (!t.can(Capability::AttachmentStateChecks) || bestowed_allows(s, t, aura, &allows))
}

/// Whether the enchant creature a bestowed Aura gains allows the attachment `allows` asks
/// about ([CR 702.103b]): "As a spell cast bestowed is put onto the stack, it becomes an Aura
/// enchantment and gains enchant creature. It is a bestowed Aura spell, and the permanent it
/// becomes as it resolves will be a bestowed Aura." Its face lists none of its own. Another
/// Aura has no such ability, so it allows any.
///
/// [CR 702.103b]: https://yawgatog.com/resources/magic-rules/#R702103b
#[cold]
#[inline(never)]
fn bestowed_allows<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    aura: L::Slot,
    allows: impl Fn(ObjectAbility, &TargetSpec) -> bool,
) -> bool {
    !s.bestowed(t, aura)
        || vellum_card::BESTOW_ENCHANT
            .targets()
            .iter()
            .all(|spec| allows(ObjectAbility::own(0), spec))
}

/// Whether one enchant ability, the target spec of an Aura's spell ability, allows the Aura in
/// `aura` to enchant the object in `host`: an object in the zone the spec chooses from, which
/// passes its filter read for the Aura's controller and is not protected from the Aura
/// ([CR 702.16c]): "A permanent or player with protection can’t be enchanted by Auras that
/// have the stated quality."
///
/// [CR 702.16c]: https://yawgatog.com/resources/magic-rules/#R70216c
fn enchantable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    aura: L::Slot,
    host: L::Slot,
    ability: ObjectAbility,
) -> bool {
    let zone = s.object(host).zone();
    let in_zone = match spec.kind {
        TargetKind::Permanent | TargetKind::PermanentOrPlayer | TargetKind::SpellOrPermanent => {
            zone == crate::state::Zone::Battlefield
        }
        TargetKind::GraveyardCard => zone == crate::state::Zone::Graveyard,
        // This host is an object. The engine has no attachment to a spell or ability.
        TargetKind::Player
        | TargetKind::Spell
        | TargetKind::Ability
        | TargetKind::ActivatedAbility
        | TargetKind::TriggeredAbility
        | TargetKind::SpellOrTriggeredAbility
        | TargetKind::SpellOrAbility => false,
    };
    in_zone
        && (!spec.put_with_this
            || s.linked(LinkKind::PutOntoBattlefieldWith, s.object_ref(aura))
                .contains(host))
        && spec.filter.matches_x(
            s,
            t,
            host,
            s.controller(aura),
            &s.ability_words(aura, ability),
            0,
        )
        && !protection::protected(s, t, host, aura)
}

/// Whether the Equipment in `equipment` may be attached to the permanent in `host`, both on
/// the battlefield.
///
/// [CR 301.5c](https://yawgatog.com/resources/magic-rules/#R3015c): "An Equipment that's also
/// a creature can't equip a creature unless that Equipment has reconfigure ... An Equipment
/// that loses the subtype 'Equipment' can't equip a creature. An Equipment can't equip
/// itself." Whether it has reconfigure is read from its copiable values, so an Equipment
/// creature with reconfigure may be attached by any effect, as Lion Sash's ruling says of
/// Brass Squire's.
///
/// [CR 701.3b](https://yawgatog.com/resources/magic-rules/#R7013b): "If an effect tries to
/// attach an object that isn't an Aura, Equipment, or Fortification to another object or
/// player, the effect does nothing and the first object doesn't move." An Aura is asked
/// whether its enchant abilities allow the host instead.
///
/// [CR 702.16d](https://yawgatog.com/resources/magic-rules/#R70216d): "A permanent with
/// protection can’t be equipped by Equipment that have the stated quality".
pub(crate) fn may_equip_in<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    equipment: L::Slot,
    host: L::Slot,
) -> bool {
    let (gear, creature) = (s.derived(equipment), s.derived(host));
    let is_equipment = t.subtypes().has(Subtype::Equipment).of(gear.subtypes);
    is_equipment
        && equipment != host
        && (!gear.types.contains(Types::CREATURE) || reconfigures(s, t, equipment))
        && creature.types.contains(Types::CREATURE)
        && !protection::protected(s, t, host, equipment)
}

/// Whether the Equipment in `equipment` may stay attached to the permanent in `host`: it may
/// be attached there ([`may_equip_in`]), and it is not a creature. An Equipment with reconfigure
/// stops being a creature as it is attached (CR 702.151b), so one that is a creature while
/// attached became one after that, and becomes unattached, as Lion Sash's ruling says of
/// March of the Machines.
pub(crate) fn may_stay_equipped<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    equipment: L::Slot,
    host: L::Slot,
) -> bool {
    !s.derived(equipment).types.contains(Types::CREATURE) && may_equip_in(s, t, equipment, host)
}

/// Whether the permanent in `slot` has reconfigure in its copiable values.
#[cold]
#[inline(never)]
fn reconfigures<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.definition(slot).facts(t).reconfigures()
}

/// Ends the effects that last until `permanent` becomes unattached (CR 702.151b, and see
/// [CR 701.3d](https://yawgatog.com/resources/magic-rules/#R7013d)): "If an Aura, Equipment, or
/// Fortification that was attached to an object or player ceases to be attached to it, that
/// counts as". Every path that unattaches a permanent, or attaches one
/// that is attached to something else, calls it.
pub(crate) fn end_while_attached<L: Layout>(s: &mut State<L>, permanent: Permanent<L>) {
    s.end_while_attached(permanent);
}

/// Unattaches `permanent` from what it is attached to, leaving it on the battlefield, and ends
/// what lasted while it was attached ([`end_while_attached`]).
pub(crate) fn unattach<L: Layout>(s: &mut State<L>, permanent: Permanent<L>) {
    s.unattach(permanent);
    end_while_attached(s, permanent);
}

/// Reconfigure's rule ([CR 702.151b]): "Attaching an Equipment with reconfigure to another
/// creature causes the Equipment to stop being a creature until it becomes unattached from
/// that creature." An effect, not a reading of its abilities, so it goes on if the Equipment
/// loses them, and its timestamp is the attachment's: an earlier effect that makes it a
/// creature loses to it, and a later one wins (Lion Sash's rulings). Its type change also
/// drops the creature types it had (see [CR 205.1a]): "If an object's card type is removed,
/// the subtypes correlated with that card type will remain if they are also the subtypes of a
/// card type the object currently has; otherwise, they are also removed".
///
/// [CR 702.151b]: https://yawgatog.com/resources/magic-rules/#R702151b
/// [CR 205.1a]: https://yawgatog.com/resources/magic-rules/#R2051a
#[cold]
#[inline(never)]
fn stop_being_a_creature<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    equipment: Permanent<L>,
) -> Result<(), Full> {
    if !reconfigures(s, t, equipment.slot()) {
        return Ok(());
    }
    let change = Continuous::Layer(equipment, LayerChange::RemoveTypes(Types::CREATURE));
    let source = s.card_really_is(equipment.slot());
    s.start_effect(source, change, Duration::WhileAttached)
}

/// [`Effect::Attach`](vellum_card::Effect::Attach): "Attach [an Equipment] to [a creature]",
/// or "attach this Aura to it". The outcome is what moved, if it did.
///
/// [CR 701.3b](https://yawgatog.com/resources/magic-rules/#R7013b): "If an effect tries to
/// attach an Aura, Equipment, or Fortification to an object or player it can't be attached
/// to, the Aura, Equipment, or Fortification doesn't move. If an effect tries to attach an
/// Aura, Equipment, or Fortification to the object or player it's already attached to, the
/// effect does nothing." An Equipment or a creature that has left the battlefield is not
/// there to attach (see CR 400.7), and an Equipment can't equip more than one creature
/// (see CR 301.5c), so the instruction moves at most one Equipment onto one creature. An Aura moves
/// onto what its enchant abilities allow ([`may_enchant`]).
///
/// When the instruction names several objects to attach to, as living weapon does after an
/// effect such as Doubling Season's made two Germs, the attachment goes to one of them, the
/// one in the lowest slot. Batterskull's ruling is that "the Equipment becomes attached to one
/// of them"; the Germs are identical tokens, so which one is not observable.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    to: Objects,
) -> Result<Outcome<L>, Full> {
    let (Some(attached), Some(host)) = (
        run.permanents(objects).slots().sole(),
        run.permanents(to).slots().min(|slot| slot),
    ) else {
        return Ok(Outcome::NOTHING);
    };
    let game = run.game();
    let (s, t) = (&*game.state, game.table);
    let aura = t
        .subtypes()
        .has(Subtype::Aura)
        .of(s.derived(attached).subtypes);
    let may = if aura {
        may_enchant(s, t, attached, host)
    } else {
        may_equip_in(s, t, attached, host)
    };
    if s.object(attached).attached_to() == Some(host) || !may {
        return Ok(Outcome::NOTHING);
    }
    let attached = crate::zones::tokens::stack::split_one(game.state, attached)?;
    let host = crate::zones::tokens::stack::split_one(game.state, host)?;
    let attachment = game
        .state
        .permanent_at(attached)
        .expect("a selected attachment");
    let target = game.state.permanent_at(host).expect("a selected host");
    // Moving from another host is becoming unattached from it (see CR 701.3d).
    if game.state.object(attached).attached_to().is_some() {
        end_while_attached(game.state, attachment);
    }
    game.state.attach(attachment, target);
    if !aura {
        stop_being_a_creature(game.state, game.table, attachment)?;
    }
    game.sink.note(Event::Attached {
        slot: attached,
        host,
    });
    Ok(Outcome::acted_on(
        game.state,
        crate::bitboard::Bitboard::single(attached),
    ))
}

/// [`Effect::Unattach`](vellum_card::Effect::Unattach): "Unattach [objects]", as reconfigure's
/// second ability says ([CR 701.3d]): "To 'unattach' an Equipment from a creature means to move
/// it away from that creature so the Equipment is on the battlefield but is not equipping
/// anything." An object attached to nothing is left as it is. The outcome is those unattached.
///
/// [CR 701.3d]: https://yawgatog.com/resources/magic-rules/#R7013d
pub(crate) fn unattach_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Outcome<L> {
    let mut left = run.permanents(objects);
    let mut moved = crate::bitboard::Bitboard::EMPTY;
    while let Some(permanent) = run.state().next_permanent(&mut left) {
        if run.state().object(permanent.slot()).attachment().is_none() {
            continue;
        }
        unattach(run.game().state, permanent);
        moved.insert(permanent.slot());
    }
    Outcome::acted_on(run.state(), moved)
}
