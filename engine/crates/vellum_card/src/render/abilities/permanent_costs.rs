//! The lines of blitz, echo and a permission to cast a card using one named casting option,
//! which follows that option's line.

use super::super::card::dashed_cost;
use super::super::words::capitalized;
use super::{Ability, Ctx, mana_text};
use crate::cost::{CastingOption, CostPart, OptionKind};
use crate::definition::Face;
use crate::ids::Zone;
use crate::mana::ManaCost;

/// Blitz's keyword line ([CR 702.152a]), the last line of the text, with Oracle's reminder
/// text, which also says what its abilities do ([`Ability::blitz`],
/// [`Ability::BLITZ_DRAW`]): "Blitz {2}{R}" for a cost of mana alone, and "Blitz—{2}{B}{B},
/// Pay 2 life." for any other, as a sentence.
///
/// [CR 702.152a]: https://yawgatog.com/resources/magic-rules/#R702152a
pub(in crate::render) fn blitz_line(
    ctx: &mut Ctx,
    cost: ManaCost,
    parts: &'static [CostPart],
) -> String {
    let keyword = if parts.is_empty() {
        format!("Blitz {}", mana_text(cost))
    } else {
        format!("Blitz\u{2014}{}.", dashed_cost(ctx, cost, parts))
    };
    format!(
        "{keyword} (If you cast this spell for its blitz cost, it gains haste and \"When this \
         creature dies, draw a card.\" Sacrifice it at the beginning of the next end step.)"
    )
}

/// Echo's whole ability ([CR 702.30a]), with Oracle's reminder text where `reminder` asks.
///
/// [CR 702.30a]: https://yawgatog.com/resources/magic-rules/#R70230a
pub(super) fn echo_line(ability: &Ability, reminder: bool) -> String {
    let keyword = format!("Echo {}", mana_text(ability.cost().mana));
    if !reminder {
        return keyword;
    }
    format!(
        "{keyword} (At the beginning of your upkeep, if this came under your control since the \
         beginning of your last upkeep, sacrifice it unless you pay its echo cost.)"
    )
}

/// "you may cast this card from your graveyard using its blitz ability"
/// ([`Ability::cast_self_using`]).
pub(in crate::render) fn cast_self_using(zone: Zone, option: OptionKind) -> String {
    let from = if zone == Zone::Exile {
        "exile".to_owned()
    } else {
        format!("your {}", super::super::filters::zone_name(zone))
    };
    format!(
        "you may cast this card from {from} using its {} ability",
        keyword(option)
    )
}

/// The lines of `face`'s permissions to cast its card using `option`, printed right after that
/// option's own line: "You may cast this card from your graveyard using its blitz ability."
pub(in crate::render) fn permissions_using(
    face: &Face,
    option: CastingOption,
) -> impl Iterator<Item = String> + '_ {
    let kind = option.option_kind();
    face.abilities.iter().filter_map(move |ability| {
        let (zone, using) = ability.self_cast_using()?;
        (using == kind).then(|| format!("{}.", capitalized(&cast_self_using(zone, using))))
    })
}

/// The keyword that names a casting option, as rules text says it in lowercase.
const fn keyword(option: OptionKind) -> &'static str {
    match option {
        OptionKind::Kicker => "kicker",
        OptionKind::Offspring => "offspring",
        OptionKind::Impending => "impending",
        OptionKind::Overload => "overload",
        OptionKind::Evoke => "evoke",
        OptionKind::Alternative => "alternative cost",
        OptionKind::Escape => "escape",
        OptionKind::Mutate => "mutate",
        OptionKind::Morph => "morph",
        OptionKind::Megamorph => "megamorph",
        OptionKind::Disguise => "disguise",
        OptionKind::Fuse => "fuse",
        OptionKind::Prototype => "prototype",
        OptionKind::Dash => "dash",
        OptionKind::Warp => "warp",
        OptionKind::Miracle => "miracle",
        OptionKind::Flashback => "flashback",
        OptionKind::Replicate => "replicate",
        OptionKind::Madness => "madness",
        OptionKind::Foretell => "foretell",
        OptionKind::Blitz => "blitz",
        OptionKind::Emerge => "emerge",
        OptionKind::Bestow => "bestow",
        OptionKind::Disturb => "disturb",
        OptionKind::Retrace => "retrace",
        OptionKind::Bargain => "bargain",
        OptionKind::Casualty => "casualty",
        OptionKind::Buyback => "buyback",
        OptionKind::Entwine => "entwine",
        OptionKind::Multikicker => "multikicker",
        OptionKind::Aftermath => "aftermath",
        OptionKind::Gift => "gift",
    }
}
