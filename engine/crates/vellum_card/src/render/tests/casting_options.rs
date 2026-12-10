//! The keyword lines of the casting options whose mechanisms are declared but not yet built:
//! madness, blitz, emerge, bestow, disturb, retrace, bargain, casualty, buyback,
//! entwine, multikicker and aftermath, each in its Oracle form.
//!
//! The definition check refuses a card with one of them until its mechanism is built, so
//! each is rendered on a card made without the check, which the test also shows refusing it.

use crate::cost::{CastingOption, CostPart};
use crate::definition::{CardDef, Face, FaceIx, Shape};
use crate::filter::Filter;
use crate::mana::mana;
use crate::render::render_casting_option;
use crate::{Malformed, Types};

/// Each option, with the types of the face it is printed on and its line, as printed on Fiery
/// Temper, Tenacious Underdog, Elder Deep-Fiend, Crabomination, Nyxborn
/// Courser, Beloved Beggar, Raven's Crime, Torch the Tower, Make Disappear, Capsize, Tooth
/// and Nail, Everflowing Chalice and Spring // Mind.
static LINES: [(Types, CastingOption, &str); 13] = [
    (
        Types::INSTANT,
        CastingOption::Madness(mana("{R}")),
        "Madness {R} (If you discard this card, discard it into exile. When you do, cast it for \
         its madness cost or put it into your graveyard.)",
    ),
    (
        Types::CREATURE,
        CastingOption::Blitz {
            cost: mana("{2}{B}{B}"),
            parts: &[CostPart::Life(2)],
        },
        "Blitz\u{2014}{2}{B}{B}, Pay 2 life. (If you cast this spell for its blitz cost, it gains \
         haste and \"When this creature dies, draw a card.\" Sacrifice it at the beginning of \
         the next end step.)",
    ),
    (
        Types::CREATURE,
        CastingOption::Emerge {
            cost: mana("{5}{U}{U}"),
            parts: &[CostPart::sacrifice(Filter::Types(Types::CREATURE))],
        },
        "Emerge {5}{U}{U}",
    ),
    (
        Types::CREATURE,
        CastingOption::Emerge {
            cost: mana("{5}{B}{B}"),
            parts: &[CostPart::sacrifice(Filter::Types(Types::ARTIFACT))],
        },
        "Emerge from artifact {5}{B}{B}",
    ),
    (
        Types::CREATURE,
        CastingOption::Bestow(mana("{1}{G}")),
        "Bestow {1}{G}",
    ),
    (
        Types::CREATURE,
        CastingOption::Disturb(mana("{1}{W}")),
        "Disturb {1}{W}",
    ),
    (Types::SORCERY, CastingOption::Retrace, "Retrace"),
    (Types::SORCERY, CastingOption::Bargain, "Bargain"),
    (Types::INSTANT, CastingOption::Casualty(1), "Casualty 1"),
    (
        Types::INSTANT,
        CastingOption::Buyback(mana("{3}")),
        "Buyback {3}",
    ),
    (
        Types::SORCERY,
        CastingOption::Entwine {
            cost: mana("{2}"),
            parts: &[],
        },
        "Entwine {2}",
    ),
    (
        Types::ARTIFACT,
        CastingOption::Multikicker(mana("{2}")),
        "Multikicker {2}",
    ),
    (Types::SORCERY, CastingOption::Aftermath, "Aftermath"),
];

/// A one-face card that prints `option`, made without the definition check.
fn unchecked(types: Types, option: &'static CastingOption) -> CardDef {
    let faces: &'static [Face] = Box::leak(Box::new([Face::EMPTY
        .types(types)
        .casting(std::slice::from_ref(option))]));
    CardDef {
        name: "Test Option",
        shape: Shape::Single,
        faces,
        tokens: &[],
    }
}

#[test]
fn every_declared_option_renders_its_oracle_keyword_line() {
    for (types, option, line) in &LINES {
        let def = unchecked(*types, option);
        assert_eq!(
            render_casting_option(&def, FaceIx::FRONT, *option).as_deref(),
            Some(*line),
            "{option:?}"
        );
    }
}

#[test]
fn the_definition_check_refuses_every_declared_option_until_it_is_built() {
    let built = |option: &CastingOption| {
        matches!(
            option,
            CastingOption::Madness(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bargain
                | CastingOption::Casualty(_)
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Entwine { .. }
                | CastingOption::Multikicker(_)
                | CastingOption::Buyback(_)
                | CastingOption::Aftermath
        )
    };
    for (types, option, _) in LINES.iter().filter(|(_, option, _)| !built(option)) {
        assert!(
            matches!(unchecked(*types, option).check(), Err(Malformed::NotYet(_))),
            "{option:?}"
        );
    }
}
