//! The lines above a card's casting or payment options.

use beryl_messages::Msg;
use beryl_protocol::prompt::WayCaption;

use super::{Worded, composed, seen};
use crate::protocol::{CastingCost, CastingName};

/// The kicker chooser's line.
pub(in crate::prompt) const KICKER_OPTIONS: Worded =
    seen("Choose options.", &["FHDdnadkX70 10:59.0"]);

/// The heading over the name of a casting option.
const CAST_WITH: Worded = seen("Cast With", &["FHDdnadkX70 10:58.5", "rjPyWNcNT_Y 17:27.0"]);

/// The name of the casting option `kind`, where Arena labels one.
const fn cast_name(kind: CastingName) -> Option<Worded> {
    Some(match kind {
        CastingName::Kicker => seen("Kicker", &["FHDdnadkX70 10:59.0"]),
        CastingName::Impending => seen("Impending", &["6aai5sMxV1o 4:23.9"]),
        CastingName::Evoke => seen("Evoke", &["rjPyWNcNT_Y 17:27.15"]),
        CastingName::Dash => seen("Dash", &["mO8wiR8IHXU 24:56.66"]),
        CastingName::Warp => seen("Warp", &["EyXrltZ1IBE 4:56.0"]),
        CastingName::Alternative => seen(
            "Alternate Cost",
            &["sybcO8S7x6A 3:44.67", "EyXrltZ1IBE 15:38.5"],
        ),
        _ => return None,
    })
}

/// Words above an alternate face, where Arena labels the casting option.
pub(in crate::prompt) fn cast_caption(cost: &CastingCost) -> Option<WayCaption> {
    let name = cast_name(cost.kind)?;
    Some(WayCaption {
        heading: Msg::literal(CAST_WITH.text),
        name: Msg::literal(name.text),
        casting: Some(cost.clone()),
    })
}

/// Arena's left-hand choice for an artifact that could also produce mana.
pub(in crate::prompt) const TAP_FOR_IMPROVISE: Worded = seen(
    "Tap For Improvise",
    &["hLEgbzXzmhM 9:15.0", "hLEgbzXzmhM 9:19.5"],
);

/// The mana option for the same artifact.
pub(in crate::prompt) const IMPROVISE_TAP_MANA: Worded =
    seen("{T}: Add {mana}.", &["hLEgbzXzmhM 9:15.0"]);

/// The mana option for an artifact sacrificed for its mana. Composed from the tap form: no
/// recording shows one.
pub(in crate::prompt) const IMPROVISE_SACRIFICE_MANA: Worded = composed("Sacrifice: Add {mana}.");

/// The words of the mana option, `IMPROVISE_SACRIFICE_MANA` where the artifact is `consumed`.
pub(in crate::prompt) fn improvise_mana_label(mana: &str, consumed: bool) -> String {
    let template = if consumed {
        IMPROVISE_SACRIFICE_MANA
    } else {
        IMPROVISE_TAP_MANA
    };
    template.text.replace("{mana}", mana)
}

/// The heading and name over the choice an artifact offers while improvising.
pub(in crate::prompt) const IMPROVISE_CAPTION: [Worded; 2] = [
    seen("Pay With", &["hLEgbzXzmhM 9:14.5", "hLEgbzXzmhM 9:19.0"]),
    seen("Improvise", &["hLEgbzXzmhM 9:14.5", "hLEgbzXzmhM 9:19.0"]),
];

pub(in crate::prompt) fn improvise_caption() -> WayCaption {
    let [heading, name] = IMPROVISE_CAPTION;
    WayCaption {
        heading: Msg::literal(heading.text),
        name: Msg::literal(name.text),
        casting: None,
    }
}

/// Composed for the companion action. Arena begins the action from a card beside the hand
/// (`_IBqPx0gcag 5:05`).
pub(super) const COMPANION_ACTION: Worded = composed("Put {name} into your hand");

pub(crate) fn companion_action(name: &str) -> String {
    COMPANION_ACTION.text.replace("{name}", name)
}

/// Every casting option's name, for the wording test.
#[cfg(test)]
pub(super) fn cast_words() -> impl Iterator<Item = Worded> {
    use CastingName::*;
    [
        Kicker,
        Offspring,
        Impending,
        Overload,
        Evoke,
        Dash,
        Warp,
        Alternative,
        Escape,
        Mutate,
        Flashback,
        Morph,
        Fuse,
        Prototype,
    ]
    .into_iter()
    .filter_map(cast_name)
    .chain([CAST_WITH])
}
