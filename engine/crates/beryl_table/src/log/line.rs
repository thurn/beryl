use std::cell::RefCell;

use beryl_messages::{Arg, Msg};
use serde::{Deserialize, Serialize};

use crate::action::{
    Adjustment, ComputedDestination, Destination, Portion, Position, Selection, Target,
};
use crate::state::{Face, ObjectId, Phase, Zone};
use crate::{Action, Change, Entry, Seat, Table};

/// Connection events come from the adapter and do not mutate the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionEvent {
    Joined,
    Left,
    Lost,
    Restored,
}

/// The whole line, with its period, for a player joining, leaving or losing the connection.
pub fn connection_line(event: ConnectionEvent) -> Msg {
    match event {
        ConnectionEvent::Joined => Msg::table_log_joined(),
        ConnectionEvent::Left => Msg::table_log_left(),
        ConnectionEvent::Lost => Msg::table_log_lost(),
        ConnectionEvent::Restored => Msg::table_log_restored(),
    }
}

/// Public facts that must survive redaction and delayed rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Summary {
    count: usize,
    sideboard_size: u32,
    turn_seat: Option<Seat>,
    cast: bool,
    dice: Vec<u32>,
    life: Option<i32>,
    untapped_all: bool,
}

impl Summary {
    pub(crate) fn new(table: &Table, by: Seat, action: &Action, changes: &[Change]) -> Self {
        let mut summary = Self::default();
        match action {
            Action::Draw { seat, .. } | Action::Mulligan { seat, .. } => {
                summary.count = changes
                    .iter()
                    .filter(|change| {
                        matches!(change,
                            Change::Move { from, to, .. }
                            if from.zone == Zone::Library(*seat) && to.zone == Zone::Hand(*seat)
                        )
                    })
                    .count();
            }
            Action::LoadDeck { seat, .. } => {
                summary.sideboard_size = table.game_match.seats[usize::from(seat.0)]
                    .sideboard
                    .iter()
                    .map(|(_, copies)| u32::from(*copies))
                    .sum();
            }
            Action::StackUntil { .. } => {
                summary.count = changes.iter().filter(|change|
                    matches!(change, Change::Move { to, .. } if to.zone == Zone::Stack)
                ).count();
            }
            Action::NextTurn {} => summary.turn_seat = Some(table.active),
            Action::Move {
                to: Destination::Computed(ComputedDestination::Play),
                ..
            } => {
                summary.cast = changes.iter().any(|change| {
                    matches!(change,
                        Change::Move { to, .. } if to.zone == Zone::Stack
                    )
                });
            }
            Action::Roll { .. } => {
                summary.dice = super::outcomes(changes).collect();
            }
            Action::Batch { actions } if paired_rolls(actions) => {
                summary.dice = super::outcomes(changes).collect();
            }
            Action::Batch { actions } => {
                if let [action @ Action::Mulligan { .. }] = actions.as_slice() {
                    return Self::new(table, by, action, changes);
                }
            }
            Action::Life { seat, .. } => {
                summary.life = Some(table.players[usize::from(seat.0)].life);
            }
            Action::Tap {
                selection,
                tapped: false,
            } if selection.objects.len() > 1 => {
                summary.untapped_all = selection
                    .objects
                    .iter()
                    .all(|id| table.objects[id].controller == by)
                    && table.objects.values().all(|object| {
                        object.zone != Zone::Battlefield
                            || object.controller != by
                            || object.doesnt_untap
                            || !object.tapped
                    });
            }
            _ => {}
        }
        summary
    }
}

/// Words a projected entry against a table projected for the same seat, as a whole line with its
/// period. The caller supplies the actor's name and the log's strike status.
pub fn line(entry: &Entry, table: &Table, for_seat: Seat) -> Msg {
    let cards = Cards {
        before: table,
        after: table,
        viewer: for_seat,
        recorded_names: None,
        anonymous: false,
    };
    let text = if let Some(action) = &entry.undone_action {
        Msg::table_log_undid(describe(action, &entry.summary, &cards))
    } else {
        describe(&entry.action, &entry.summary, &cards)
    };
    Msg::table_log_line(sentence(text, entry.seen))
}

/// The sentence of a line before its period: the description, marked when the acting player
/// looked at cards.
fn sentence(text: Msg, seen: bool) -> Msg {
    if seen {
        Msg::table_log_seen(text)
    } else {
        text
    }
}

/// Captured wording, with an alternate for when a card named here is hidden in a later view.
/// Both hold the sentence without its period, so that an undo can wrap it: [`Self::shown`]
/// adds the period.
#[derive(Clone, Debug)]
pub(super) struct RecordedLine {
    pub(super) text: Msg,
    pub(super) anonymous: Msg,
    pub(super) names: Vec<String>,
}

impl RecordedLine {
    pub(super) fn undo(&self, seen: bool) -> Self {
        let undo_line = |text: &Msg| sentence(Msg::table_log_undid(text.clone()), seen);
        Self {
            text: undo_line(&self.text),
            anonymous: undo_line(&self.anonymous),
            names: self.names.clone(),
        }
    }

    /// The whole line of a recorded sentence, `text` or `anonymous`.
    pub(super) fn shown(text: &Msg) -> Msg {
        Msg::table_log_line(text.clone())
    }
}

/// Capture wording against the tables on either side of the action. An action can remove a
/// public object or replace its id before it is logged.
pub(super) fn recorded_line(
    entry: &Entry,
    before: &Table,
    after: &Table,
    viewer: Seat,
) -> RecordedLine {
    let names = RefCell::new(Vec::new());
    let cards = Cards {
        before,
        after,
        viewer,
        recorded_names: Some(&names),
        anonymous: false,
    };
    let text = sentence(describe(&entry.action, &entry.summary, &cards), entry.seen);
    let names = names.into_inner();
    let anonymous = if names.is_empty() {
        text.clone()
    } else {
        let cards = Cards {
            before,
            after,
            viewer,
            recorded_names: None,
            anonymous: true,
        };
        sentence(describe(&entry.action, &entry.summary, &cards), entry.seen)
    };
    RecordedLine {
        text,
        anonymous,
        names,
    }
}

fn describe(action: &Action, summary: &Summary, names: &Cards<'_>) -> Msg {
    let viewer = names.viewer;
    let cards = |selection: &Selection| names.selected(selection);
    let pile = |zone| zone_name(zone, viewer);
    let player = |seat| player_name(seat, viewer);
    match action {
        Action::Move {
            selection,
            to,
            position,
            face,
            ..
        } => movement(selection, *to, *position, *face, summary, names),
        Action::PaidCast { spell, .. } => Msg::table_log_cast(names.object(spell.id)),
        Action::AutoTap { .. } => Msg::table_log_mana_payment(),
        Action::Reorder { selection, .. } => {
            Msg::table_log_reordered(cards(selection), pile(selection.zone))
        }
        Action::Pin { selection, .. } => Msg::table_log_changed_row(cards(selection)),
        Action::Give { selection, to } => Msg::table_log_gave(cards(selection), player(*to)),
        Action::Tap { tapped: false, .. } if summary.untapped_all => Msg::table_log_untapped_all(),
        Action::Tap {
            selection,
            tapped: true,
        } => Msg::table_log_tapped(cards(selection)),
        Action::Tap { selection, .. } => Msg::table_log_untapped(cards(selection)),
        Action::Face {
            selection,
            face: Face::Down,
        } => Msg::table_log_turned_down(cards(selection)),
        Action::Face { selection, .. } => Msg::table_log_turned_up(cards(selection)),
        Action::Flag {
            selection,
            doesnt_untap: true,
        } => Msg::table_log_skip_untap(cards(selection)),
        Action::Flag { selection, .. } => Msg::table_log_untap_again(cards(selection)),
        Action::Peek { .. } => Msg::table_log_peeked(),
        Action::Counter {
            selection,
            name,
            adjustment,
        } => {
            let name = names.counter_label(selection, name);
            Msg::table_log_counters_on(counter_change(name, *adjustment), cards(selection))
        }
        Action::Stats {
            selection,
            stats: Some((power, toughness)),
        } => Msg::table_log_set_stats(cards(selection), i64::from(*power), i64::from(*toughness)),
        Action::Stats {
            selection,
            stats: None,
        } => Msg::table_log_cleared_stats(cards(selection)),
        Action::Damage { selection, damage } => {
            Msg::table_log_set_damage(cards(selection), i64::from(*damage))
        }
        Action::Note { selection, .. } => Msg::table_log_annotated(cards(selection)),
        Action::Attach { selection, host } => {
            Msg::table_log_attached(cards(selection), names.object(host.id))
        }
        Action::Unattach { selection } => Msg::table_log_detached(cards(selection)),
        Action::Clone { selection } => Msg::table_log_token_copy(cards(selection)),
        Action::Token { count, .. } => Msg::table_log_tokens(i64::from(*count)),
        Action::Marker { .. } => Msg::table_log_ability(),
        Action::Remove { selection } => Msg::table_log_removed(cards(selection)),
        Action::Draw { .. }
        | Action::StackUntil { .. }
        | Action::Mulligan { .. }
        | Action::Shuffle { .. }
        | Action::Look { .. }
        | Action::Reveal { .. }
        | Action::Lend { .. }
        | Action::AlwaysRevealTop { .. }
        | Action::AlwaysLookAtTop { .. }
        | Action::SortHand { .. } => library(action, summary, viewer),
        Action::ChooseFirst { chooser } if *chooser == viewer => Msg::table_log_you_choose(),
        Action::ChooseFirst { chooser } => Msg::table_log_chooses(player(*chooser)),
        _ => game(action, summary, names),
    }
}

fn library(action: &Action, summary: &Summary, viewer: Seat) -> Msg {
    let pile = |zone| zone_name(zone, viewer);
    let player = |seat| player_name(seat, viewer);
    let top_card = |seat| pile(Zone::Library(seat));
    match action {
        Action::Draw { .. } if summary.count == 0 => Msg::table_log_drew_nothing(),
        Action::Draw { .. } => Msg::table_log_drew(card_count(summary.count)),
        Action::StackUntil { .. } => Msg::table_log_stacked(card_count(summary.count)),
        Action::Mulligan { .. } => Msg::table_log_mulliganed(card_count(summary.count)),
        Action::Shuffle { seat, portion } => {
            Msg::table_log_shuffled(part(Zone::Library(*seat), *portion, viewer))
        }
        Action::Look { seat, portion } => {
            Msg::table_log_looked(part(Zone::Library(*seat), *portion, viewer))
        }
        Action::Reveal {
            zone,
            objects,
            random,
            to,
        } => {
            let revealed = match (objects, random) {
                (_, Some(count)) => {
                    Msg::table_log_at_random(card_count(usize::from(*count)), pile(*zone))
                }
                (Some(_), None) => Msg::table_log_cards_from(pile(*zone)),
                (None, None) => pile(*zone),
            };
            let mut recipients = to.iter().map(|&seat| Arg::from(player(seat)));
            let first = recipients
                .next()
                .unwrap_or_else(|| Arg::Text(String::new()));
            let recipients = recipients.fold(first, |first, second| {
                Msg::table_log_players(first, second).into()
            });
            Msg::table_log_revealed(revealed, recipients)
        }
        Action::Lend { zone, to } => Msg::table_log_lent(pile(*zone), player(*to)),
        Action::AlwaysRevealTop { seat, on: true } => Msg::table_log_kept_revealed(top_card(*seat)),
        Action::AlwaysRevealTop { seat, .. } => Msg::table_log_stopped_revealing(top_card(*seat)),
        Action::AlwaysLookAtTop { seat, on: true } => {
            Msg::table_log_started_looking(top_card(*seat))
        }
        Action::AlwaysLookAtTop { seat, .. } => Msg::table_log_stopped_looking(top_card(*seat)),
        Action::SortHand { seat, .. } => Msg::table_log_sorted(pile(Zone::Hand(*seat))),
        _ => unreachable!("expected a library action"),
    }
}

fn game(action: &Action, summary: &Summary, names: &Cards<'_>) -> Msg {
    let viewer = names.viewer;
    let player = |seat| player_name(seat, viewer);
    match action {
        Action::Life { seat, .. } => summary.life.map_or_else(Msg::table_log_set_life, |life| {
            Msg::table_log_set_life_for(player(*seat), i64::from(life))
        }),
        Action::PlayerCounter {
            seat,
            name,
            adjustment,
        } => Msg::table_log_counters_for(counter_change(name, *adjustment), player(*seat)),
        Action::Phase { phase } => Msg::table_log_moved_to(phase_name(*phase)),
        Action::NextTurn {} => {
            let seat = summary.turn_seat.unwrap_or(names.after.active);
            if seat == viewer {
                Msg::table_log_your_turn()
            } else {
                Msg::table_log_turn_for(player(seat))
            }
        }
        Action::Roll { sides, .. } => roll(*sides, &summary.dice),
        Action::Arrow { selection, to } => {
            let target = match to {
                Target::Player(seat) => player(*seat).into(),
                Target::Object(seen) => names.object(seen.id),
            };
            Msg::table_log_arrow(names.selected(selection), target)
        }
        Action::ClearArrows { .. } => Msg::table_log_cleared_arrows(),
        Action::LoadDeck { .. } => Msg::table_log_loaded_deck(i64::from(summary.sideboard_size)),
        Action::Sideboard { .. } => Msg::table_log_sideboarded(),
        Action::Ready { ready: true, .. } => Msg::table_log_ready(),
        Action::Ready { ready: false, .. } => Msg::table_log_cleared_ready(),
        Action::GameSettings { .. } => Msg::table_log_settings(),
        Action::Start {
            first,
            opening: true,
        } => {
            if *first == viewer {
                Msg::table_log_dealt_you_first()
            } else {
                Msg::table_log_dealt(player(*first))
            }
        }
        Action::Start { .. } => Msg::table_log_started(),
        Action::Keep {} => Msg::table_log_kept(),
        Action::NextGame {
            winner: Some(winner),
        } => Msg::table_log_ended(player(*winner)),
        Action::NextGame { winner: None } => Msg::table_log_ended_no_result(),
        Action::Concede {} => Msg::table_conceded(),
        Action::SetAssist { on: true, .. } => Msg::table_log_assist_on(),
        Action::SetAssist { on: false, .. } => Msg::table_log_assist_off(),
        Action::CloseLook {} => Msg::table_log_closed_viewer(),
        Action::Flow { .. } => Msg::table_log_flow(),
        Action::FlowResult {
            flow,
            on_top,
            elsewhere,
            ..
        } => Msg::literal(crate::assist::text::flow_summary(
            *flow,
            on_top.len(),
            elsewhere.len(),
        )),
        Action::Undo { .. } => Msg::table_undid(),
        Action::Rewind { to } => Msg::table_rewound(i64::from(*to)),
        Action::Batch { actions } if paired_rolls(actions) => sentences(
            summary
                .dice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|dice| roll(6, dice)),
        ),
        Action::Batch { actions } => match actions.as_slice() {
            [action @ (Action::Start { opening: true, .. } | Action::Mulligan { .. })] => {
                describe(action, summary, names)
            }
            [Action::Keep {}, rest @ ..] => {
                opening_keep(rest).unwrap_or_else(|| batch_line(actions.len()))
            }
            _ => batch_line(actions.len()),
        },
        _ => unreachable!("expected a game action"),
    }
}

/// Sentences of one line, each after the one before it.
fn sentences(sentences: impl Iterator<Item = Msg>) -> Msg {
    sentences.reduce(Msg::table_log_then).unwrap_or_default()
}

fn batch_line(count: usize) -> Msg {
    Msg::table_log_batch(number(count))
}

fn opening_keep(actions: &[Action]) -> Option<Msg> {
    let mut parts = vec![Msg::table_log_kept()];
    for action in actions {
        match action {
            Action::Move {
                selection,
                to: Destination::Zone(Zone::Library(seat)),
                position: Position::Bottom,
                ..
            } if selection.zone == Zone::Hand(*seat) => {
                // The count is public. The cards stay private.
                parts.push(Msg::table_log_put_bottom(card_count(
                    selection.objects.len(),
                )));
            }
            Action::Phase {
                phase: Phase::Untap,
            } => parts.push(Msg::table_log_moved_to(phase_name(Phase::Untap))),
            _ => return None,
        }
    }
    Some(sentences(parts.into_iter()))
}

fn paired_rolls(actions: &[Action]) -> bool {
    let actions = match actions.split_last() {
        Some((Action::ChooseFirst { .. }, rolls)) => rolls,
        _ => actions,
    };
    !actions.is_empty()
        && actions
            .iter()
            .all(|action| matches!(action, Action::Roll { count: 2, sides: 6 }))
}

fn movement(
    selection: &Selection,
    destination: Destination,
    position: Position,
    face: Option<Face>,
    summary: &Summary,
    names: &Cards<'_>,
) -> Msg {
    let viewer = names.viewer;
    let from = zone_name(selection.zone, viewer);
    let subject: Arg = if face == Some(Face::Down) {
        Msg::table_log_face_down_cards(card_count(selection.objects.len())).into()
    } else if let Destination::Zone(Zone::Hand(owner)) = destination
        && selection.zone != Zone::Hand(owner)
        && owner != viewer
        && selection.objects.len() == 1
    {
        // The hand entry replaces the visible id. Keep the flight and its
        // history anonymous for seats that cannot see the new identity.
        Msg::table_log_a_card().into()
    } else if let [id] = selection.objects.as_slice()
        && matches!(destination, Destination::Computed(_))
    {
        names.object(*id)
    } else {
        names.selected(selection)
    };
    match destination {
        Destination::Computed(ComputedDestination::Play) if summary.cast => {
            Msg::table_log_cast(subject)
        }
        Destination::Computed(ComputedDestination::Play) => Msg::table_log_played(subject, from),
        Destination::Computed(ComputedDestination::Resolve) => {
            Msg::table_log_resolved(subject, from)
        }
        Destination::Zone(zone) => {
            Msg::table_log_put(subject, from, move_destination(zone, position, viewer))
        }
    }
}

struct Cards<'a> {
    before: &'a Table,
    after: &'a Table,
    viewer: Seat,
    recorded_names: Option<&'a RefCell<Vec<String>>>,
    anonymous: bool,
}

impl Cards<'_> {
    fn selected(&self, selection: &Selection) -> Arg {
        match selection.objects.as_slice() {
            [id] if selection.zone.is_public() => self.object(*id),
            [_] => Msg::table_log_a_card().into(),
            objects => card_count(objects.len()).into(),
        }
    }

    /// The counter's label, or nothing when it is private or names a card that is hidden.
    fn counter_label<'label>(&self, selection: &Selection, label: &'label str) -> &'label str {
        if crate::redact::private_counter_name(
            selection,
            label,
            self.before,
            self.after,
            self.viewer,
        ) {
            return "";
        }
        for id in &selection.objects {
            let Some(object) = self
                .after
                .objects
                .get(id)
                .or_else(|| self.before.objects.get(id))
            else {
                continue;
            };
            if let Some(name) = object.card.name()
                && !name.is_empty()
                && label.to_lowercase().contains(&name.to_lowercase())
            {
                if self.anonymous {
                    return "";
                }
                self.record_name(name);
            }
        }
        label
    }

    fn record_name(&self, name: &str) {
        if let Some(names) = self.recorded_names {
            names.borrow_mut().push(name.to_owned());
        }
    }

    /// The object's name if the viewer knows it, otherwise what kind of object it is.
    fn object(&self, id: ObjectId) -> Arg {
        if !self.anonymous
            && let Some(object) = self
                .after
                .objects
                .get(&id)
                .or_else(|| self.before.objects.get(&id))
            && object.known_to.contains(&self.viewer)
            && let Some(name) = object.card.name()
        {
            self.record_name(name);
            return Arg::Text(name.to_owned());
        }
        if self.after.markers.contains_key(&id) || self.before.markers.contains_key(&id) {
            Msg::table_log_an_ability().into()
        } else {
            Msg::table_log_a_card().into()
        }
    }
}

fn number(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn card_count(count: usize) -> Msg {
    Msg::table_log_cards(number(count))
}

fn player_name(seat: Seat, viewer: Seat) -> Msg {
    if seat == viewer {
        Msg::table_log_you()
    } else {
        seat_name(seat)
    }
}

fn seat_name(seat: Seat) -> Msg {
    Msg::table_log_seat(i64::from(seat.0) + 1)
}

fn zone_name(zone: Zone, viewer: Seat) -> Msg {
    match zone {
        Zone::Hand(seat) if seat == viewer => Msg::table_log_your_hand(),
        Zone::Library(seat) if seat == viewer => Msg::table_log_your_library(),
        Zone::Graveyard(seat) if seat == viewer => Msg::table_log_your_graveyard(),
        Zone::Exile(seat) if seat == viewer => Msg::table_log_your_exile(),
        Zone::Sideboard(seat) if seat == viewer => Msg::table_log_your_sideboard(),
        Zone::Hand(seat) => Msg::table_log_hand_of(seat_name(seat)),
        Zone::Library(seat) => Msg::table_log_library_of(seat_name(seat)),
        Zone::Graveyard(seat) => Msg::table_log_graveyard_of(seat_name(seat)),
        Zone::Exile(seat) => Msg::table_log_exile_of(seat_name(seat)),
        Zone::Sideboard(seat) => Msg::table_log_sideboard_of(seat_name(seat)),
        Zone::Stack => Msg::table_log_the_stack(),
        Zone::Battlefield => Msg::table_log_the_battlefield(),
    }
}

fn move_destination(zone: Zone, position: Position, viewer: Seat) -> Msg {
    let pile = zone_name(zone, viewer);
    match (zone, position) {
        (Zone::Library(_), Position::Top | Position::Nth(0)) => Msg::table_log_on_top(pile),
        (Zone::Library(_), Position::Bottom) => Msg::table_log_on_bottom(pile),
        (Zone::Library(_), Position::Nth(n)) => Msg::table_log_from_top(number(n), pile),
        _ => Msg::table_log_into(pile),
    }
}

fn part(zone: Zone, portion: Portion, viewer: Seat) -> Msg {
    let pile = zone_name(zone, viewer);
    match portion {
        Portion::All => pile,
        Portion::Top(count) => Msg::table_log_top_of(card_count(usize::from(count)), pile),
        Portion::Bottom(count) => Msg::table_log_bottom_of(card_count(usize::from(count)), pile),
    }
}

fn phase_name(phase: Phase) -> Msg {
    match phase {
        Phase::Untap => Msg::table_log_phase_untap(),
        Phase::Upkeep => Msg::table_log_phase_upkeep(),
        Phase::Draw => Msg::table_log_phase_draw(),
        Phase::FirstMain => Msg::table_log_phase_first_main(),
        Phase::BeginningOfCombat => Msg::table_log_phase_beginning_of_combat(),
        Phase::DeclareAttackers => Msg::table_log_phase_declare_attackers(),
        Phase::DeclareBlockers => Msg::table_log_phase_declare_blockers(),
        Phase::CombatDamage => Msg::table_log_phase_combat_damage(),
        Phase::EndOfCombat => Msg::table_log_phase_end_of_combat(),
        Phase::SecondMain => Msg::table_log_phase_second_main(),
        Phase::End => Msg::table_log_phase_end(),
    }
}

/// A change to a card's or a player's counters. A label that is empty (unknown or private) is
/// `table-log-unnamed-counter`.
fn counter_change(name: &str, adjustment: Adjustment) -> Msg {
    let name = if name.is_empty() {
        Msg::table_log_unnamed_counter().into()
    } else {
        Arg::from(name)
    };
    match adjustment {
        Adjustment::Add(count) if count > 0 => {
            Msg::table_log_added_counters(i64::from(count), name)
        }
        Adjustment::Add(count) => {
            Msg::table_log_removed_counters(i64::from(count.unsigned_abs()), name)
        }
        Adjustment::Set(count) => Msg::table_log_set_counters(name, i64::from(count)),
    }
}

fn roll(sides: u32, outcomes: &[u32]) -> Msg {
    if outcomes.is_empty() {
        return if sides == 2 {
            Msg::table_log_flipped_coin()
        } else {
            Msg::table_log_rolled_dice()
        };
    }
    let count = number(outcomes.len());
    if sides == 2 {
        let results = outcomes.iter().map(|&outcome| {
            Arg::from(if outcome == 0 {
                Msg::table_log_heads()
            } else {
                Msg::table_log_tails()
            })
        });
        return Msg::table_log_flipped(count, results_list(results));
    }
    let results = outcomes
        .iter()
        .map(|&outcome| Arg::Number(i64::from(outcome) + 1));
    Msg::table_log_rolled(count, results_list(results))
}

/// The results of a roll or flip, in order, as `table-log-results` nested from the right.
fn results_list(results: impl DoubleEndedIterator<Item = Arg>) -> Arg {
    results
        .rev()
        .reduce(|rest, first| Msg::table_log_results(first, rest).into())
        .unwrap_or_else(|| Arg::Text(String::new()))
}
