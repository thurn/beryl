//! Case classification for script steps, matching the case names in `data/ui-conventions.json`
//! and `data/arena-motion.json`.

use std::ptr;

use super::{draws, draws_to_read};
use crate::protocol::{
    CardHandling, CardType, Counter, Facing, PaidCost, Side, StackItem, Step as TurnStep, Why,
    ZoneName,
};
use crate::script::{
    Act, AffectTone, Arrow, Fact, Mark, Notice, Span, Stream, Subject, Table, Tally,
};

/// Arena's name for the case the step `act` is of (`data/arena-motion.json`'s `case`): none
/// for a case Arena's instances do not have, which is played with its verb's values. `found`
/// is the table the step finds, which says whether a life total rises or falls, and `beside`
/// the acts of its whole beat, which say whether a card is drawn alone.
#[allow(clippy::too_many_lines)] // One branch for each verb.
pub fn case_of(act: &Act, found: &Table, beside: &[&Act]) -> Option<&'static str> {
    match act {
        Act::Affect { tone, .. } => Some(match tone {
            AffectTone::Helpful => "helpful",
            AffectTone::Harmful => "harmful",
            AffectTone::Cycling => "cycling",
        }),
        Act::Tap { object } => Some(if object.tapped { "tap" } else { "untap" }),
        Act::Strike { to, .. } => Some(if matches!(to, Subject::Player { .. }) {
            "unblocked attacker"
        } else {
            "blocked attacker"
        }),
        Act::Count { tally } => match tally {
            Tally::Life { player, life } => {
                let was = found.player(*player).life;
                match life.cmp(&was) {
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some("life gain"),
                    std::cmp::Ordering::Less => Some("life loss"),
                }
            }
            Tally::Counters {
                counter,
                object,
                amass,
            } => {
                let count_of = |view: Option<&crate::protocol::ObjectView>| -> i64 {
                    view.and_then(|v| v.counters.iter().find(|c| c.kind == *counter))
                        .map_or(0, |c| c.count)
                };
                let now = count_of(Some(object));
                let was = count_of(found.objects.get(&object.slot));
                if *counter == Counter::Loyalty {
                    // Arena sends sparks and a beam up from a planeswalker's loyalty when it
                    // rises and down when it falls; a change of nothing keeps the plain case.
                    return Some(match now.cmp(&was) {
                        std::cmp::Ordering::Greater => "loyalty up",
                        std::cmp::Ordering::Less => "loyalty down",
                        std::cmp::Ordering::Equal => "loyalty",
                    });
                }
                Some(match now.cmp(&was) {
                    std::cmp::Ordering::Greater => {
                        if *amass {
                            "amass"
                        } else if *counter == Counter::Shield {
                            "shield counter add"
                        } else if is_negative_counter(*counter) {
                            "counter add negative"
                        } else {
                            "counter add"
                        }
                    }
                    std::cmp::Ordering::Less => {
                        if *counter == Counter::Shield {
                            "shield counter remove"
                        } else {
                            "counter remove"
                        }
                    }
                    std::cmp::Ordering::Equal => "counter",
                })
            }
            Tally::NamedCounters { name, object } => {
                let count_of = |view: Option<&crate::protocol::ObjectView>| -> i64 {
                    view.and_then(|v| v.named_counters.iter().find(|c| c.name == *name))
                        .map_or(0, |c| c.count)
                };
                let now = count_of(Some(object));
                let was = count_of(found.objects.get(&object.slot));
                match now.cmp(&was) {
                    std::cmp::Ordering::Greater => Some("counter add"),
                    std::cmp::Ordering::Less => Some("counter remove"),
                    std::cmp::Ordering::Equal => None,
                }
            }
            Tally::PlayerCounters { .. } => Some("player counters"),
            // A creature's power or toughness changed (Arena's `PropertyUpdateVFX` on the
            // power and toughness properties).
            Tally::Stats { object } => {
                let creature = |record: &crate::protocol::ObjectView| {
                    record.types.contains(&CardType::Creature)
                };
                Some(
                    if object.zone == ZoneName::Battlefield
                        && found.objects.get(&object.slot).is_some_and(|was| {
                            was.zone == ZoneName::Battlefield && creature(was) != creature(object)
                        })
                    {
                        "creature row changes"
                    } else {
                        "stats change"
                    },
                )
            }
            _ => None,
        },
        Act::Fly {
            from,
            object,
            why,
            item,
            ..
        } => match (from, object.zone) {
            (ZoneName::Graveyard, ZoneName::Stack) if matches!(item, Some(StackItem::Spell { paid, .. }) if paid.contains(&PaidCost::Escape)) => {
                Some("escape")
            }
            (ZoneName::Hand, ZoneName::Stack) => Some(if object.controller == Side::YOU {
                "own spell cast"
            } else {
                "opponent spell cast"
            }),
            (ZoneName::Exile, ZoneName::Stack) => Some("exile to stack"),
            (ZoneName::Stack, ZoneName::Battlefield) => Some("permanent resolves"),
            (ZoneName::Battlefield, ZoneName::Battlefield) => {
                let before = found.objects.get(&object.slot)?.attached_to;
                match (before, object.attached_to) {
                    (None, Some(_)) => Some("attachment joins host"),
                    (Some(was), Some(now)) if was != now => Some("attachment changes host"),
                    (Some(_), None) => Some("attachment returns to row"),
                    _ => None,
                }
            }
            (ZoneName::Hand, ZoneName::Battlefield) => Some(if object.controller == Side::YOU {
                "land played"
            } else {
                "opponent land played"
            }),
            (ZoneName::Library, ZoneName::Battlefield) if object.owner == Side::YOU => {
                Some("library to battlefield")
            }
            (ZoneName::Library, ZoneName::Battlefield) => Some("opponent library to battlefield"),
            (ZoneName::Graveyard, ZoneName::Battlefield) => Some("graveyard to battlefield"),
            (ZoneName::Graveyard, ZoneName::Hand)
                if object.owner == Side::OPPONENT && object.name.is_some() =>
            {
                Some("opponent graveyard to hand")
            }
            (ZoneName::Exile, ZoneName::Battlefield) => Some("exile to battlefield"),
            (ZoneName::Hand, ZoneName::Exile)
                if object.owner == Side::OPPONENT
                    && object.name.is_some()
                    && object.facing == Facing::Up =>
            {
                Some("opponent exile from hand")
            }
            (ZoneName::Library, ZoneName::Graveyard) if *why == Why::Mill => Some("mill"),
            (ZoneName::Hand, ZoneName::Graveyard) => {
                // In a shared-deck game, a card in the shared graveyard carries a fixed side
                // regardless of who discarded it, so read the side from the hand it left when
                // that card is present on `found`.
                let side = found
                    .objects
                    .get(&object.slot)
                    .map_or(object.owner, |was| was.zone_side.unwrap_or(was.owner));
                Some(match (side, why) {
                    (Side::YOU, Why::RandomDiscard) => "random discard",
                    (_, Why::RandomDiscard) => "opponent random discard",
                    (Side::YOU, _) => "discard",
                    (_, _) => "opponent discard",
                })
            }
            // Yours, drawn alone during the beginning phase, plays at Arena's slower turn-draw
            // speed (0.7x); draws outside the beginning phase and multi-draws play at full speed
            // (1.0x), and cards no one reads fly face down (1.2x).
            (ZoneName::Library, ZoneName::Hand) => {
                if !draws(act) {
                    None
                } else if !draws_to_read(act) {
                    Some("opponent draw")
                } else if beside
                    .iter()
                    .any(|other| !ptr::eq(*other, act) && draws_to_read(other))
                {
                    Some("draw of several")
                } else if matches!(
                    found.turn.step,
                    TurnStep::Untap | TurnStep::Upkeep | TurnStep::Draw
                ) {
                    Some("draw")
                } else {
                    Some("fast draw")
                }
            }
            _ => None,
        },
        Act::Appear {
            from, why, object, ..
        } => {
            if object.token && object.zone == ZoneName::Stack {
                Some("spell copy")
            } else if *from == ZoneName::Nowhere {
                Some("token")
            } else if *why == Why::Draw {
                // A hand dealt before the first turn is out of sight under the opening, which
                // raises the viewer's into its fan itself once it is dealt (UI Conventions, "A
                // mulligan's hand"), so it is dealt at once, a moment after the hand before it
                // went.
                Some("opening hand")
            } else {
                None
            }
        }
        Act::Emerge { item, .. } => Some(
            if matches!(
                item,
                StackItem::Ability {
                    triggered: true,
                    ..
                }
            ) {
                "triggered ability"
            } else {
                "activated ability"
            },
        ),
        Act::Vanish {
            subject,
            from,
            why,
            object,
            ..
        } => {
            if matches!(subject, Subject::Ability { .. }) {
                return Some(if crew_source(act, found).is_some() {
                    "crew resolves"
                } else {
                    "ability finished"
                });
            }
            // Where it goes says more than why. A permanent an effect returns to a hand is
            // bounced. A spell that leaves the stack for a hand by vanishing is the opponent's
            // (the viewer's own flies to their hand), and it breaks up in place on the stack as
            // a countered spell does, whether it was countered (Remand) or only returned
            // (Unsubstantiate) (UI Conventions, "An opponent's spell returned to hand": "It
            // breaks up in place on the stack over 0.5 to 1 s").
            match object.as_ref().map(|o| o.zone) {
                // Only a mulligan takes a hand back to its library with no flight (UI
                // Conventions, "A mulligan's hand").
                Some(ZoneName::Library) if *from == ZoneName::Hand => return Some("mulligan"),
                Some(ZoneName::Hand) if *from == ZoneName::Stack => return Some("countered"),
                Some(ZoneName::Hand) => return Some("bounced"),
                Some(ZoneName::Exile) => {
                    if *from == ZoneName::Battlefield && is_warp_exile(*subject, found) {
                        return Some("warped");
                    }
                    return Some("exiled");
                }
                _ => {}
            }
            match why {
                Why::Destroy | Why::StateBased => Some("destroyed"),
                Why::Counter => Some("countered"),
                Why::Resolve => Some("resolved instant or sorcery"),
                Why::Sacrifice => Some("sacrificed"),
                _ => None,
            }
        }
        Act::Point {
            span, arrow, to, ..
        } => {
            if *span == Span::End {
                return Some(if *arrow == Arrow::Source {
                    "source line end"
                } else {
                    "end"
                });
            }
            match arrow {
                Arrow::Source => Some("source line"),
                Arrow::Attack => Some("attack line"),
                Arrow::Block => Some("block line"),
                Arrow::FriendlyTarget | Arrow::HostileTarget => {
                    // At another spell or ability on the stack, its arrow loops over the two
                    // (UI Conventions, "Two items on the stack").
                    let stacked = match to {
                        Subject::Ability { .. } => true,
                        Subject::Object { slot } => found.stack.iter().any(|entry| {
                            let spell = match entry.item {
                                StackItem::Spell { slot, .. } => Some(slot),
                                StackItem::Ability { .. } => None,
                            };
                            spell == Some(*slot)
                        }),
                        Subject::Player { .. } => false,
                    };
                    Some(if stacked {
                        "stack arrow"
                    } else {
                        "target arrow"
                    })
                }
            }
        }
        Act::Mark { span, mark, .. } => {
            if *span == Span::End {
                return Some("end");
            }
            Some(match mark {
                Mark::FriendlyTarget | Mark::HostileTarget => "target",
                other => other.name(),
            })
        }
        Act::Streak { stream, .. } => Some(match stream {
            Stream::Mana { .. } => "mana",
            Stream::Energy => "energy",
            Stream::Damage => "damage",
        }),
        Act::Announce { notice } => match notice {
            Notice::Turn { .. } => Some("turn banner"),
            // The pill naming the end of a library the opponent chose or a value a player
            // chose stands as long as a scry's.
            Notice::Scry { .. }
            | Notice::Surveil { .. }
            | Notice::TopOrBottom { .. }
            | Notice::Chosen { .. } => Some("scry pill"),
            Notice::Coin { .. } => Some("coin"),
            _ => None,
        },
        // On a player, it is the table left to be seen as the game ends (script/spans.rs).
        Act::Dwell { subject, .. } => {
            matches!(subject, Subject::Player { .. }).then_some("game's end")
        }
        Act::Set { fact } => match fact {
            Fact::Turn { .. } => Some("step begins"),
            Fact::Library { .. } | Fact::ShuffledLibrary { .. } => Some("library shuffled"),
            _ => None,
        },
        // The session's lifts have no tray: only the web stage's own steps of the cards a
        // prompt holds up are cases of `lift`, and those are not timed here.
        // Before the first turn the opponent's hand that they consider lies under the
        // opening's dimming, where Arena shows none of it (UI Conventions, "A mulligan's
        // hand"), so it goes up and down at once rather than holding the viewer's new hand
        // back.
        Act::Lift {
            handling: CardHandling::Hand { .. },
            ..
        } if found.turn.number == 0 => Some("opening hand"),
        Act::Lift { .. } | Act::Flip { .. } | Act::Showcase { .. } => None,
    }
}

/// Crew resolves on the permanent that supplied the ability while it remains in play.
pub(super) fn crew_source(act: &Act, found: &Table) -> Option<Subject> {
    let Act::Vanish {
        subject: Subject::Ability { id },
        why: Why::Resolve,
        ..
    } = act
    else {
        return None;
    };
    // `Table::of` leaves engine abilities unnumbered (`id == None`), so match `entry.id` directly
    // instead of calling `Entry::subject`.
    let entry = found.stack.iter().find(|entry| entry.id == Some(*id))?;
    let StackItem::Ability {
        crew: Some(_),
        source: Some(slot),
        ..
    } = entry.item
    else {
        return None;
    };
    found
        .objects
        .get(&slot)
        .filter(|object| object.zone == ZoneName::Battlefield)
        .map(|_| Subject::Object { slot })
}

/// The original spell on the stack whose triggered ability produced a spell copy.
pub(super) fn spell_copy_source(
    act: &Act,
    cause: Option<Subject>,
    found: &Table,
) -> Option<Subject> {
    let Act::Appear { object, .. } = act else {
        return None;
    };
    if !(object.token && object.zone == ZoneName::Stack) {
        return None;
    }
    let Subject::Ability { id } = cause? else {
        return None;
    };
    // `Table::of` leaves engine abilities unnumbered (`id == None`), so match `entry.id` directly
    // instead of calling `Entry::subject`.
    let entry = found.stack.iter().find(|entry| entry.id == Some(id))?;
    let StackItem::Ability {
        source: Some(slot), ..
    } = entry.item
    else {
        return None;
    };
    found
        .stack
        .iter()
        .any(|entry| matches!(entry.item, StackItem::Spell { slot: spell, .. } if spell == slot))
        .then_some(Subject::Object { slot })
}

/// Whether `counter` is a harmful/negative counter type (`vfx_counter_spawn_neg` in Arena).
fn is_negative_counter(counter: Counter) -> bool {
    matches!(
        counter,
        Counter::MinusZeroMinusOne
            | Counter::MinusZeroMinusTwo
            | Counter::MinusOneMinusZero
            | Counter::MinusOne
            | Counter::MinusTwoMinusOne
            | Counter::MinusTwoMinusTwo
            | Counter::Blight
            | Counter::Corruption
            | Counter::Death
            | Counter::Decayed
            | Counter::Depletion
            | Counter::Despair
            | Counter::Doom
            | Counter::Dread
            | Counter::Fade
            | Counter::Finality
            | Counter::Oil
            | Counter::Pain
            | Counter::Petrification
            | Counter::Plague
            | Counter::Poison
            | Counter::Rad
            | Counter::Rust
            | Counter::Slumber
            | Counter::Stun
            | Counter::Trap
            | Counter::Void
    )
}

const WARP_TRIGGER_TEXT: &str =
    "Exile this at the beginning of the next end step. You may cast it from exile on a later turn.";

fn is_warp_exile(subject: Subject, found: &Table) -> bool {
    let Subject::Object { slot } = subject else {
        return false;
    };
    found.stack.last().is_some_and(|entry| {
        matches!(
            &entry.item,
            StackItem::Ability {
                source,
                text: Some(text),
                ..
            } if *source == Some(slot) && text == WARP_TRIGGER_TEXT
        )
    })
}
