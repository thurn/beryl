//! The facts of a cost: its mana and each of its parts, as the oracle exporters read them.

use vellum_card::{Cost, CostAction, CostPart, Measure};

use super::{CostFacts, PartFacts, variant};

pub(super) fn cost_facts(cost: &Cost) -> Option<CostFacts> {
    // As Oracle text writes an ability's cost, a two-color one in its pair's order ("{3}{G}{W}").
    let mana =
        (!cost.mana.is_zero()).then(|| vellum_card::render::mana_text_in_pair_order(cost.mana));
    let parts: Vec<PartFacts> = cost.parts().iter().map(part_facts).collect();
    (mana.is_some() || !parts.is_empty()).then_some(CostFacts { mana, parts })
}

pub(super) fn part_facts(part: &CostPart) -> PartFacts {
    let action = |done: CostAction| match done {
        CostAction::RemoveCounter(kind) => ("RemoveCounter".to_owned(), Some(variant(&kind))),
        // Blight's: the kind here, and how many in `amount`.
        CostAction::PutCounters(kind, _) => ("PutCounters".to_owned(), Some(variant(&kind))),
        _ => (variant(&done), None),
    };
    match *part {
        // "Remove two +1/+1 counters from this creature": the kind and how many.
        CostPart::This(CostAction::RemoveCounters(kind, n)) => PartFacts {
            action: "RemoveCounters".to_owned(),
            of: Some("This"),
            counter: Some(variant(&kind)),
            count: Some(n),
            ..PartFacts::default()
        },
        CostPart::This(done) => {
            let (action, counter) = action(done);
            PartFacts {
                action,
                of: Some("This"),
                counter,
                ..PartFacts::default()
            }
        }
        CostPart::Chosen(..) | CostPart::Materials(_) => {
            let (done, chosen, of) = match *part {
                CostPart::Chosen(done, chosen) => (done, chosen, "Chosen"),
                CostPart::Materials(chosen) => (CostAction::Exile, chosen, "Materials"),
                _ => unreachable!("matched above"),
            };
            let (action, counter) = action(done);
            let mut out = PartFacts {
                action,
                of: Some(of),
                counter,
                zone: Some(variant(&chosen.zone)),
                other: chosen.other,
                ..PartFacts::default()
            };
            if let CostAction::PutCounters(_, n) = done {
                out.amount = Some(i16::from(n));
            }
            match chosen.measure {
                Measure::Count(n) | Measure::AtLeast(n) => out.count = Some(n),
                Measure::TotalPower(n) => out.total_power = Some(n),
                Measure::CardTypes(n) => out.card_types = Some(n),
                Measure::ForGeneric(n) => out.for_generic = Some(n),
                // No printed cost has it: convoke's part is the rules', not a face's.
                Measure::ForMana => {}
            }
            out
        }
        CostPart::Loyalty(n) => PartFacts {
            action: "Loyalty".to_owned(),
            amount: Some(i16::from(n)),
            ..PartFacts::default()
        },
        CostPart::Life(n) => PartFacts {
            action: "Life".to_owned(),
            amount: Some(i16::from(n)),
            ..PartFacts::default()
        },
        CostPart::PayCounters(kind, n) => PartFacts {
            action: "PayCounters".to_owned(),
            counter: Some(variant(&kind)),
            count: Some(n),
            ..PartFacts::default()
        },
        CostPart::DiscardHand => PartFacts {
            action: "DiscardHand".to_owned(),
            ..PartFacts::default()
        },
        CostPart::OneOf(costs) => PartFacts {
            action: "OneOf".to_owned(),
            one_of: costs
                .iter()
                .map(|cost| {
                    cost_facts(cost).unwrap_or(CostFacts {
                        mana: None,
                        parts: Vec::new(),
                    })
                })
                .collect(),
            ..PartFacts::default()
        },
    }
}
