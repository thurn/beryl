//! "If it was foretold", "if the gift was promised": whether a spell's madness, blitz,
//! foretell, bargain or gift cost was paid, as the cards with those keywords ask it.
//!
//! No casting option has these kinds yet, so a card that asks would not pass the checks of
//! its definition. The abilities are rendered alone.

use crate::effect::build::{draw, you};
use crate::render::render_ability_read;
use crate::{Ability, CastingKind, Condition, Effect, Trigger, Words};

static DRAW: Effect = draw(you(), 1);

/// For each kind, a cast trigger that draws a card if its cost was paid, and one that draws if
/// it wasn't.
static ASKS: [(CastingKind, Ability, Ability, &str, &str); 5] = {
    const fn paid(condition: &'static Condition) -> Ability {
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .only_if(condition)
            .effect(&DRAW)
    }
    [
        (
            CastingKind::Madness,
            paid(&Condition::Paid(CastingKind::Madness)),
            paid(&Condition::Not(&Condition::Paid(CastingKind::Madness))),
            "its madness cost was paid",
            "its madness cost wasn't paid",
        ),
        (
            CastingKind::Blitz,
            paid(&Condition::Paid(CastingKind::Blitz)),
            paid(&Condition::Not(&Condition::Paid(CastingKind::Blitz))),
            "its blitz cost was paid",
            "its blitz cost wasn't paid",
        ),
        (
            CastingKind::Foretell,
            paid(&Condition::Paid(CastingKind::Foretell)),
            paid(&Condition::Not(&Condition::Paid(CastingKind::Foretell))),
            "it was foretold",
            "it wasn't foretold",
        ),
        (
            CastingKind::Bargain,
            paid(&Condition::Paid(CastingKind::Bargain)),
            paid(&Condition::Not(&Condition::Paid(CastingKind::Bargain))),
            "it was bargained",
            "it wasn't bargained",
        ),
        (
            CastingKind::Gift,
            paid(&Condition::Paid(CastingKind::Gift)),
            paid(&Condition::Not(&Condition::Paid(CastingKind::Gift))),
            "the gift was promised",
            "the gift wasn't promised",
        ),
    ]
};

#[test]
fn the_five_later_casting_kinds_render_in_oracle_wording() {
    for (kind, if_paid, if_unpaid, paid, unpaid) in &ASKS {
        assert_eq!(
            render_ability_read(if_paid, &Words::NONE),
            format!("When you cast this spell, if {paid}, draw a card."),
            "{kind:?}"
        );
        assert_eq!(
            render_ability_read(if_unpaid, &Words::NONE),
            format!("When you cast this spell, if {unpaid}, draw a card."),
            "{kind:?}"
        );
    }
}
