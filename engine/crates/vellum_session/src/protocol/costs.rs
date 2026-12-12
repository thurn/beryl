//! The parts of a candidate's name that say what it costs: how a cast pays ("with kicker {2}",
//! "for exile a blue card") and an activated ability's cost as Oracle text writes it
//! ("{W}, {T}, Remove a story counter"). Each is a message from
//! `data/words/en-US/prompts-candidates.ftl`; mana symbols and loyalty costs are passed as text.

use vellum_engine::card::{CastingOption, Colors, Cost, CostAction, CostPart, ManaCost, Measure};
use vellum_engine::filter::Filter;
use vellum_messages::{Arg, Msg};

use super::candidates::mana_text;

/// `parts` joined by `join`, first to last, or None when there are none.
fn chain(parts: Vec<Msg>, join: fn(Msg, Msg) -> Msg) -> Option<Msg> {
    parts
        .into_iter()
        .rev()
        .reduce(|rest, first| join(first, rest))
}

/// Parts of a cost, as Oracle text joins them: "{2}, exile a blue card".
fn cost_parts(parts: Vec<Msg>) -> Msg {
    chain(parts, Msg::prompt_candidate_cost_and).unwrap_or_default()
}

/// How a cast paying the options in `options` reads after "Cast <name>", so that the casts of
/// one card tell apart, or None when it reads as a plain cast
/// ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b): "If the spell has
/// alternative or additional costs that will be paid as it's being cast ... the player
/// announces their intentions to pay any or all of those costs").
pub(super) fn casting_options(options: impl Iterator<Item = CastingOption>) -> Option<Msg> {
    let mana = |cost: ManaCost| mana_text(cost);
    let parts = options
        .filter_map(|option| {
            Some(match option {
                CastingOption::Kicker { cost, .. } => Msg::prompt_candidate_with_kicker(mana(cost)),
                CastingOption::Offspring(cost) => Msg::prompt_candidate_with_offspring(mana(cost)),
                CastingOption::Dash(cost) => Msg::prompt_candidate_with_dash(mana(cost)),
                CastingOption::Warp(cost) => Msg::prompt_candidate_with_warp(mana(cost)),
                CastingOption::Miracle(cost) => Msg::prompt_candidate_with_miracle(mana(cost)),
                CastingOption::Impending { cost, counters } => {
                    Msg::prompt_candidate_with_impending(Arg::Number(counters.into()), mana(cost))
                }
                CastingOption::Overload { cost, .. } => {
                    Msg::prompt_candidate_with_overload(mana(cost))
                }
                CastingOption::Evoke { cost, parts } => {
                    let mut words = Vec::new();
                    if cost != ManaCost::NONE {
                        words.push(Msg::literal(mana(cost)));
                    }
                    words.extend(parts.iter().filter_map(exile_text));
                    Msg::prompt_candidate_with_evoke(cost_parts(words))
                }
                CastingOption::Alternative { cost, parts, .. } => {
                    let mut words = Vec::new();
                    if cost != ManaCost::NONE {
                        words.push(Msg::literal(mana(cost)));
                    }
                    words.extend(parts.iter().filter_map(|part| match part {
                        CostPart::Life(n) => {
                            Some(Msg::prompt_candidate_life(Arg::Number((*n).into())))
                        }
                        // The card renderer's rules text for the payment: card text, which is
                        // data.
                        CostPart::PayCounters(kind, n) => Some(Msg::literal(
                            vellum_card::render::counter_payment(*kind, *n),
                        )),
                        part => exile_text(part),
                    }));
                    Msg::prompt_candidate_for(cost_parts(words))
                }
                // CR 702.138a: escape lets a player cast a card from their graveyard for its
                // escape cost, whether printed or granted.
                CastingOption::Escape { .. } => Msg::prompt_candidate_with_escape(),
                // CR 702.34a: a printed flashback cost reads as granted flashback does.
                CastingOption::Flashback { .. } => Msg::prompt_candidate_with_flashback(),
                CastingOption::Mutate { cost, .. } => Msg::prompt_candidate_with_mutate(mana(cost)),
                CastingOption::Buyback(cost) => Msg::prompt_candidate_with_buyback(mana(cost)),
                CastingOption::Morph(_)
                | CastingOption::Megamorph(_)
                | CastingOption::Disguise(_) => Msg::prompt_candidate_face_down(),
                CastingOption::Fuse | CastingOption::Replicate(_)
                // No label until each mechanism is built and its words are chosen.
                | CastingOption::Madness(_)
                | CastingOption::Foretell(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bestow(_)
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Bargain
                | CastingOption::Gift
                | CastingOption::Casualty(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Multikicker(_)
                // The half is cast only from a graveyard, and only this way.
                | CastingOption::Aftermath => return None,
                CastingOption::Prototype { .. } => Msg::prompt_candidate_prototyped(),
            })
        })
        .collect();
    chain(parts, Msg::prompt_candidate_joined)
}

/// A part of a cost that exiles a card, in a label: "exile a blue card".
fn exile_text(part: &CostPart) -> Option<Msg> {
    let CostPart::Chosen(CostAction::Exile, chosen) = part else {
        return None;
    };
    Some(match chosen.filter {
        // The label shows the card's text as printed, as its rendered rules text does.
        Filter::ColorWords(colors) => {
            Msg::prompt_candidate_exile_colored(color_words(colors.read(&vellum_card::Words::NONE)))
        }
        _ => Msg::prompt_candidate_exile_card(),
    })
}

/// A set of colors as card text names them, joined with "or": "blue", "white or blue".
fn color_words(colors: Colors) -> Msg {
    let named: [(Colors, fn() -> Msg); 5] = [
        (Colors::WHITE, Msg::prompt_candidate_white),
        (Colors::BLUE, Msg::prompt_candidate_blue),
        (Colors::BLACK, Msg::prompt_candidate_black),
        (Colors::RED, Msg::prompt_candidate_red),
        (Colors::GREEN, Msg::prompt_candidate_green),
    ];
    let mut words = named
        .into_iter()
        .filter(|&(c, _)| colors.contains(c))
        .map(|(_, word)| Arg::from(word()));
    // The message takes five colors; one it does not name is empty, which its list leaves out.
    let mut next = || words.next().unwrap_or_else(|| Arg::from(""));
    Msg::prompt_candidate_colors(next(), next(), next(), next(), next())
}

/// An activation cost as Oracle text writes it: "{W}, {T}, Remove a story counter"
/// ([CR 602.1](https://yawgatog.com/resources/magic-rules/#R6021): "Activated abilities
/// have a cost and an effect. They are written as '[Cost]: [Effect.] [Activation
/// instructions (if any).]'"). A loyalty ability's cost is its loyalty symbol
/// ([CR 606.4](https://yawgatog.com/resources/magic-rules/#R6064)).
pub(super) fn cost_text(cost: &Cost) -> Msg {
    if let Some(loyalty) = cost.loyalty_change() {
        // A minus sign, as printed, rather than a hyphen. A loyalty symbol is passed as text.
        return Msg::literal(match loyalty {
            0 => "0".to_owned(),
            l if l > 0 => format!("+{l}"),
            l => format!("\u{2212}{}", l.unsigned_abs()),
        });
    }
    let measure = cost.measure();
    if let Some(Measure::TotalPower(crew)) = measure {
        return Msg::prompt_candidate_crew(Arg::Number(crew.into()));
    }
    let mut parts = Vec::new();
    if matches!(measure, Some(Measure::ForGeneric(_))) {
        parts.push(Msg::prompt_candidate_waterbend(mana_text(cost.mana)));
    } else if cost.mana != ManaCost::NONE {
        parts.push(Msg::literal(mana_text(cost.mana)));
    }
    for part in cost.parts() {
        match *part {
            // The card renderer's rules text for the payment: card text, which is data.
            CostPart::PayCounters(kind, n) => {
                parts.push(Msg::literal(vellum_card::render::counter_payment(kind, n)));
            }
            CostPart::This(CostAction::Tap) => parts.push(Msg::literal("{T}")),
            CostPart::This(CostAction::Sacrifice) => {
                parts.push(Msg::prompt_candidate_sacrifice_this());
            }
            CostPart::This(CostAction::Discard) => parts.push(Msg::prompt_candidate_discard_this()),
            CostPart::This(CostAction::RemoveCounter(kind)) => {
                parts.push(Msg::prompt_candidate_remove_counter(kind.name()));
            }
            CostPart::This(CostAction::RemoveCounters(kind, n)) => {
                parts.push(Msg::prompt_candidate_remove_counters(
                    Arg::Number(n.into()),
                    kind.name(),
                ));
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        Msg::prompt_candidate_activate_free()
    } else {
        cost_parts(parts)
    }
}
