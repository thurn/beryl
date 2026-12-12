//! The lines above a card's casting or payment options. The words are messages of
//! `data/words/en-US/prompts-ways.ftl`, each with the recording it comes from.

use vellum_messages::Msg;
use vellum_protocol::prompt::WayCaption;

use crate::protocol::{CastingCost, CastingName};

/// The name of the casting option `kind`, where Arena labels one.
fn cast_name(kind: CastingName) -> Option<Msg> {
    Some(match kind {
        CastingName::Kicker => Msg::prompt_way_kicker(),
        CastingName::Impending => Msg::prompt_way_impending(),
        CastingName::Evoke => Msg::prompt_way_evoke(),
        CastingName::Dash => Msg::prompt_way_dash(),
        CastingName::Warp => Msg::prompt_way_warp(),
        CastingName::Miracle => Msg::prompt_way_miracle(),
        CastingName::Flashback => Msg::prompt_way_flashback(),
        CastingName::Madness => Msg::prompt_way_madness(),
        CastingName::Foretell => Msg::prompt_way_foretell(),
        CastingName::Blitz => Msg::prompt_way_blitz(),
        CastingName::Emerge => Msg::prompt_way_emerge(),
        CastingName::Bestow => Msg::prompt_way_bestow(),
        CastingName::Disturb => Msg::prompt_way_disturb(),
        CastingName::Retrace => Msg::prompt_way_retrace(),
        CastingName::Bargain => Msg::prompt_way_bargain(),
        CastingName::Casualty => Msg::prompt_way_casualty(),
        CastingName::Buyback => Msg::prompt_way_buyback(),
        CastingName::Entwine => Msg::prompt_way_entwine(),
        CastingName::Multikicker => Msg::prompt_way_multikicker(),
        CastingName::Gift => Msg::prompt_way_gift(),
        // A cast without paying under a rule is an alternative cost (CR 118.9).
        CastingName::Alternative | CastingName::WithoutPaying => Msg::prompt_way_alternative(),
        _ => return None,
    })
}

/// Words above an alternate face, where Arena labels the casting option.
pub(in crate::prompt) fn cast_caption(cost: &CastingCost) -> Option<WayCaption> {
    Some(WayCaption {
        heading: Msg::prompt_way_cast_with(),
        name: cast_name(cost.kind)?,
        casting: Some(cost.clone()),
    })
}

/// The words of the mana option beside improvise, `prompt-way-sacrifice-mana` where the
/// artifact is `consumed`.
pub(in crate::prompt) fn improvise_mana_label(mana: &str, consumed: bool) -> Msg {
    if consumed {
        Msg::prompt_way_sacrifice_mana(mana)
    } else {
        Msg::prompt_way_tap_mana(mana)
    }
}

/// The heading and name over the choice an artifact offers while improvising.
pub(in crate::prompt) fn improvise_caption() -> WayCaption {
    WayCaption {
        heading: Msg::prompt_way_pay_with(),
        name: Msg::prompt_way_improvise(),
        casting: None,
    }
}
