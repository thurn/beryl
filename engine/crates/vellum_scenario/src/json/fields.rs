//! How the dump writes single engine values that the scenario types hold: a seat as its
//! number, a purpose as its name, an engine enum as its variant name.

use serde::Serializer;
use vellum_engine::Seat;
use vellum_engine::card::{Castings, FaceIx, ObjectAbility, Purpose};

/// Serializes an engine enum as its variant name, so the scenario types track the engine's
/// without mirroring them.
pub(crate) fn variant<T: std::fmt::Debug, S: Serializer>(
    value: &T,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_str(&format_args!("{value:?}"))
}

/// An ability of a permanent, as `{"Own": i}`, `{"Granted": k}` or, of a card under a merged
/// permanent, `{"Merged": [place, i]}`.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn ability_ix<S: Serializer>(ability: &ObjectAbility, s: S) -> Result<S::Ok, S::Error> {
    match *ability {
        ObjectAbility::Own(i) => s.serialize_newtype_variant("ObjectAbility", 0, "Own", &i.get()),
        ObjectAbility::Granted(k) => s.serialize_newtype_variant("ObjectAbility", 1, "Granted", &k),
        ObjectAbility::Merged(place, i) => {
            s.serialize_newtype_variant("ObjectAbility", 2, "Merged", &[place, i.get()])
        }
        ObjectAbility::Lent(row, k) => {
            s.serialize_newtype_variant("ObjectAbility", 3, "Lent", &[row, k])
        }
    }
}

/// A face, as its index among the card's faces.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn face_ix<S: Serializer>(face: &FaceIx, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(face.get())
}

/// Casting options, as a bitmask over the face's list.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn castings<S: Serializer>(costs: &Castings, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(costs.bits())
}

/// A player, as their seat number.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn seat<S: Serializer>(player: &Seat, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(player.get())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // as `serialize_with` calls
pub(crate) fn optional_seat<S: Serializer>(player: &Option<Seat>, s: S) -> Result<S::Ok, S::Error> {
    match player {
        Some(p) => s.serialize_some(&p.get()),
        None => s.serialize_none(),
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn purpose<S: Serializer>(purpose: &Purpose, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(purpose.name())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // as `serialize_with` calls
pub(crate) fn optional_purpose<S: Serializer>(
    purpose: &Option<Purpose>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match purpose {
        Some(p) => s.serialize_some(p.name()),
        None => s.serialize_none(),
    }
}

#[allow(clippy::ref_option)] // the signature `serialize_with` calls
pub(crate) fn optional_variant<T: std::fmt::Debug, S: Serializer>(
    value: &Option<T>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => s.serialize_some(&format!("{v:?}")),
        None => s.serialize_none(),
    }
}
