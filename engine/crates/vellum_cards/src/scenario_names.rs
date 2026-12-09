//! Which cards a scenario may name.
//!
//! A card's scenarios may name that card, its faces and its tokens, basic lands and the
//! designated props ([`crate::props`]). To name any other handwritten card, a scenario must
//! list it in `Scenario::interaction`. Otherwise a card's tests would depend on another card's
//! definition with nothing in either file saying so, and a change to that card would fail
//! scenarios in files nobody thought to look at. Every declared interaction must also appear in
//! the scenario, including interactions with cards complete from the store.
//!
//! `vellum_scenario run --card` applies this to one card, so `just card check` reports it while
//! the card is being written, and `tests/props.rs` applies it to every card.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::Value;
use vellum_card::{CardDef, Supertypes};
use vellum_scenario::Scenario;

use crate::{CARDS, props};

/// What to do about a scenario that names another card, printed with each such failure.
const FIX: &str = "Use a `Prop::` stand-in when its contract in \
                   engine/crates/vellum_card_shared/src/props.rs covers the role the card plays \
                   in the scenario. If the scenario is about how this card meets that card in \
                   particular, list that card in the scenario's `interaction`.";

/// `def`'s name, its faces' names and those of the tokens it makes.
fn names_of(def: &'static CardDef, into: &mut BTreeSet<&'static str>) {
    into.insert(def.name);
    into.extend(
        def.faces
            .iter()
            .map(|face| face.name)
            .filter(|n| !n.is_empty()),
    );
    for &token in def.tokens {
        if !into.contains(token.name) {
            names_of(token, into);
        }
    }
}

fn card(name: &str) -> &'static CardDef {
    CARDS
        .get(name)
        .unwrap_or_else(|| panic!("{name} is not a card"))
}

/// The names of handwritten cards, their faces and their tokens.
fn handwritten_names() -> &'static BTreeSet<&'static str> {
    static NAMES: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut all = BTreeSet::new();
        for &def in CARDS.cards() {
            names_of(def, &mut all);
        }
        all
    })
}

/// What every scenario may name: basic lands and the props, with their faces and tokens.
fn shared() -> &'static BTreeSet<&'static str> {
    static SHARED: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    SHARED.get_or_init(|| {
        let mut allowed = BTreeSet::new();
        for &def in CARDS.cards() {
            if def.front().supertypes.contains(Supertypes::BASIC) {
                names_of(def, &mut allowed);
            }
        }
        for prop in props::ALL {
            names_of(card(prop.card), &mut allowed);
        }
        allowed
    })
}

/// The strings in a scenario's setup and actions.
fn scenario_strings(scenario: &Scenario) -> BTreeSet<String> {
    fn walk(value: &Value, into: &mut BTreeSet<String>) {
        match value {
            Value::String(s) => {
                into.insert(s.clone());
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, into)),
            Value::Object(fields) => {
                for (field, value) in fields {
                    // An enum tag such as a counter kind can share a spelling
                    // with a card name without naming that card.
                    if field != "kind" || !value.is_string() {
                        walk(value, into);
                    }
                }
            }
            _ => {}
        }
    }
    let json =
        serde_json::to_value(vellum_scenario::Json(scenario)).expect("a scenario serializes");
    let mut into = BTreeSet::new();
    walk(&json["setup"], &mut into);
    walk(&json["actions"], &mut into);
    into
}

/// One line for each way the scenarios of the card called `name` break the rule above, each
/// saying how to fix it. Empty when they keep it.
pub fn problems<'a>(name: &str, scenarios: impl IntoIterator<Item = &'a Scenario>) -> Vec<String> {
    let handwritten = handwritten_names();
    let mut own = shared().clone();
    names_of(card(name), &mut own);
    let mut failures = Vec::new();
    for scenario in scenarios {
        let mut allowed = own.clone();
        for &other in scenario.interaction {
            names_of(card(other), &mut allowed);
        }
        let strings = scenario_strings(scenario);
        let strays: Vec<_> = strings
            .iter()
            .filter(|n| handwritten.contains(n.as_str()) && !allowed.contains(n.as_str()))
            .collect();
        if !strays.is_empty() {
            failures.push(format!(
                "{name}: \"{}\" names {strays:?}, another card's definition that it does not \
                 declare. {FIX}",
                scenario.name
            ));
        }
        for &other in scenario.interaction {
            if !strings.contains(other) {
                failures.push(format!(
                    "{name}: \"{}\" lists {other} in `interaction` but never names it. Remove it \
                     from `interaction`.",
                    scenario.name
                ));
            }
            if own.contains(other) {
                failures.push(format!(
                    "{name}: \"{}\" lists {other} in `interaction`, but it is this card, one of \
                     its tokens, a basic land or a prop, which any of its scenarios may name. \
                     Remove it from `interaction`.",
                    scenario.name
                ));
            }
        }
    }
    failures
}
