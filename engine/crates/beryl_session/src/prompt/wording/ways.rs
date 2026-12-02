//! The lines above a card's casting or payment options.

use beryl_protocol::prompt::WayCaption;

use crate::protocol::{CastingCost, CastingName};

// The kicker chooser says "Choose options." (FHDdnadkX70 10:59.0).
pub(in crate::prompt) const KICKER_OPTIONS: &str = "Choose options.";

/// Words above an alternate face, where Arena labels the casting option.
pub(in crate::prompt) fn cast_caption(cost: &CastingCost) -> Option<WayCaption> {
    let name = match cost.kind {
        CastingName::Kicker => "Kicker",              // FHDdnadkX70 10:59.0
        CastingName::Impending => "Impending",        // 6aai5sMxV1o 4:23.9
        CastingName::Evoke => "Evoke",                // rjPyWNcNT_Y 17:27.15
        CastingName::Dash => "Dash",                  // mO8wiR8IHXU 24:56.66
        CastingName::Warp => "Warp",                  // EyXrltZ1IBE 4:56.0
        CastingName::Alternative => "Alternate Cost", // sybcO8S7x6A 3:44.67, EyXrltZ1IBE 15:38.5
        _ => return None,
    };
    Some(WayCaption {
        heading: "Cast With".to_owned(),
        name: name.to_owned(),
        casting: Some(cost.clone()),
    })
}

// Arena's left-hand choice for an artifact that could also produce mana
// (hLEgbzXzmhM 9:15.0 and 9:19.5).
pub(in crate::prompt) const TAP_FOR_IMPROVISE: &str = "Tap For Improvise";

/// The mana option for the same artifact (hLEgbzXzmhM 9:15.0).
pub(in crate::prompt) const IMPROVISE_TAP_MANA: &str = "{T}: Add {mana}.";

/// The mana option for an artifact sacrificed for its mana. Composed from the tap form: no
/// recording shows one.
pub(in crate::prompt) const IMPROVISE_SACRIFICE_MANA: &str = "Sacrifice: Add {mana}.";

/// The words of the mana option, `IMPROVISE_SACRIFICE_MANA` where the artifact is `consumed`.
pub(in crate::prompt) fn improvise_mana_label(mana: &str, consumed: bool) -> String {
    let template = if consumed {
        IMPROVISE_SACRIFICE_MANA
    } else {
        IMPROVISE_TAP_MANA
    };
    template.replace("{mana}", mana)
}

/// The caption over the improvise option of the same artifact: "Pay With" over "Improvise"
/// (hLEgbzXzmhM 9:15.0 and 9:19.5).
pub(in crate::prompt) fn improvise_caption() -> WayCaption {
    WayCaption {
        heading: "Pay With".to_owned(),
        name: "Improvise".to_owned(),
        casting: None,
    }
}

/// Composed for the companion action. Arena begins the action from a card beside the hand
/// (`_IBqPx0gcag 5:05`).
pub(super) const COMPANION_ACTION: &str = "Put {name} into your hand";

pub(crate) fn companion_action(name: &str) -> String {
    COMPANION_ACTION.replace("{name}", name)
}
