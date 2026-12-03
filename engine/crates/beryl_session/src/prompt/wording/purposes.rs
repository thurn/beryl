//! The words of each purpose ([`wording`]).

use beryl_engine::card::{Part, Place, Prompt, Purpose};

use super::{AUTO_PAY, DECLINE, DONE, NONE, Worded, Wording, arranges, composed, picks, seen};

/// A scry's piles, as a top-or-bottom choice names its answers (`pile_word` has them too).
const TOP: Worded = seen("TOP", &["IHPV6yRaFlk 19:58.0", "jD7VqaT8VC8 29:41.5"]);
const BOTTOM: Worded = seen("BOTTOM", &["IHPV6yRaFlk 19:58.0", "jD7VqaT8VC8 29:41.5"]);

/// The button that confirms a division (`3sEoP_s4DQE 28:32.5`, `bJQDi6NIrZA 21:42.5`): "Submit"
/// alone, with no count.
const SUBMIT_ALONE: Worded = seen("Submit", &["3sEoP_s4DQE 28:32.5", "bJQDi6NIrZA 21:42.5"]);

/// "Pay {cost}.", the title of a payment of mana.
const PAY_COST: Worded = seen(
    "Pay {cost}.",
    &[
        "0VsYGs88NXA 56:48.5",
        "3sEoP_s4DQE 25:15.0",
        "SswBO8aOOgc 23:48.5",
    ],
);

/// What the title of a payment says when the cost has no mana.
const PAY_NOTHING: Worded = composed("Pay {0}.");

/// The words of the prompt `prompt` belongs to, for the purposes whose words are not messages
/// yet; `Holes::said` words the others.
#[allow(clippy::too_many_lines)]
pub(crate) const fn wording(prompt: &Prompt) -> Wording {
    let Prompt {
        purpose,
        part,
        most,
        places: [to, _],
        ..
    } = *prompt;
    match purpose {
        // "Assign Damage", over "Drag creatures to pre-assign damage."
        Purpose::CombatDamage => Wording {
            decline: DONE,
            counted: DONE,
            ..arranges(seen(
                "Assign Damage",
                &["WCknTZNbraE 1:25:28.5", "krskVfn2v5Q 20:20.5"],
            ))
        },
        // "Order Triggers", over "Drag triggers to choose resolution order".
        Purpose::TriggerOrder => {
            const AT: &[&str] = &[
                "UrGalw_f35w 56:30.5",
                "iRr-GeSF0lI 1:01:01.0",
                "rjPyWNcNT_Y 17:34.0",
            ];
            Wording {
                subtitle: seen("Drag triggers to choose resolution order", AT),
                ..arranges(seen("Order Triggers", AT))
            }
        }
        // The library sorting screens.
        Purpose::Scry => arranges(seen("Scry", &["IHPV6yRaFlk 19:58.0"])),
        // Undercity Sewers and Raucous Theater.
        Purpose::Surveil => {
            const AT: &[&str] = &["3SEgIYXJgdQ 7:04.7", "2VW6ZzmS8U4 12:47.0"];
            Wording {
                subtitle: seen(
                    "Drag cards to put them on the top of your library or into your graveyard.",
                    AT,
                ),
                ..arranges(seen("Surveil", AT))
            }
        }
        // Composed from "Drag cards to order them on top of your library."
        // (`yvNZVakbnrQ 22:50.5`, 32:32.0): only an opponent's is in the recordings
        // (`pE4XSNi-nZc 27:18.0`).
        Purpose::PutBack if matches!(to, Place::Bottom) => {
            arranges(composed("Put cards on the bottom."))
        }
        Purpose::PutBack => arranges(match most {
            0 | 1 => composed("Put a card on top."),
            _ => composed("Put {most:words} cards on top."),
        }),
        // No recording shows an optional repeat. Built as an optional question is, with the
        // answers named for what they do.
        Purpose::Repeat => Wording {
            title: composed("Repeat?"),
            yes: composed("Repeat"),
            no: composed("Stop"),
            ..NONE
        },
        // A fateseal is not in the recordings but as an opponent's (`pE4XSNi-nZc 34:55.0`).
        // Its answers are a scry's piles.
        Purpose::Fateseal => Wording {
            title: composed("Top of Library"),
            yes: BOTTOM,
            no: TOP,
            ..NONE
        },
        // A scry's browser under the asker's name, with its piles: "Subtlety".
        Purpose::TopOrBottom => Wording {
            title: composed("{source}"),
            unnamed: composed("Top or Bottom?"),
            yes: TOP,
            no: BOTTOM,
            ..NONE
        },
        // No recording shows a player mutating their own creature. Built as the top-or-bottom
        // choice is, under the mutating card's name.
        Purpose::Mutate => Wording {
            title: composed("{source}"),
            unnamed: composed("Over or Under?"),
            yes: composed("OVER"),
            no: composed("UNDER"),
            ..NONE
        },
        // "Explore", over "Drag the card to put it on top of your library or into your
        // graveyard.", its piles "Library" and "Graveyard".
        Purpose::Explore => {
            const AT: &[&str] = &["RwKoGGUmw2k 23:00.5", "gIhJjyoJ0_M 27:44.0"];
            Wording {
                title: seen("Explore", AT),
                yes: seen("Graveyard", AT),
                no: seen("Library", AT),
                ..NONE
            }
        }
        // Arena shows "Pay {cost}." with Decline and Auto Pay. Beryl composes the yes as "Pay
        // {cost}". Counter payment is composed: `3SEgIYXJgdQ 10:57.0` shows the opponent's
        // ability.
        Purpose::UnlessPays | Purpose::PayCounters => Wording {
            title: PAY_COST,
            unnamed: PAY_NOTHING,
            yes: composed("Pay {cost}"),
            no: DECLINE,
            ..NONE
        },
        // "Pay 2 life?", over "Select whether to pay 2 life or to enter the battlefield
        // tapped."
        Purpose::PayLife => {
            const AT: &[&str] = &["WCknTZNbraE 27:25.5", "XYkigNjhINU 1:02:46.0"];
            Wording {
                title: seen("Pay {count} life?", AT),
                yes: seen("Pay {count} Life", AT),
                no: seen("Enters Tapped", AT),
                ..NONE
            }
        }
        // Life paid so that an effect does not happen, as cumulative upkeep or Sylvan Library
        // asks: the land's question with Decline for its no, since nothing enters tapped.
        Purpose::UnlessPaysLife => Wording {
            title: composed("Pay {count} life?"),
            yes: composed("Pay {count} Life"),
            no: DECLINE,
            ..NONE
        },
        // "Select a value for X.", its button "Pay" over the value.
        Purpose::X => {
            const AT: &[&str] = &["0VsYGs88NXA 55:32.0", "3sEoP_s4DQE 25:01.0"];
            Wording {
                title: seen("Select a value for X.", AT),
                confirm: seen("Pay", AT),
                ..NONE
            }
        }
        // A browser of the cost's symbols, each toggled between its color and Φ: "Select Cost",
        // over "Φ represents a cost of 2 life.", with "Done" and "Cancel" (Dismember cast,
        // `g_Oit-lEcs4 10:46.0`).
        Purpose::PhyrexianCost => {
            const AT: &[&str] = &["g_Oit-lEcs4 10:46.0"];
            Wording {
                title: seen("Select Cost", AT),
                subtitle: seen("Φ represents a cost of 2 life.", AT),
                confirm: seen("Done", AT),
                ..NONE
            }
        }
        // The recordings' games begin with the choice made ("You Go First",
        // `0VsYGs88NXA 16:58.0`).
        Purpose::PlayOrDraw => Wording {
            title: composed("Play or draw?"),
            ..NONE
        },
        // Arena asks nothing: "Mulligan" and "Keep 7" stand under who goes first
        // (`0VsYGs88NXA 16:58.0`, `UrGalw_f35w 16:04.5`). The buttons are the decision's
        // candidates.
        Purpose::Mulligan => Wording {
            title: composed("Keep or mulligan?"),
            ..NONE
        },
        // "Cast that card?", under "Select Card to Cast" ("Cast that card without paying its
        // mana cost?", `XYkigNjhINU 19:07.5`, `I3Te0m1bBFw 26:15.0`). Arena casts by a click on
        // the card.
        Purpose::CastOffer => Wording {
            title: seen(
                "Cast that card?",
                &["jD7VqaT8VC8 49:52.0", "jD7VqaT8VC8 50:00.5"],
            ),
            confirm: composed("Cast"),
            decline: DECLINE,
            ..NONE
        },
        // "Choose One", over "Click an option below to select it."
        Purpose::Act => {
            const AT: &[&str] = &[
                "0VsYGs88NXA 18:50.0",
                "3sEoP_s4DQE 17:48.0",
                "TbrYIs2juCw 55:26.45",
            ];
            Wording {
                title: seen("Choose One", AT),
                subtitle: seen("Click an option below to select it.", AT),
                ..NONE
            }
        }
        // "Choose Color", under "Choose One". Arena takes a color at a click; Creature Type,
        // which no card asks yet, is composed on it. Card Name is Arena's exact heading
        // ("(Pithing Needle) Choose a card name.").
        Purpose::Color => picks(seen("Choose Color", &["UrGalw_f35w 45:18.5"])),
        // The wheel has no words or submit button (`tovCPHl-gOM 44:03.17`,
        // `IHPV6yRaFlk 23:04.40`).
        Purpose::CreatureType => picks(composed("Choose Creature Type")),
        // A name of a kind ("a nonland card name") has the same heading.
        Purpose::CardName | Purpose::CardNameOfKind => {
            picks(seen("Choose a card name.", &["xc8o0M3H124 8:47.0"]))
        }
        // No recording shows a wish's choice from outside the game.
        Purpose::Wish => picks(composed("Choose a Card")),
        // Arena reveals a companion before the game without asking.
        Purpose::Companion => picks(composed("Choose Companion")),
        // Every action is picked as the prompt opens, and "Submit" alone answers with those
        // still picked, none or all.
        Purpose::OpeningHand => {
            const AT: &[&str] = &["FHDdnadkX70 4:51.5", "Jid9FrYiQSs 23:25.0"];
            const SUBMIT: Worded = seen("Submit", AT);
            Wording {
                title: seen("Opening Hand Actions", AT),
                subtitle: seen(
                    "You will take all available opening hand actions unless you deselect them.",
                    AT,
                ),
                confirm: SUBMIT,
                counted: SUBMIT,
                decline: SUBMIT,
                ..NONE
            }
        }
        // Composed on "Choose Color".
        Purpose::ReplaceWord => picks(composed("Choose Word to Replace")),
        Purpose::NewWord => picks(composed("Choose New Word")),
        // "Distribute damage among any number of target creatures." and "...and/or
        // planeswalkers." (`rjPyWNcNT_Y 17:40.0`), whose button is "Submit" alone.
        Purpose::DivideDamage => Wording {
            title: seen(
                "Distribute damage among {what}.",
                &["3sEoP_s4DQE 28:32.5", "bJQDi6NIrZA 21:42.5"],
            ),
            unnamed: composed("Distribute damage."),
            confirm: SUBMIT_ALONE,
            ..NONE
        },
        Purpose::DistributeCounters => Wording {
            title: composed("Distribute counters."),
            confirm: SUBMIT_ALONE,
            ..NONE
        },
        // Of no mana, composed.
        Purpose::Mana => Wording {
            title: PAY_COST,
            unnamed: PAY_NOTHING,
            auto: AUTO_PAY,
            ..NONE
        },
        // Cancel and Submit. Submit counts the selected creatures' total power
        // (`RwKoGGUmw2k 23:09.0`). Auto Pay follows UI Conventions, "Paying with permanents".
        Purpose::Crew => Wording {
            title: seen(
                "Tap any number of other creatures you control with total power {count} or \
                 more.",
                &["UrGalw_f35w 57:11.5", "RwKoGGUmw2k 23:07.5"],
            ),
            auto: AUTO_PAY,
            ..picks(NONE.title)
        },
        // No waterbend is in the recordings (UI Conventions, "Paying with permanents").
        Purpose::Waterbend => Wording {
            title: composed("Tap permanents to Waterbend"),
            auto: AUTO_PAY,
            ..NONE
        },
        // Composed as waterbend's is: the recordings show no convoke or improvise payment.
        Purpose::Convoke => Wording {
            title: composed("Tap creatures to Convoke"),
            auto: AUTO_PAY,
            ..NONE
        },
        Purpose::Improvise => Wording {
            title: composed("Tap artifacts to Improvise"),
            auto: AUTO_PAY,
            ..NONE
        },
        // "Delve" over "Each card you exile from your graveyard pays for {1}", with "Submit 0":
        // the title alone, as the prompt bar shows one line.
        Purpose::Delve => picks(seen("Delve", &["5UHzpVvUkfI 47:31.0"])),
        // "Choose attackers." with "No Attacks" and "All Attack", then "1 Attacker" or "2
        // Attackers". Arena aims an attacker with an arrow and no words (`SswBO8aOOgc 33:30.5`).
        Purpose::Attack => {
            const AT: &[&str] = &["0VsYGs88NXA 27:29.0", "3sEoP_s4DQE 23:41.5"];
            let picked = seen(
                "{picked} Attacker{s}",
                &[
                    "0VsYGs88NXA 27:29.5",
                    "0VsYGs88NXA 37:14.0",
                    "IEXcjBn3BXk 38:13.0",
                ],
            );
            Wording {
                title: match part {
                    Part::Aim => composed("Choose attack target"),
                    _ => seen("Choose attackers.", AT),
                },
                confirm: picked,
                counted: picked,
                decline: seen("No Attacks", AT),
                auto: seen("All Attack", AT),
                ..NONE
            }
        }
        // "Choose blockers." with "No Blocks", then "1 Blocker" or "2 Blockers".
        Purpose::Block => {
            const AT: &[&str] = &["0VsYGs88NXA 18:12.0", "5UHzpVvUkfI 1:01:22.0"];
            let picked = seen(
                "{picked} Blocker{s}",
                &[
                    "0VsYGs88NXA 18:13.0",
                    "0VsYGs88NXA 53:45.0",
                    "IEXcjBn3BXk 24:05.0",
                ],
            );
            Wording {
                title: match part {
                    Part::Aim => composed("Choose what to block"),
                    _ => seen("Choose blockers.", AT),
                },
                confirm: picked,
                counted: picked,
                decline: seen("No Blocks", AT),
                ..NONE
            }
        }
        // The mana wheel has no words, and the purposes whose words are messages are
        // `Holes::said`'s.
        _ => NONE,
    }
}
