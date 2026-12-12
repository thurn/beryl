//! The words of the purposes whose strings are messages ([`Said`]), and the counts the session
//! adds to a button's message ([`counted`]).
//!
//! A purpose moved here has an entry of `data/words/en-US/prompts-picks.ftl` for each string;
//! the arranging, paying and declaring purposes are in `purposes.rs`.
//! Where the English text depends on a count, the message selects on it with a plural
//! selector, so no `{s}` and no `if n == 1` is left in Rust. The recording or composition each
//! string comes from is the comment above its message.

use vellum_engine::Zone;
use vellum_engine::card::{Part, Place, Prompt, Purpose};
use vellum_messages::{Arg, ArgName, Msg};

use super::{Does, Holes};

/// A prompt's strings as messages, each empty where the prompt has no such thing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub title: Msg,
    pub subtitle: Msg,
    /// The button that answers with what is picked.
    pub confirm: Msg,
    /// That button where the prompt takes several and counts them.
    pub counted: Msg,
    /// The button that answers with nothing.
    pub decline: Msg,
    /// The button that answers yes, and the one that answers no.
    pub yes: Msg,
    pub no: Msg,
    /// The button that answers as the session suggests.
    pub auto: Msg,
}

/// `message` with the number picked and the number the prompt takes, which only the holder of
/// the prompt's state knows. A message with an id gets them as its `picked` and `of`
/// variables, replacing any already there, so that the same message counted the same twice
/// is equal; text that is already final has its `{picked}` and `{of}` holes filled.
pub(crate) fn counted(message: &Msg, picked: usize, of: u16) -> Msg {
    match message {
        Msg::Literal(text) => Msg::literal(
            text.replace("{picked}", &picked.to_string())
                .replace("{of}", &of.to_string()),
        ),
        Msg::Id(id, args) => {
            let numbers = [
                ("picked", i64::try_from(picked).unwrap_or(i64::MAX)),
                ("of", i64::from(of)),
            ];
            let mut args: Vec<(ArgName, Arg)> = args
                .iter()
                .filter(|(name, _)| numbers.iter().all(|(key, _)| name.as_str() != *key))
                .cloned()
                .collect();
            args.extend(numbers.into_iter().filter_map(|(name, number)| {
                // A count no message of the files uses has no name to give.
                Some((ArgName::parse(name)?, Arg::Number(number)))
            }));
            Msg::Id(*id, args)
        }
    }
}

impl Said {
    /// A prompt that picks, with its title. Where picking nothing is an answer, submitting none
    /// gives it.
    pub(super) fn picks(title: Msg) -> Said {
        Said {
            title,
            confirm: Msg::prompt_submit(),
            counted: Msg::prompt_submit(),
            decline: counted(&Msg::prompt_submit(), 0, 0),
            ..Said::default()
        }
    }

    /// A browser that arranges, with its title.
    pub(super) fn arranges(title: Msg) -> Said {
        Said {
            title,
            confirm: Msg::prompt_done(),
            ..Said::default()
        }
    }

    /// A "may", with its question.
    fn may(title: Msg) -> Said {
        Said {
            title,
            yes: Msg::prompt_take_action(),
            no: Msg::prompt_decline(),
            ..Said::default()
        }
    }

    /// `self` with its decline button the one that declines.
    fn declining(self) -> Said {
        Said {
            decline: Msg::prompt_decline(),
            ..self
        }
    }
}

/// Where the card asked about lies, as the words that end "Exile that card from your
/// graveyard?": none for the battlefield, which the question assumes.
pub(crate) fn from_zone(zone: Option<Zone>) -> Msg {
    match zone {
        Some(Zone::Graveyard) => Msg::prompt_from_graveyard(),
        Some(Zone::Hand) => Msg::prompt_from_hand(),
        Some(Zone::Library) => Msg::prompt_from_library(),
        Some(Zone::Exile) => Msg::prompt_from_exile(),
        Some(Zone::Stack) => Msg::prompt_from_stack(),
        Some(Zone::Battlefield | Zone::Nowhere | Zone::Merged | Zone::Command) | None => {
            Msg::default()
        }
    }
}

/// The line under the title of a mode chooser: "Choose options." where one mode is chosen, and
/// how many are left where several are, which may repeat.
pub(crate) fn mode_subtitle(multiple: bool, repeat: bool, most: u16) -> Msg {
    let most = i64::from(most);
    if !multiple {
        Msg::prompt_modes_single()
    } else if repeat {
        Msg::prompt_modes_repeat(most)
    } else {
        Msg::prompt_modes_remaining(most)
    }
}

/// `named` of what the decision's filter describes, or `unnamed` where it names nothing.
fn named(what: Option<&str>, named: impl FnOnce(&str) -> Msg, unnamed: Msg) -> Msg {
    what.map_or(unnamed, named)
}

/// What a look at cards asks when it sends `most` of them to `to`: a question when taking none
/// is allowed.
fn of_them(to: Place, asks: bool, most: i64) -> Msg {
    match (to, asks) {
        (Place::Hand, false) => Msg::prompt_look_hand_title(most),
        (Place::Hand, true) => Msg::prompt_look_hand_whether(most),
        (Place::Exile, false) => Msg::prompt_look_exile_title(most),
        (Place::Exile, true) => Msg::prompt_look_exile_whether(most),
        (Place::Top | Place::OnTop, false) => Msg::prompt_look_top_title(most),
        (Place::Top | Place::OnTop, true) => Msg::prompt_look_top_whether(most),
        (Place::Bottom, false) => Msg::prompt_look_bottom_title(most),
        (Place::Bottom, true) => Msg::prompt_look_bottom_whether(most),
        (Place::Graveyard, false) => Msg::prompt_look_graveyard_to_title(most),
        (Place::Graveyard, true) => Msg::prompt_look_graveyard_to_whether(most),
        (Place::Battlefield, false) => Msg::prompt_look_battlefield_title(most),
        (Place::Battlefield, true) => Msg::prompt_look_battlefield_whether(most),
        // A browser's heading.
        (Place::None, _) => Msg::prompt_look_none_title(),
    }
}

/// What a look at cards asks when the decision names the filter its one card passes, as
/// [`of_them`] does with that card in place of "one of them". None where the look sends its
/// cards nowhere.
fn of_what(to: Place, asks: bool, what: &str) -> Option<Msg> {
    Some(match (to, asks) {
        (Place::Hand, false) => Msg::prompt_look_hand_named(what),
        (Place::Hand, true) => Msg::prompt_look_hand_named_whether(what),
        (Place::Exile, false) => Msg::prompt_look_exile_named(what),
        (Place::Exile, true) => Msg::prompt_look_exile_named_whether(what),
        (Place::Top | Place::OnTop, false) => Msg::prompt_look_top_named(what),
        (Place::Top | Place::OnTop, true) => Msg::prompt_look_top_named_whether(what),
        (Place::Bottom, false) => Msg::prompt_look_bottom_named(what),
        (Place::Bottom, true) => Msg::prompt_look_bottom_named_whether(what),
        (Place::Graveyard, false) => Msg::prompt_look_graveyard_to_named(what),
        (Place::Graveyard, true) => Msg::prompt_look_graveyard_to_named_whether(what),
        (Place::Battlefield, false) => Msg::prompt_look_battlefield_named(what),
        (Place::Battlefield, true) => Msg::prompt_look_battlefield_named_whether(what),
        (Place::None, _) => return None,
    })
}

impl Holes<'_> {
    /// The words of `prompt`, whose cards lie in `zone`, with what `self` fills in.
    pub(crate) fn said(&self, prompt: &Prompt, zone: Option<Zone>) -> Said {
        self.moved(prompt, zone)
            .unwrap_or_else(|| self.said_purposes(prompt))
    }

    /// The words of a purpose of the picks and looks, or None for another.
    #[allow(clippy::too_many_lines)]
    fn moved(&self, prompt: &Prompt, zone: Option<Zone>) -> Option<Said> {
        let Prompt {
            purpose,
            part,
            most,
            count,
            places: [to, rest],
            ..
        } = *prompt;
        // Where a count of no cards or one is worded as one.
        let one = i64::from(most.max(1));
        let most = i64::from(most);
        let what = self.what;
        Some(match purpose {
            // The turn button passes, and says where passing leads: the prompt has no title.
            Purpose::Priority => Said {
                decline: Msg::prompt_pass(),
                ..Said::default()
            },
            Purpose::Target => Said::picks(named(
                what,
                |what| {
                    if self.optional && most == 1 {
                        Msg::prompt_target_up_to_one(what)
                    } else {
                        Msg::prompt_target_title(what)
                    }
                },
                Msg::prompt_target_unnamed(),
            )),
            Purpose::Retarget => Said::picks(Msg::prompt_retarget_title()).declining(),
            Purpose::ChangeTarget => Said::picks(Msg::prompt_retarget_title()),
            // Arena asks it even of a player with one creature (vh8OpGnYC1U 35:12.0).
            Purpose::RingBearer => Said::picks(Msg::prompt_ring_bearer_title()),
            Purpose::Modes => Said {
                title: Msg::prompt_modes_title(i64::from(count)),
                subtitle: mode_subtitle(count > 1, false, self.most),
                confirm: if count > 1 {
                    Msg::prompt_done()
                } else {
                    Msg::default()
                },
                ..Said::default()
            },
            Purpose::Dungeon => Said {
                title: Msg::prompt_dungeon_title(),
                ..Said::default()
            },
            Purpose::Room => Said {
                title: Msg::prompt_room_title(),
                ..Said::default()
            },
            Purpose::Learn => Said {
                title: Msg::prompt_learn_title(),
                ..Said::default()
            },
            Purpose::CostChoice => Said {
                title: Msg::prompt_cost_choice_title(),
                ..Said::default()
            },
            Purpose::Blight => Said::picks(Msg::prompt_blight_title()),
            // A card of the chooser's own hand to exile, as Gemstone Caverns' and Karn
            // Liberated's, is worded as a hand cost is: "(Gemstone Caverns) Exile a card."
            // (`Jid9FrYiQSs 23:28.0`, `Jid9FrYiQSs 29:17.5`), less the asker's name.
            Purpose::Choose
                if matches!(zone, Some(Zone::Hand)) && matches!(to, Place::Exile) && most <= 1 =>
            {
                Said::picks(named(
                    what,
                    |what| Msg::prompt_exile_cost_title(what),
                    Msg::prompt_exile_cost_unnamed(),
                ))
            }
            Purpose::Choose => Said {
                subtitle: match (zone, self.source, what) {
                    (Some(Zone::Exile), Some(source), Some(what)) if most <= 1 => {
                        Msg::prompt_choose_from_exile(source, what)
                    }
                    _ => Msg::default(),
                },
                ..Said::picks(Msg::prompt_choose_title(one))
            },
            Purpose::EnterAsCopy => Said::picks(self.source.map_or_else(
                Msg::prompt_enter_as_copy_unnamed,
                Msg::prompt_enter_as_copy_title,
            ))
            .declining(),
            Purpose::Discard if count != 0 => {
                Said::picks(Msg::prompt_discard_up_to_title(most)).declining()
            }
            // A cost a permanent pays as it enters, asked first (`Part::Whether`) and folded into
            // the pick: "(Mox Diamond) Discard a land card?" over Decline and Submit 0.
            Purpose::Discard if part == Part::Whether => Said::picks(match (self.source, what) {
                (Some(source), Some(what)) => Msg::prompt_discard_whether(source, what),
                _ => Msg::prompt_discard_whether_unnamed(),
            })
            .declining(),
            // Connive's discard says what a nonland card gets (`_IBqPx0gcag 7:59.5`).
            Purpose::Discard if self.does == Does::Connive => {
                Said::picks(Msg::prompt_discard_connive())
            }
            Purpose::Discard => Said::picks(if part == Part::Instead {
                Msg::prompt_discard_instead(most)
            } else {
                Msg::prompt_discard_title(one)
            }),
            Purpose::Cleanup => Said::picks(Msg::prompt_cleanup_title(one)),
            Purpose::PutOnBottom => Said {
                counted: Msg::prompt_done(),
                decline: Msg::prompt_done(),
                ..Said::arranges(Msg::prompt_put_on_bottom_title(one))
            },
            Purpose::LegendRule => Said::picks(Msg::prompt_legend_rule_title()),
            Purpose::EnterOrder => Said::picks(Msg::prompt_enter_order_title()),
            Purpose::PileOrder => Said::picks(Msg::prompt_pile_order_title()),
            Purpose::Replace => Said::picks(Msg::prompt_replace_title()).declining(),
            // A look at a graveyard that may return one card the filter describes to its
            // hand.
            Purpose::Look
                if matches!(zone, Some(Zone::Graveyard))
                    && matches!(to, Place::Hand)
                    && most <= 1 =>
            {
                Said {
                    subtitle: named(
                        what,
                        |what| Msg::prompt_look_graveyard_subtitle(what),
                        Msg::prompt_look_graveyard_unnamed(),
                    ),
                    ..Said::picks(Msg::prompt_look_graveyard_title()).declining()
                }
            }
            // Taking none is asked first (`Part::Whether`) and folded into the look. A look
            // that takes one card the filter describes names it.
            Purpose::Look => {
                let asks = matches!(part, Part::Whether);
                let named = (most <= 1)
                    .then(|| what.and_then(|what| of_what(to, asks, what)))
                    .flatten();
                Said::picks(named.unwrap_or_else(|| of_them(to, asks, most))).declining()
            }
            Purpose::TakeByType => Said {
                subtitle: Msg::prompt_take_by_type_subtitle(),
                ..Said::picks(Msg::prompt_take_by_type_title(most)).declining()
            },
            // A search that exiles what it finds is one browser headed "Exile", answered by
            // "Done" whatever is picked (`tovCPHl-gOM 40:24.0`).
            Purpose::Search if matches!(to, Place::Exile) => Said {
                confirm: Msg::prompt_done(),
                counted: Msg::prompt_done(),
                decline: Msg::prompt_done(),
                ..Said::picks(Msg::prompt_search_exile_title())
            },
            Purpose::Search if most == 1 && self.optional && zone == Some(Zone::Library) => Said {
                subtitle: match (self.source, what) {
                    (Some(source), Some(what)) => Msg::prompt_search_with_source(source, what),
                    _ => named(
                        what,
                        |what| Msg::prompt_search_title(what),
                        Msg::prompt_search_unnamed(),
                    ),
                },
                ..Said::picks(Msg::prompt_search_up_to_one()).declining()
            },
            Purpose::Search => Said::picks(named(
                what,
                |what| Msg::prompt_search_title(what),
                Msg::prompt_search_unnamed(),
            ))
            .declining(),
            Purpose::Untap => Said::picks(Msg::prompt_untap_title(most)),
            Purpose::ManifestDread => Said::picks(Msg::prompt_manifest_dread_title()),
            Purpose::ReturnToHandCost => Said::picks(named(
                what,
                |what| Msg::prompt_return_to_hand_cost_title(one, what),
                Msg::prompt_return_to_hand_cost_unnamed(one),
            )),
            Purpose::KeepByType => Said::picks(super::keep_by_type(count)),
            Purpose::Proliferate => Said {
                subtitle: Msg::prompt_proliferate_subtitle(),
                ..Said::picks(Msg::prompt_proliferate_title())
            },
            // Composed: the pick of hand cards to splice ends with Done, whether it took any or
            // none, as an arranging browser does.
            Purpose::Splice => Said {
                subtitle: Msg::prompt_splice_subtitle(),
                counted: Msg::prompt_done(),
                decline: Msg::prompt_done(),
                ..Said::arranges(Msg::prompt_splice_title())
            },
            // Soulbond's pick of up to one creature, which a decline ends unpaired.
            Purpose::Pair => Said::picks(Msg::prompt_pair_title()).declining(),
            // An optional sacrifice, asked first (`Part::Whether`) and folded into the pick:
            // "Sacrifice a creature?" over Decline and Submit 0.
            Purpose::Sacrifice if part == Part::Whether => Said::picks(named(
                what,
                |what| Msg::prompt_sacrifice_whether(what),
                Msg::prompt_sacrifice_whether_unnamed(),
            ))
            .declining(),
            // A pick that may end at once and names no filter, as exploit's at most one creature
            // and devour's any number of them: the card type is the prompt's count.
            Purpose::Sacrifice if self.optional && what.is_none() => {
                let kind = sacrificed_kind(count);
                if most == 1 {
                    Said::picks(Msg::prompt_sacrifice_up_to_one(kind))
                } else {
                    Said::picks(Msg::prompt_sacrifice_any_number(kind))
                }
            }
            Purpose::Sacrifice => Said::picks(named(
                what,
                |what| Msg::prompt_sacrifice_title(what),
                Msg::prompt_sacrifice_unnamed(one),
            )),
            // Frog says "Choose 3" over "Exile three cards."; one card is composed on that.
            Purpose::ExileCost if matches!(zone, Some(Zone::Graveyard)) => Said {
                subtitle: if most <= 1 {
                    named(
                        what,
                        |what| Msg::prompt_exile_cost_title(what),
                        Msg::prompt_exile_cost_unnamed(),
                    )
                } else {
                    Msg::prompt_exile_cost_many(most)
                },
                ..Said::picks(Msg::prompt_choose_title(one))
            },
            // A hand cost names the card's color with no heading.
            Purpose::ExileCost => Said::picks(if most <= 1 {
                named(
                    what,
                    |what| Msg::prompt_exile_cost_title(what),
                    Msg::prompt_exile_cost_unnamed(),
                )
            } else {
                Msg::prompt_exile_cost_many(most)
            }),
            Purpose::ExileOtherCost if matches!(zone, Some(Zone::Graveyard)) => Said {
                subtitle: Msg::prompt_exile_other_cost_title(one),
                ..Said::picks(Msg::prompt_choose_title(one))
            },
            Purpose::ExileOtherCost => Said::picks(Msg::prompt_exile_other_cost_title(one)),
            // A prompt that opens at its second part, the first's picks made, is Arena's
            // "Order Cards" over the end of the library its cards go to.
            Purpose::Arrange if part == Part::Second => Said {
                subtitle: match rest {
                    Place::Bottom => Msg::prompt_arrange_bottom(),
                    Place::Top | Place::OnTop => Msg::prompt_arrange_top(),
                    _ => Msg::default(),
                },
                ..Said::arranges(Msg::prompt_arrange_title())
            },
            // Picking cards to keep from a look has a counted heading and the instruction
            // underneath it (SN9QFe2kM4Y 54:07.5, y1U1ASq94mY 18:59.0).
            Purpose::Arrange if to == Place::Hand && rest == Place::Bottom => Said {
                subtitle: Msg::prompt_look_hand_title(most),
                ..Said::picks(Msg::prompt_choose_title(one))
            },
            Purpose::Arrange => Said::picks(of_them(to, false, most)),
            // Arena asks a "may" in its card's words, which the record does not carry: the
            // title is the asker's name.
            // Modular's dies trigger names its source and what it moves (`fCpA9w_6hI0 3:40.5`).
            Purpose::May if self.does == Does::Modular && self.source.is_some() => {
                Said::may(named(
                    self.source,
                    |source| Msg::prompt_may_modular_title(source),
                    Msg::prompt_may_unnamed(),
                ))
            }
            Purpose::May => Said::may(named(
                self.source,
                |what| Msg::prompt_may_title(what),
                Msg::prompt_may_unnamed(),
            )),
            Purpose::MayShuffle => Said::may(Msg::prompt_may_shuffle_title()),
            Purpose::MayDraw => Said::may(Msg::prompt_may_draw_title()),
            Purpose::Fight => Said::may(named(
                self.source,
                |card| Msg::prompt_may_fight_title(card),
                Msg::prompt_may_fight_unnamed(),
            )),
            // Another player's ability that lets the chooser search names itself first, as
            // "(Boseiju, Who Endures) Search your library for a land card with a basic land
            // type?" (`gh2t8ZP9wXM 29:28.5`); the chooser's own does not (`gh2t8ZP9wXM
            // 28:49.0`, "Search your library for a Goblin card?").
            Purpose::MaySearch => Said::may(match (self.foreign, self.source, what) {
                (true, Some(source), Some(what)) => {
                    Msg::prompt_may_search_with_source(source, what)
                }
                _ => named(
                    what,
                    |what| Msg::prompt_may_search_title(what),
                    Msg::prompt_may_search_unnamed(),
                ),
            }),
            Purpose::Miracle => Said::may(Msg::prompt_miracle_title()),
            Purpose::Madness => Said::may(named(
                self.source,
                |card| Msg::prompt_madness_title(card),
                Msg::prompt_madness_unnamed(),
            )),
            Purpose::CommandZone => Said::may(named(
                self.source,
                |card| Msg::prompt_command_zone_title(card),
                Msg::prompt_command_zone_unnamed(),
            )),
            Purpose::Move => {
                let from = from_zone(self.from);
                Said::may(match to {
                    Place::Exile => Msg::prompt_move_exile(from),
                    Place::Hand => Msg::prompt_move_hand(from),
                    Place::Graveyard => Msg::prompt_move_graveyard(from),
                    Place::Battlefield => Msg::prompt_move_battlefield(from),
                    Place::Top | Place::OnTop => Msg::prompt_move_top(from),
                    Place::Bottom => Msg::prompt_move_bottom(from),
                    Place::None => Msg::prompt_move_none(from),
                })
            }
            _ => return None,
        })
    }
}

/// The card type a sacrifice's prompt counts, as its message selects on it: 1 for creatures,
/// 2 for artifacts and 0 for any other.
fn sacrificed_kind(count: u16) -> i64 {
    use vellum_engine::card::Types;
    if count == Types::CREATURE.0 {
        1
    } else if count == Types::ARTIFACT.0 {
        2
    } else {
        0
    }
}
