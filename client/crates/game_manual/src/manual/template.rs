//! Typed action templates for `data/table-commands.json` and the player-supplied values that
//! fill them into `TableAction`s without runtime JSON parsing or string substitution.

use vellum_protocol::protocol::table_action::{
    Adjustment, Assist as TableAssist, Card as TableCard, ComputedDestination, Destination,
    Face as TableFace, Flow, Phase as TablePhase, Portion, Position, Seat, Selection, SortBy,
    Target as ArrowTarget, Zone,
};
use vellum_protocol::protocol::{TableAction, TableObjectRef};

/// The values a command's action template is filled with beyond those `commands::actions_with`
/// finds itself: what the player gave the ask prompt, the token search, or an arrow/attach target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values {
    pub number: Option<i64>,
    pub count: Option<u16>,
    pub text: Option<String>,
    pub stats: Option<(i32, i32)>,
    pub card: Option<TableCard>,
    pub face_down: bool,
    pub target: Option<ArrowTarget<TableObjectRef>>,
}

/// Which seat a template field names: the target's seat (`$seat`), the other seat
/// (`$other_seat`), or each card's owner (`$owner`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatSlot {
    Seat,
    OtherSeat,
    Owner,
}

impl SeatSlot {
    fn resolve(self, seat: Seat, other_seat: Seat, owner: Seat) -> Seat {
        match self {
            Self::Seat => seat,
            Self::OtherSeat => other_seat,
            Self::Owner => owner,
        }
    }
}

/// A destination in a `Move` action template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationTemplate {
    Play,
    Resolve,
    Battlefield,
    Stack,
    Hand(SeatSlot),
    Library(SeatSlot),
    Graveyard(SeatSlot),
    Exile(SeatSlot),
    Sideboard(SeatSlot),
}

impl DestinationTemplate {
    fn resolve(self, seat: Seat, other_seat: Seat, owner: Seat) -> Destination {
        match self {
            Self::Play => Destination::Computed(ComputedDestination::Play),
            Self::Resolve => Destination::Computed(ComputedDestination::Resolve),
            Self::Battlefield => Destination::Zone(Zone::Battlefield),
            Self::Stack => Destination::Zone(Zone::Stack),
            Self::Hand(slot) => {
                Destination::Zone(Zone::Hand(slot.resolve(seat, other_seat, owner)))
            }
            Self::Library(slot) => {
                Destination::Zone(Zone::Library(slot.resolve(seat, other_seat, owner)))
            }
            Self::Graveyard(slot) => {
                Destination::Zone(Zone::Graveyard(slot.resolve(seat, other_seat, owner)))
            }
            Self::Exile(slot) => {
                Destination::Zone(Zone::Exile(slot.resolve(seat, other_seat, owner)))
            }
            Self::Sideboard(slot) => {
                Destination::Zone(Zone::Sideboard(slot.resolve(seat, other_seat, owner)))
            }
        }
    }

    fn uses_owner(self) -> bool {
        matches!(
            self,
            Self::Hand(SeatSlot::Owner)
                | Self::Library(SeatSlot::Owner)
                | Self::Graveyard(SeatSlot::Owner)
                | Self::Exile(SeatSlot::Owner)
                | Self::Sideboard(SeatSlot::Owner)
        )
    }
}

/// A position in a `Move` action template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionTemplate {
    Top,
    Bottom,
    Nth,
}

impl PositionTemplate {
    fn resolve(self, number: Option<i64>) -> Option<Position> {
        Some(match self {
            Self::Top => Position::Top,
            Self::Bottom => Position::Bottom,
            Self::Nth => Position::Nth(usize::try_from(number?).ok()?),
        })
    }
}

/// An adjustment (`add` or `set`) in a counter or life action template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdjustmentTemplate {
    AddFixed(i32),
    AddNumber,
    SetNumber,
}

impl AdjustmentTemplate {
    fn resolve(self, number: Option<i64>) -> Option<Adjustment> {
        Some(match self {
            Self::AddFixed(delta) => Adjustment::Add(delta),
            Self::AddNumber => Adjustment::Add(i32::try_from(number?).ok()?),
            Self::SetNumber => Adjustment::Set(i32::try_from(number?).ok()?),
        })
    }
}

/// A `u16` count in a template: fixed or `$number`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountTemplate {
    Fixed(u16),
    Number,
}

impl CountTemplate {
    fn resolve(self, number: Option<i64>) -> Option<u16> {
        match self {
            Self::Fixed(count) => Some(count),
            Self::Number => u16::try_from(number?).ok(),
        }
    }
}

/// A library portion in a `Look` or `Shuffle` template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortionTemplate {
    All,
    TopNumber,
    BottomNumber,
}

impl PortionTemplate {
    fn resolve(self, number: Option<i64>) -> Option<Portion> {
        Some(match self {
            Self::All => Portion::All,
            Self::TopNumber => Portion::Top(u16::try_from(number?).ok()?),
            Self::BottomNumber => Portion::Bottom(u16::try_from(number?).ok()?),
        })
    }
}

/// Which counter name a card counter template fills in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterNameTemplate {
    /// The 0-based index into the card's `counter_names` (`$first_counter`..`$third_counter`).
    Slot(u8),
    /// The `$text` entered by the player.
    Text,
}

/// Which counter name a player counter template fills in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerCounterNameTemplate {
    Fixed(&'static str),
    Text,
}

/// What a `Reveal` template reveals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealTemplate {
    WholeZone,
    Objects,
    Random(CountTemplate),
}

/// The typed form of a command's `"action"` in `data/table-commands.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTemplate {
    Move {
        to: DestinationTemplate,
        position: PositionTemplate,
        face: Option<TableFace>,
    },
    Give,
    Tap {
        /// `None` fills `$tapped` from whether any selected card is untapped.
        tapped: Option<bool>,
    },
    Face,
    Flag,
    Peek,
    Counter {
        name: CounterNameTemplate,
        adjustment: AdjustmentTemplate,
    },
    Stats {
        /// `true` fills `$stats` from `values.stats`; `false` resets stats to `None`.
        from_values: bool,
    },
    Damage,
    Note,
    Attach,
    Unattach,
    Clone,
    Remove,
    Arrow,
    Token {
        attached: bool,
    },
    Reveal(RevealTemplate),
    Lend,
    Draw(CountTemplate),
    Mulligan,
    Shuffle(PortionTemplate),
    Look(PortionTemplate),
    AlwaysRevealTop,
    AlwaysLookAtTop,
    SortHand(SortBy),
    Life(AdjustmentTemplate),
    PlayerCounter {
        name: PlayerCounterNameTemplate,
        adjustment: AdjustmentTemplate,
    },
    Flow(Flow),
    StackUntil,
    Roll {
        /// `Some((count, sides))` for a fixed roll (coin flip); `None` for `$count` and `$number`.
        fixed: Option<(u16, u32)>,
    },
    ClearArrows {
        /// `true` for `table.delete_arrow` (`$source`/`$target`); `false` to clear all arrows.
        specific: bool,
    },
    Phase(Option<TablePhase>),
    NextTurn,
    SetAssist(TableAssist),
    Ready,
    Start,
    Undo {
        /// `true` for `library.undo_draw` (`entry: "$entry"`); `false` for `table.undo`.
        entry: bool,
    },
    Rewind,
    Batch,
}

/// Shared context computed once per command invocation to fill an `ActionTemplate`.
pub(super) struct FillContext<'a> {
    pub seat: Seat,
    pub other_seat: Seat,
    pub entry: Option<u32>,
    pub on: bool,
    pub tapped: bool,
    pub number: Option<i64>,
    pub values: &'a Values,
}

impl ActionTemplate {
    /// Whether this template acts on a card selection (`$objects` and `$in`).
    #[must_use]
    pub const fn uses_objects(self) -> bool {
        matches!(
            self,
            Self::Move { .. }
                | Self::Give
                | Self::Tap { .. }
                | Self::Face
                | Self::Flag
                | Self::Peek
                | Self::Counter { .. }
                | Self::Stats { .. }
                | Self::Damage
                | Self::Note
                | Self::Attach
                | Self::Unattach
                | Self::Clone
                | Self::Remove
                | Self::Arrow
                | Self::Reveal(RevealTemplate::Objects)
        )
    }

    /// Whether cards must be grouped by owner when filling this template.
    #[must_use]
    pub fn uses_owner(self) -> bool {
        matches!(self, Self::Move { to, .. } if to.uses_owner())
    }

    /// Whether cards must be grouped by target face when filling this template.
    #[must_use]
    pub const fn uses_face(self) -> bool {
        matches!(self, Self::Face)
    }

    /// The card-counter slot index (`0..3`) if this template names a counter by position.
    #[must_use]
    pub const fn counter_slot(self) -> Option<usize> {
        match self {
            Self::Counter {
                name: CounterNameTemplate::Slot(index),
                ..
            } => Some(index as usize),
            _ => None,
        }
    }

    /// Fills a non-selection template into a `TableAction`, or `None` if a required value is missing.
    pub(super) fn fill_table(
        self,
        ctx: &FillContext<'_>,
        pile: Option<Zone>,
    ) -> Option<TableAction> {
        Some(match self {
            Self::Reveal(RevealTemplate::WholeZone) => TableAction::Reveal {
                zone: pile?,
                objects: None,
                random: None,
                to: vec![ctx.other_seat],
            },
            Self::Reveal(RevealTemplate::Random(count)) => TableAction::Reveal {
                zone: pile?,
                objects: None,
                random: Some(count.resolve(ctx.number)?),
                to: vec![ctx.other_seat],
            },
            Self::Lend => TableAction::Lend {
                zone: pile?,
                to: ctx.other_seat,
            },
            Self::Draw(count) => TableAction::Draw {
                seat: ctx.seat,
                count: count.resolve(ctx.number)?,
            },
            Self::Mulligan => TableAction::Mulligan {
                seat: ctx.seat,
                count: u16::try_from(ctx.number?).ok()?,
            },
            Self::Shuffle(portion) => TableAction::Shuffle {
                seat: ctx.seat,
                portion: portion.resolve(ctx.number)?,
            },
            Self::Look(portion) => TableAction::Look {
                seat: ctx.seat,
                portion: portion.resolve(ctx.number)?,
            },
            Self::AlwaysRevealTop => TableAction::AlwaysRevealTop {
                seat: ctx.seat,
                on: ctx.on,
            },
            Self::AlwaysLookAtTop => TableAction::AlwaysLookAtTop {
                seat: ctx.seat,
                on: ctx.on,
            },
            Self::SortHand(by) => TableAction::SortHand { seat: ctx.seat, by },
            Self::Life(adjustment) => TableAction::Life {
                seat: ctx.seat,
                adjustment: adjustment.resolve(ctx.number)?,
            },
            Self::PlayerCounter { name, adjustment } => TableAction::PlayerCounter {
                seat: ctx.seat,
                name: match name {
                    PlayerCounterNameTemplate::Fixed(text) => text.to_owned(),
                    PlayerCounterNameTemplate::Text => ctx.values.text.clone()?,
                },
                adjustment: adjustment.resolve(ctx.number)?,
            },
            Self::Flow(flow) => TableAction::Flow {
                seat: ctx.seat,
                flow,
                count: u16::try_from(ctx.number?).ok()?,
                source: None,
            },
            Self::StackUntil => TableAction::StackUntil {
                seat: ctx.seat,
                query: ctx.values.text.clone()?,
                hits: u16::try_from(ctx.number?).ok()?,
            },
            Self::Roll { fixed } => match fixed {
                Some((count, sides)) => TableAction::Roll { count, sides },
                None => TableAction::Roll {
                    count: ctx.values.count.unwrap_or(1),
                    sides: u32::try_from(ctx.number?).ok()?,
                },
            },
            Self::ClearArrows { specific: false } => TableAction::ClearArrows {
                from: None,
                to: None,
            },
            Self::Phase(Some(phase)) => TableAction::Phase { phase },
            Self::NextTurn => TableAction::NextTurn {},
            Self::SetAssist(assist) => TableAction::SetAssist { assist, on: ctx.on },
            Self::Ready => TableAction::Ready {
                seat: ctx.seat,
                ready: ctx.on,
            },
            Self::Start => TableAction::Start {
                first: ctx.seat,
                opening: false,
            },
            Self::Undo { entry } => TableAction::Undo {
                entry: if entry { Some(ctx.entry?) } else { None },
            },
            Self::Rewind => TableAction::Rewind { to: ctx.entry? },
            _ => return None,
        })
    }

    /// Fills a card-selection template for one grouped `selection`, or `None` if a required value is
    /// missing.
    pub(super) fn fill_selection(
        self,
        ctx: &FillContext<'_>,
        selection: Selection<TableObjectRef>,
        owner: Seat,
        face: TableFace,
        counter_name: Option<String>,
    ) -> Option<TableAction> {
        Some(match self {
            Self::Move {
                to,
                position,
                face: fixed_face,
            } => TableAction::Move {
                selection,
                to: to.resolve(ctx.seat, ctx.other_seat, owner),
                position: position.resolve(ctx.number)?,
                face: fixed_face,
                tapped: None,
            },
            Self::Give => TableAction::Give {
                selection,
                to: ctx.seat,
            },
            Self::Tap { tapped } => TableAction::Tap {
                selection,
                tapped: tapped.unwrap_or(ctx.tapped),
            },
            Self::Face => TableAction::Face { selection, face },
            Self::Flag => TableAction::Flag {
                selection,
                doesnt_untap: ctx.on,
            },
            Self::Peek => TableAction::Peek { selection },
            Self::Counter { name, adjustment } => TableAction::Counter {
                selection,
                name: match name {
                    CounterNameTemplate::Slot(_) => counter_name?,
                    CounterNameTemplate::Text => ctx.values.text.clone()?,
                },
                adjustment: adjustment.resolve(ctx.number)?,
            },
            Self::Stats { from_values } => TableAction::Stats {
                selection,
                stats: if from_values {
                    Some(ctx.values.stats?)
                } else {
                    None
                },
            },
            Self::Damage => TableAction::Damage {
                selection,
                damage: i32::try_from(ctx.number?).ok()?,
            },
            Self::Note => TableAction::Note {
                selection,
                note: ctx.values.text.clone(),
            },
            Self::Attach => {
                let Some(ArrowTarget::Object(host)) = &ctx.values.target else {
                    return None;
                };
                TableAction::Attach {
                    selection,
                    host: host.clone(),
                }
            }
            Self::Unattach => TableAction::Unattach { selection },
            Self::Clone => TableAction::Clone { selection },
            Self::Remove => TableAction::Remove { selection },
            Self::Arrow => TableAction::Arrow {
                selection,
                to: ctx.values.target.clone()?,
            },
            Self::Reveal(RevealTemplate::Objects) => TableAction::Reveal {
                zone: selection.zone,
                objects: Some(selection.objects),
                random: None,
                to: vec![ctx.other_seat],
            },
            _ => return None,
        })
    }
}
