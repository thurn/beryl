//! The words of each purpose ([`wording`]).

use beryl_engine::Zone;
use beryl_engine::card::{Part, Place, Prompt, Purpose};

use super::{
    AUTO_PAY, BLANK, DECLINE, DONE, NONE, Worded, Wording, arranges, choose_count, composed, may,
    mode_subtitle, of_them, of_what, picks, picks_named, seen,
};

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

/// The words of the prompt `prompt` belongs to, whose cards lie in `zone`.
#[allow(clippy::too_many_lines)]
pub(crate) const fn wording(prompt: &Prompt, zone: Option<Zone>) -> Wording {
    let Prompt {
        purpose,
        part,
        most,
        places: [to, rest],
        ..
    } = *prompt;
    match purpose {
        // The turn button passes, and says where passing leads: the prompt has no title.
        // "Pass" on an opponent's turn.
        Purpose::Priority => Wording {
            decline: seen("Pass", &["0VsYGs88NXA 23:23.5", "3sEoP_s4DQE 57:17.0"]),
            ..NONE
        },
        // Arena words a target from its card: "Target a creature." (`0VsYGs88NXA 25:33.5`,
        // `iRr-GeSF0lI 51:09.5`), "Target a player." (`0VsYGs88NXA 30:48.0`), and of a card
        // that names none, "Choose any target." (`I3Te0m1bBFw 32:12.0`). The title is composed
        // from that last. Up to one target is declined by submitting none. Arena takes a
        // variable number of targets with the targets themselves ("Target any number of
        // creatures."), and so does the prompt: the count the rules announce first
        // (CR 601.2c) is the number picked, never a question of its own.
        Purpose::Target => picks_named(
            if most > 1 {
                Some(seen(
                    "Target {what}.",
                    &[
                        "3sEoP_s4DQE 28:30.0",
                        "TbrYIs2juCw 26:58.5",
                        "rjPyWNcNT_Y 17:37.5",
                    ],
                ))
            } else {
                None
            },
            composed("Choose a target."),
        ),
        // Decline keeps the target. Submit 0 appears until a new target is selected
        // (`3SEgIYXJgdQ 44:52.0`, `tovCPHl-gOM 15:37.0`).
        Purpose::Retarget => Wording {
            decline: DECLINE,
            ..picks(composed("Choose a target."))
        },
        Purpose::Modes => Wording {
            title: if prompt.count == 1 {
                seen("Choose One", &["gIhJjyoJ0_M 25:26.5"])
            } else {
                seen("Choose {count}", &["iRr-GeSF0lI 1:04:35.5"])
            },
            subtitle: mode_subtitle(prompt.count > 1, false),
            confirm: if prompt.count > 1 { DONE } else { NONE.confirm },
            ..NONE
        },
        // Which room a venture moves into, where the room the venture marker is on leads to
        // more than one (CR 701.49b). The recordings show no dungeon: the options are the
        // rooms, each with its name and text.
        Purpose::Room => Wording {
            title: composed("Choose a room"),
            ..NONE
        },
        // A browser's heading, over a line from the card: "Choose One" over "Put a card
        // exiled with Currency Converter into its owner's graveyard.", "Choose Two", "Choose 3".
        Purpose::Choose => picks(choose_count(most)),
        // "Discard up to two cards?" with "Decline" and "Submit 0".
        Purpose::Discard if prompt.count != 0 => Wording {
            decline: DECLINE,
            ..picks(match most {
                1 => seen("Discard up to one card?", &["GMOLhMTuijg 6:26.0"]),
                _ => seen("Discard up to {most:words} cards?", &["GMOLhMTuijg 6:26.0"]),
            })
        },
        // Exact; the basic land card folds Arena's two screens into one (`UrGalw_f35w 21:13.5`,
        // UI exception 3).
        Purpose::Discard => picks(match (part, most) {
            (Part::Instead, _) => composed("Discard a basic land card or {most:words} cards."),
            (_, 0 | 1) => seen("Discard a card.", &["3sEoP_s4DQE 39:01.5"]),
            _ => seen("Discard {most:words} cards.", &["3sEoP_s4DQE 39:01.5"]),
        }),
        // No cleanup discard is recorded. Arena uses figures for calculated counts ("Discard 2
        // cards.", `WCknTZNbraE 24:09.0`; "Discard 3 cards.", `sMpAJ0HKDdg 36:38.5`).
        Purpose::Cleanup => picks(match most {
            0 | 1 => seen("Discard a card.", &["3sEoP_s4DQE 39:01.5"]),
            _ => composed("Discard {most} cards."),
        }),
        // "Return 1 Card", over "Drag 1 card to the bottom of your library."
        Purpose::PutOnBottom => Wording {
            counted: DONE,
            decline: DONE,
            ..arranges(match most {
                0 | 1 => seen(
                    "Return 1 Card",
                    &["0VsYGs88NXA 54:21.5", "MnhyzykajXw 32:10.0"],
                ),
                _ => composed("Return {most} Cards"),
            })
        },
        // The one time the recordings show it.
        Purpose::LegendRule => picks(seen(
            "Choose the legendary permanent that you wish to keep. All others will go to their \
             owner's graveyard.",
            &["krskVfn2v5Q 27:53.0"],
        )),
        // Arena orders permanents that enter together itself.
        Purpose::EnterOrder => picks(composed("Choose which enters first.")),
        // Each pick goes under the cards left, so the first is the bottom card.
        Purpose::PileOrder => picks(composed("Choose the bottom card.")),
        // Arena has no card with dredge. Declining lets the event happen as it would have, a
        // draw.
        Purpose::Replace => Wording {
            decline: DECLINE,
            ..picks(composed("Choose an effect to apply."))
        },
        // A look at a graveyard that may return one card the filter describes to its hand:
        // "Choose One" over "Return a non-Avatar creature card or a planeswalker card to your
        // hand?", with Submit 0 and Decline.
        Purpose::Look
            if matches!(zone, Some(Zone::Graveyard)) && matches!(to, Place::Hand) && most <= 1 =>
        {
            const AT: &[&str] = &["6aai5sMxV1o 4:29.6", "G-0349Izc0U 1:18.0"];
            Wording {
                subtitle: seen("Return {what} to your hand?", AT),
                unnamed: composed("Return a card to your hand?"),
                decline: DECLINE,
                ..picks(seen("Choose One", AT))
            }
        }
        // Taking none is asked first (Part::Whether) and folded into the look, whose Decline
        // then stands beside Submit (`IHPV6yRaFlk 28:19.5`, `qF4GF-vfc8Y 30:13.0`). A look
        // that takes one card the filter describes names it.
        Purpose::Look => {
            let asks = matches!(part, Part::Whether);
            let named = if most <= 1 { of_what(to, asks) } else { None };
            Wording {
                decline: DECLINE,
                ..picks_named(named, of_them(to, asks))
            }
        }
        // "Choose Up To 4" over "Choose up to one card of each type.", with Submit counting
        // the picks. The first also has Decline.
        Purpose::TakeByType => {
            const AT: &[&str] = &["krskVfn2v5Q 23:44.5", "AhTcvQ-lQQQ 12:51.5"];
            Wording {
                subtitle: seen("Choose up to one card of each type.", AT),
                decline: DECLINE,
                ..picks(seen("Choose Up To {most}", AT))
            }
        }
        // "Search for a card." is Arena's for a search that finds any card; it names what a
        // narrower one finds ("Search for an artifact card with mana value 1 or less.").
        Purpose::Search => Wording {
            decline: DECLINE,
            ..picks_named(
                Some(seen(
                    "Search for {what}.",
                    &["SswBO8aOOgc 42:37.0", "pE4XSNi-nZc 34:00.5"],
                )),
                seen(
                    "Search for a card.",
                    &["0VsYGs88NXA 26:43.0", "TbrYIs2juCw 33:40.5"],
                ),
            )
        },
        // "Untap up to two lands.", "Untap up to six lands." The purpose's one asker untaps
        // lands.
        Purpose::Untap => picks(seen(
            "Untap up to {most:words} lands.",
            &[
                "gIhJjyoJ0_M 20:07.0",
                "iRr-GeSF0lI 25:17.5",
                "yvNZVakbnrQ 21:53.5",
            ],
        )),
        // Composed, as "Exile one of them." is said of cards looked at: only an opponent's
        // manifest dread is in the recordings (`pE4XSNi-nZc 28:43.5`).
        Purpose::ManifestDread => picks(composed("Manifest one of them.")),
        // "Return an Island you control to its owner's hand.", with "Cancel" and a counted
        // "Submit". The unnamed singular and the plural titles are composed from that wording.
        Purpose::ReturnToHandCost => {
            if most <= 1 {
                picks_named(
                    Some(seen(
                        "Return {what} you control to its owner's hand.",
                        &["sybcO8S7x6A 3:46.5", "NTZ5XGRUVmg 2:20.5"],
                    )),
                    composed("Return a permanent you control to its owner's hand."),
                )
            } else {
                picks_named(
                    Some(composed(
                        "Return {what} you control to their owners' hands.",
                    )),
                    composed("Return {most:words} permanents you control to their owners' hands."),
                )
            }
        }
        // "Sacrifice a nontoken creature." over the battlefield with "Submit 0". The unnamed
        // singular and the plural titles are composed from that wording.
        Purpose::Sacrifice => picks_named(
            Some(seen("Sacrifice {what}.", &["IT6nwh6HtYk 14:59.5"])),
            if most <= 1 {
                composed("Sacrifice a permanent.")
            } else {
                composed("Sacrifice {most:words} permanents.")
            },
        ),
        // Frog says "Choose 3" over "Exile three cards."; escape says "Choose 5" over "Exile
        // five other cards." and "Choose 3" over "Exile three other cards." One card is
        // composed on them.
        Purpose::ExileCost if matches!(zone, Some(Zone::Graveyard)) => {
            let title = choose_count(most);
            if most <= 1 {
                Wording {
                    subtitle: composed("Exile {what}."),
                    unnamed: composed("Exile a card."),
                    ..picks(title)
                }
            } else {
                Wording {
                    subtitle: seen("Exile {most:words} cards.", &["9-iWvWANENU 34:25.7"]),
                    ..picks(title)
                }
            }
        }
        // A hand cost names the card's color with no heading.
        Purpose::ExileCost => {
            if most <= 1 {
                picks_named(
                    Some(seen(
                        "Exile {what}.",
                        &[
                            "TbrYIs2juCw 32:00.5",
                            "3sEoP_s4DQE 58:07.5",
                            "rjPyWNcNT_Y 17:28.5",
                        ],
                    )),
                    composed("Exile a card."),
                )
            } else {
                picks(composed("Exile {most:words} cards."))
            }
        }
        // Composed for one other card; Arena shows escape's five and three other cards.
        Purpose::ExileOtherCost if matches!(zone, Some(Zone::Graveyard)) => Wording {
            subtitle: exile_others(most),
            ..picks(choose_count(most))
        },
        Purpose::ExileOtherCost => picks(exile_others(most)),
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
        // "Choose Two" over "Put two of them into your hand.", whose button counts the cards
        // picked, "Submit 0" to "Submit 2". A prompt that opens at its second part, the first's
        // picks made, is Arena's "Order Cards" over the end of the library its cards go to:
        // "Drag cards to order them on the bottom of your library." or "Drag cards to order
        // them on top of your library." (Doomsday's, `XQi0k3X_Zu0 5:48.0`).
        Purpose::Arrange => match part {
            Part::Second => Wording {
                subtitle: match rest {
                    Place::Bottom => seen(
                        "Drag cards to order them on the bottom of your library.",
                        &["SN9QFe2kM4Y 29:52.0"],
                    ),
                    Place::Top | Place::OnTop => seen(
                        "Drag cards to order them on top of your library.",
                        &["XQi0k3X_Zu0 5:48.0", "AhTcvQ-lQQQ 1:12.5"],
                    ),
                    _ => BLANK,
                },
                ..arranges(seen(
                    "Order Cards",
                    &["SN9QFe2kM4Y 29:52.0", "yvNZVakbnrQ 22:50.5"],
                ))
            },
            _ => picks(of_them(to, false)),
        },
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
        // Arena asks a "may" in its card's words ("Draw a card?", `XYkigNjhINU 1:17:11.0`;
        // "Create a Treasure token?", `jD7VqaT8VC8 1:09:12.5`), which the record does not
        // carry: the title is the asker's name.
        Purpose::May => Wording {
            title: composed("{source}"),
            unnamed: composed("Take Action?"),
            ..may(NONE.title)
        },
        // "Shuffle?" with "Decline" and "Take Action"; another recording labels the
        // affirmative button "Shuffle" (`XQi0k3X_Zu0 17:12.0`).
        Purpose::MayShuffle => may(seen("Shuffle?", &["AhTcvQ-lQQQ 2:04.0"])),
        // A single optional draw precedes the discard in the first.
        Purpose::MayDraw => may(seen(
            "Draw a card?",
            &["UrGalw_f35w 57:17.0", "XYkigNjhINU 1:17:11.0"],
        )),
        // "Search your library for a basic land card?"; without what the card finds, composed.
        Purpose::MaySearch => Wording {
            title: seen(
                "Search your library for {what}?",
                &["MnhyzykajXw 28:13.5", "I3Te0m1bBFw 19:13.0"],
            ),
            unnamed: composed("Search your library?"),
            ..may(NONE.title)
        },
        // "Exile that card from your graveyard?"; the other places are composed on it.
        Purpose::Move => may(match to {
            Place::Exile => seen(
                "Exile that card{from}?",
                &["3sEoP_s4DQE 17:44.0", "5UHzpVvUkfI 25:00.5"],
            ),
            Place::Hand => composed("Put that card into your hand{from}?"),
            Place::Graveyard => composed("Put that card into your graveyard{from}?"),
            Place::Battlefield => composed("Put that card onto the battlefield{from}?"),
            Place::Top | Place::OnTop => composed("Put that card on top of your library{from}?"),
            Place::Bottom => composed("Put that card on the bottom of your library{from}?"),
            Place::None => composed("Move that card{from}?"),
        }),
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
        // No recording shows a card revealed for miracle. Built as an optional question is,
        // about the card drawn.
        Purpose::Miracle => may(composed("Reveal for miracle?")),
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
        Purpose::ManaColor => NONE,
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
    }
}

/// What a cost that exiles `most` cards other than its source asks: escape's "Exile five other
/// cards." (`T83EnnSBzLA 8:58.1`) and "Exile three other cards." (`XYkigNjhINU 29:38.0`); one
/// card is composed on them.
const fn exile_others(most: u16) -> Worded {
    if most <= 1 {
        composed("Exile another card.")
    } else {
        seen(
            "Exile {most:words} other cards.",
            &["T83EnnSBzLA 8:58.1", "XYkigNjhINU 29:38.0"],
        )
    }
}
