//! The power and toughness the view tells of a creature card outside the battlefield whose
//! ability defines them.

use beryl_card::Modification;
use beryl_engine::card::{FaceIx, Types};
use beryl_engine::{GameTable, Layout, Observation, Zone};

use super::PowerToughness;
use super::build::name;

/// The power and toughness of a face-up creature card the viewer can see in a graveyard, on
/// the stack or in exile, where its face prints `*` for them, so that they show as the numbers
/// the card's characteristic-defining ability makes them now
/// ([CR 604.3](https://yawgatog.com/resources/magic-rules/#R6043)): "Characteristic-defining
/// abilities function in all zones." A card whose name the viewer cannot see has no number
/// told, and one with printed numbers shows those, which the card's face already draws.
fn of<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> Option<PowerToughness> {
    let o = obs.object(slot);
    if !matches!(o.zone(), Zone::Graveyard | Zone::Stack | Zone::Exile) || o.face() == FaceIx::DOWN
    {
        return None;
    }
    name(t, obs, slot)?;
    let face = t.def(obs.card(slot)?).face(o.face());
    // Only a face with an ability that sets its power or both numbers, as the card table
    // admits one ("power is equal to ..."), has numbers other than the ones it prints.
    let defines = face.abilities.iter().any(|ability| {
        ability.layer().is_some_and(|spec| {
            (spec.modifications.iter())
                .any(|m| matches!(m, Modification::SetPower(_) | Modification::SetPt(..)))
        })
    });
    if !face.types.contains(Types::CREATURE) || !defines {
        return None;
    }
    Some(PowerToughness {
        power: beryl_engine::SignedNumber::to_i32_saturating(obs.shown().power(t, slot)),
        toughness: beryl_engine::SignedNumber::to_i32_saturating(obs.shown().toughness(t, slot)),
    })
}

/// The power and toughness the view tells of the object in `slot`: `permanent`'s, the numbers
/// of a creature on the battlefield after continuous effects, or else what [`of`] says.
pub(super) fn shown<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    permanent: Option<(i32, i32)>,
) -> Option<PowerToughness> {
    match permanent {
        Some((power, toughness)) => Some(PowerToughness { power, toughness }),
        None => of(t, obs, slot),
    }
}
