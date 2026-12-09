//! The power and toughness the view tells of a creature card outside the battlefield whose
//! ability defines them.

use vellum_card::Modification;
use vellum_engine::card::{FaceIx, Types};
use vellum_engine::{GameTable, Layout, Observation, Zone};

use super::PowerToughness;
use super::build::name;

/// The power and toughness of a visible creature card in a hand, graveyard, exile, or on
/// the stack, when an ability of that card sets them there. Characteristic-defining abilities
/// apply in all zones ([CR 604.3](https://yawgatog.com/resources/magic-rules/#R6043)):
/// "Characteristic-defining abilities function in all zones." The face already draws printed
/// numbers, and hidden cards have no numbers in the view.
fn of<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> Option<PowerToughness> {
    let o = obs.object(slot);
    if !matches!(
        o.zone(),
        Zone::Graveyard | Zone::Stack | Zone::Exile | Zone::Hand
    ) || o.face() == FaceIx::DOWN
    {
        return None;
    }
    name(t, obs, slot)?;
    let face = t.def(obs.card(slot)?).face(o.face());
    // Only a face with an ability that sets its power or both numbers, as the card table
    // admits one ("power is equal to ..."), has numbers other than the ones it prints.
    let defines = face.abilities.iter().any(|ability| {
        ability.layer().is_some_and(|spec| {
            (spec.modifications.iter()).any(|m| {
                matches!(m, Modification::SetPower(_) | Modification::SetPt(..))
                    || (spec.is_off_battlefield_self_static()
                        && matches!(m, Modification::SetBasePt(..)))
            })
        })
    });
    if !defines || !obs.shown().types(t, slot).contains(Types::CREATURE) {
        return None;
    }
    Some(PowerToughness {
        power: vellum_engine::Number::to_i64(obs.shown().power(t, slot)),
        toughness: vellum_engine::Number::to_i64(obs.shown().toughness(t, slot)),
    })
}

/// The power and toughness the view tells of the object in `slot`: `permanent`'s, the numbers
/// of a creature on the battlefield after continuous effects, or else what [`of`] says.
pub(super) fn shown<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    permanent: Option<(i64, i64)>,
) -> Option<PowerToughness> {
    match permanent {
        Some((power, toughness)) => Some(PowerToughness { power, toughness }),
        None => of(t, obs, slot),
    }
}
