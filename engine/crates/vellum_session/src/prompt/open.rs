//! A decision's prompt as its seat is sent it ([`PromptView`]): the record the decision
//! carries ([`Prompt`]) by public slot and relative to the viewer, worded by the table.

use vellum_engine::card::{ManaCost, ModeIx, ModePicks, Part, Place, Prompt, Purpose};
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Layout, Observation, Opt, Seat, Zone,
};
use vellum_messages::Msg;
use vellum_protocol::prompt::{ModeOption, ModeSelection};

use super::wording::{
    Does, Holes, cancel_word, end_words, modal_target_title, mode_subtitle, pile_word, spree_words,
    tiered_words,
};
use super::{Lies, PromptView, ShapeBody, Words};
use crate::protocol::ObjectId;
use crate::protocol::{Side, ZoneName, division_targets, mana_text, shown, side, slots};
use crate::script::Subject;

/// The prompt the pick `d` asks belongs to, as the seat `obs` sees for is sent it; `asker`
/// names the spell or ability whose resolution asks, and `what` says one card its filter
/// describes where the decision names that filter ([`Decision::filter`]).
///
/// It says the record and its words. The prompt's state (its marks, its buttons and what is
/// picked) is not the session's yet ([`ShapeBody::Candidates`]): [`Held`](super::Held) adds
/// it where the session holds the shape's state.
pub(crate) fn prompt_view<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
    asker: Option<&str>,
    what: Option<&str>,
    foreign: bool,
    does: Does,
) -> PromptView {
    // The card the question is about, and the first of the cards the prompt shows.
    let about = d.about.min(|slot| slot);
    let shown_slot = shown(d);
    let shown = shown_slot.map(|slot| obs.object(slot));
    // A choice of how many counters to pay names one counter of the kind: "{E}".
    let counters = match d.prompt.purpose {
        Purpose::PayAnyCounters => d.prompt.counter_kind().map(|kind| (kind, 1)),
        _ => d.prompt.counter_cost(),
    };
    let cost = counters
        .map(|(kind, count)| vellum_card::render::counter_payment(kind, count))
        .or_else(|| (d.prompt.cost != ManaCost::default()).then(|| mana_text(d.prompt.cost)));
    let holes = Holes {
        count: d.prompt.count,
        most: d.prompt.most,
        // A choice of up to a number of objects, or of no target or one ("up to one target").
        optional: d.kind == DecisionKind::ChooseUpTo
            || (d.kind == DecisionKind::TargetCount && d.prompt.most == 1),
        cost: cost.as_deref(),
        source: asker,
        foreign,
        what,
        from: about.map(|slot| obs.object(slot).zone()),
        does,
    };
    // A look that may take nothing is its sentence as a question, whether the run opens by
    // asking (`Part::Whether`) or ends with none picked, as Arena's "Put an artifact,
    // creature, enchantment, or land card onto the battlefield?" over Decline and Submit 0
    // (`sybcO8S7x6A 26:33.5`, `nBj2ikeYCtk 17:02.5`).
    let takes_none = d.prompt.purpose == Purpose::Look
        && (0..d.len()).any(|i| {
            u16::try_from(i).is_ok_and(|i| d.candidates.option(Choice(i)) == Some(Opt::Done))
        });
    let worded_as = if takes_none {
        d.prompt.part(Part::Whether)
    } else {
        d.prompt
    };
    let zone = shown.as_ref().map(vellum_engine::state::Object::zone);
    let mut words = worded(&d.prompt, zone, &holes);
    if takes_none {
        words.title = holes.said(&worded_as, zone).title;
    }
    let mut view = PromptView {
        about: slots(crate::protocol::slots_by_id(d.about)),
        from: shown_slot.zip(shown.as_ref()).map(|(slot, card)| Lies {
            // A card in a shared library or graveyard has no owner: the pile is named for the
            // player who decides.
            player: side(
                obs,
                if obs.shown().in_shared_zone(slot) {
                    d.decider
                } else {
                    card.owner().unwrap_or(d.decider)
                },
            ),
            zone: card.zone().into(),
        }),
        ..words
    };
    if let vellum_engine::Candidates::NumberRange(max) = d.candidates {
        view.body = ShapeBody::Number {
            values: Vec::new(),
            range_max: Some(vellum_engine::UnsignedNumber::to_u64(max)),
            value: 0,
            detail: None,
            symbols: Vec::new(),
        };
    }
    word_revealed_pick(&mut view, &holes, worded_as, obs, d.player);
    word_hand_pick(&mut view, &holes);
    if matches!(
        d.prompt.purpose,
        Purpose::Room | Purpose::Dungeon | Purpose::Learn | Purpose::CostChoice
    ) {
        show_rooms(&mut view, t, obs, d);
    }
    if d.prompt.purpose == Purpose::Modes {
        show_modes(&mut view, t, obs, d, &holes);
    }
    if d.prompt.purpose == Purpose::DivideDamage
        && let Some(targets) = division_targets(obs)
    {
        let total = u64::from(d.prompt.count);
        let used = u64::try_from(targets.len()).expect("target count fits u64");
        view.about = targets
            .iter()
            .filter_map(|target| match *target {
                Subject::Object { slot } => Some(slot),
                _ => None,
            })
            .collect();
        view.body = ShapeBody::Divide {
            total,
            left: total - used,
            shares: targets
                .into_iter()
                .map(|on| super::Share { on, amount: 1 })
                .collect(),
        };
    }
    if d.prompt.purpose == Purpose::Target
        && d.prompt.part == Part::Pick
        && let Some((spec, words, pick, total)) = crate::protocol::rules_text::modal_target(t, obs)
    {
        let subject = vellum_card::render::render_target_subject(*spec, &words);
        view.title = modal_target_title(subject.as_deref(), pick, total);
    }
    view
}

/// Unavailable modes keep their rules text, but have no decision index to answer with.
fn show_modes<L: Layout>(
    view: &mut PromptView,
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
    holes: &Holes<'_>,
) {
    use crate::protocol::rules_text::{choosing_modes, mode_label};
    let Some((_, modal, picks)) = choosing_modes(t, obs) else {
        return;
    };
    let mut candidates = [None; ModePicks::MAX_MODES];
    for i in 0..d.len() {
        let index = u16::try_from(i).expect("a spell has at most eight modes");
        if let Some(Opt::Number(mode)) = d.candidates.option(Choice(index)) {
            candidates[vellum_engine::UnsignedNumber::to_usize(mode)] = Some(index);
        }
    }
    let indices = (0u8..).zip(modal.modes).map(|(index, _)| index);
    // A spree spell's chooser shows its own cost beside the modes', for the running total.
    let spree = modal
        .spree
        .then(|| {
            let (entry, ..) = choosing_modes(t, obs)?;
            let slot = entry.spell()?.slot;
            let card = obs.card(slot)?;
            Some(mana_text(t.def(card).face(obs.object(slot).face()).cost))
        })
        .flatten();
    if modal.tiered {
        (view.title, view.subtitle) = tiered_words();
    } else if modal.spree {
        (view.title, view.subtitle) = spree_words();
    } else {
        view.subtitle = mode_subtitle(holes.count > 1, modal.repeat, holes.most);
    }
    if modal.extra.is_some_and(|extra| extra.optional) {
        // The engine offers Pass once the required modes have been chosen.
        view.words.confirm = Msg::default();
    }
    view.body = ShapeBody::Mode {
        about: view.about.clone(),
        selection: Some(ModeSelection {
            remaining: u8::try_from(d.prompt.most).unwrap_or(u8::MAX),
            repeat: modal.repeat,
            picked: indices
                .clone()
                .map(|index| picks.count(ModeIx::new(index)))
                .collect(),
            options: indices
                .zip(modal.modes)
                .map(|(index, mode)| ModeOption {
                    label: Msg::literal(
                        mode_label(t, obs, index).expect("each printed mode has text"),
                    ),
                    candidate: candidates[usize::from(index)],
                    additional_cost: (modal.tiered || !mode.cost.is_empty())
                        .then(|| mana_text(mode.cost)),
                })
                .collect(),
            spree,
        }),
        displays: Vec::new(),
    };
}

/// A venture into a room that leads to more than one is chosen in the chooser a modal spell's
/// modes use, one option for each room the venture marker may move to, each its name and text.
/// The dungeon to venture into and learn's actions are chosen in the same chooser.
fn show_rooms<L: Layout>(
    view: &mut PromptView,
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) {
    use crate::protocol::rules_text::{dungeon_path_rooms, room_label};
    let options: Vec<ModeOption> = (0..d.len())
        .filter_map(|i| {
            let index = u16::try_from(i).ok()?;
            let Some(Opt::Number(room)) = d.candidates.option(Choice(index)) else {
                return None;
            };
            let number = vellum_engine::UnsignedNumber::to_u8_saturating(room);
            // A dungeon is named with how many rooms its venture marker passes through to
            // complete it, the length of each path from its topmost room to its bottommost.
            let label = if d.prompt.purpose == Purpose::Learn {
                crate::prompt::wording::learn_option(number)
            } else if d.prompt.purpose == Purpose::CostChoice {
                Msg::prompt_cost_choice_option(crate::protocol::cost_choice_label(t, obs, number)?)
            } else if d.prompt.purpose == Purpose::Dungeon {
                let def = t.dungeon::<L::Card>(number)?.1;
                match dungeon_path_rooms(def) {
                    (fewest, most) if fewest == most => {
                        Msg::prompt_dungeon_option(def.name, i64::from(most))
                    }
                    (fewest, most) => Msg::prompt_dungeon_option_range(
                        def.name,
                        i64::from(fewest),
                        i64::from(most),
                    ),
                }
            } else {
                Msg::literal(room_label(t, obs, d.player, number)?)
            };
            Some(ModeOption {
                label,
                candidate: Some(index),
                additional_cost: None,
            })
        })
        .collect();
    if options.is_empty() {
        return;
    }
    view.body = ShapeBody::Mode {
        about: view.about.clone(),
        selection: Some(ModeSelection {
            remaining: 1,
            repeat: false,
            picked: vec![0; options.len()],
            options,
            spree: None,
        }),
        displays: Vec::new(),
    };
}

/// A library pick that may take one card a filter describes into the hand names the filter
/// under the chooser's heading: where every card looked at is public, as a card to put into
/// the hand; where the look is private, as a card to reveal, since the engine reveals the card
/// taken from a private look (`may_take_from_look` in `vellum_rules`).
fn word_revealed_pick<L: Layout>(
    view: &mut PromptView,
    holes: &Holes<'_>,
    prompt: Prompt,
    obs: Observation<'_, L>,
    player: Seat,
) {
    if prompt.purpose == Purpose::Look
        && prompt.part == Part::Whether
        && prompt.places[0] == Place::Hand
        && view.from.is_some_and(|from| from.zone == ZoneName::Library)
        && prompt.count != 0
        && let Some(what) = holes.what
    {
        let state = obs.shown();
        let public = state
            .library_cards_from_top(player)
            .take(usize::from(prompt.count))
            .all(|slot| {
                state
                    .seated()
                    .in_seat_order()
                    .all(|seat| state.knows(seat, slot))
            });
        view.title = Msg::prompt_look_reveal_title();
        view.subtitle = if public {
            Msg::prompt_look_reveal_subtitle(what)
        } else {
            Msg::prompt_look_reveal_reveal(what)
        };
    }
}

/// The filter stands below the title when the player picks one card from the other hand.
fn word_hand_pick(view: &mut PromptView, holes: &Holes<'_>) {
    if view.purpose == Purpose::Choose
        && holes.most <= 1
        && view.from
            == Some(Lies {
                player: Side::OPPONENT,
                zone: ZoneName::Hand,
            })
    {
        view.subtitle = holes
            .what
            .map_or_else(Msg::default, Msg::prompt_choose_from_hand);
    }
}

/// The prompt of a halt ([`DecisionView::halt`](crate::protocol::DecisionView::halt)): a
/// priority the session asks where the engine asks nothing, with passing its one answer.
pub(crate) fn halt_prompt() -> PromptView {
    worded(&Prompt::new(Purpose::Priority), None, &Holes::default())
}

/// The choice among the ways to use the card in `slot`, which a click on it opens over a priority (`Purpose::Act`), before its state: its buttons
/// are the ways ([`Mode::act`](super::mode::Mode::act)).
pub(crate) fn act_prompt(slot: ObjectId) -> PromptView {
    PromptView {
        about: vec![slot],
        ..worded(&Prompt::new(Purpose::Act), None, &Holes::default())
    }
}

/// `prompt` in the table's words, about no object, before the session holds any state of it.
fn worded(prompt: &Prompt, zone: Option<Zone>, holes: &Holes) -> PromptView {
    let said = holes.said(prompt, zone);
    PromptView {
        revision: 0,
        purpose: prompt.purpose,
        part: prompt.part.into(),
        title: said.title,
        subtitle: said.subtitle,
        words: Words {
            confirm: said.confirm,
            counted: said.counted,
            decline: said.decline,
            yes: said.yes,
            no: said.no,
            auto: said.auto,
            cancel: cancel_word(prompt.purpose),
            piles: end_words(prompt)
                .unwrap_or_else(|| prompt.places.map(|place| pile_word(prompt.purpose, place))),
        },
        count: (prompt.count > 0).then_some(prompt.count),
        about: Vec::new(),
        from: None,
        marks: Vec::new(),
        unmarked_clicks: Vec::new(),
        previews: Vec::new(),
        buttons: Vec::new(),
        body: ShapeBody::Candidates,
    }
}
