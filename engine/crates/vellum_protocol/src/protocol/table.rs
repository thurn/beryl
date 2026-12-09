//! Wire data for a manual table, projected for one viewer.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vellum_messages::Msg;

use super::{ObjectId, PowerToughness, Side, TargetRef, ZoneName};
use crate::script::{Arrow, Subject};

mod actions;

pub use actions::TableActionRefs;

/// An opaque object reference issued to one viewer for one published view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableObjectRef {
    view: String,
    handle: u32,
    // An arrow source can follow this hand card to where an earlier batch member played it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after_move: Option<bool>,
}

/// The action schema shared with the host log, with viewer references in every object field.
pub type TableAction = vellum_table::Action<TableObjectRef>;

/// The parts a [`TableAction`] is built from, so that a client builds an action as a typed
/// value rather than as JSON that it then parses.
pub mod table_action {
    pub use vellum_table::action::{
        Adjustment, ComputedDestination, Destination, Flow, Portion, Position, SeenObject,
        Selection, SortBy, Target,
    };
    pub use vellum_table::state::{Assist, Card, Face, Phase, Row, Seat, Zone};
}

/// An actionable card or stack marker in this view, with the zone required by commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableObjectAction {
    pub subject: Subject,
    pub reference: TableObjectRef,
    pub zone: vellum_table::state::Zone,
}

/// The manual commands suggested by a slot's visible face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCardCommands {
    /// Editable power and toughness before counters are applied.
    pub base_stats: Option<PowerToughness>,
    pub counter_names: [String; 3],
    pub auto_attach: bool,
    /// Library instructions printed on the visible face, when the assist is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<TableFlowOption>,
    // Activated abilities on the visible battlefield face, when the assist is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<TableAbilityOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableAbilityOption {
    pub label: String,
    pub requires_x: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableFlowOption {
    pub kind: vellum_table::action::Flow,
    pub count: u16,
}

/// A battlefield row explicitly chosen by a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowName {
    Creatures,
    Others,
    Lands,
}

/// The face of a card that the manual table is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FaceName {
    #[default]
    Front,
    Back,
    Down,
}

impl FaceName {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip predicate takes a reference"
    )]
    pub(super) fn is_front(&self) -> bool {
        *self == Self::Front
    }
}

/// A manual marker's stable stack identity and its source face as seen when it was placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualAbility {
    /// The number used by the marker's ability subject in animation scripts.
    pub id: u32,
    /// None when the viewer does not know the source.
    pub face: Option<FaceName>,
}

/// A counter with a rules-defined or player-supplied name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedCounter<N = i32> {
    pub name: String,
    pub count: N,
}

/// The current phase on the manual table's turn track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TablePhase {
    Untap,
    Upkeep,
    Draw,
    FirstMain,
    BeginningOfCombat,
    DeclareAttackers,
    DeclareBlockers,
    CombatDamage,
    EndOfCombat,
    SecondMain,
    End,
}

impl From<TablePhase> for vellum_table::state::Phase {
    fn from(phase: TablePhase) -> Self {
        match phase {
            TablePhase::Untap => Self::Untap,
            TablePhase::Upkeep => Self::Upkeep,
            TablePhase::Draw => Self::Draw,
            TablePhase::FirstMain => Self::FirstMain,
            TablePhase::BeginningOfCombat => Self::BeginningOfCombat,
            TablePhase::DeclareAttackers => Self::DeclareAttackers,
            TablePhase::DeclareBlockers => Self::DeclareBlockers,
            TablePhase::CombatDamage => Self::CombatDamage,
            TablePhase::EndOfCombat => Self::EndOfCombat,
            TablePhase::SecondMain => Self::SecondMain,
            TablePhase::End => Self::End,
        }
    }
}

/// A zone belonging to a player, relative to the viewer. In a shared-deck game a library or
/// graveyard `side` names the player who acts (who shuffles, looks or scries), and the zone is
/// the shared one ([`PlayerView::shared`](crate::protocol::PlayerView::shared)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneRef {
    pub side: Side,
    pub zone: ZoneName,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub n: u32,
    /// The actor's display name as seen by the viewer.
    pub by: String,
    /// Whether the actor is the viewer, whose lines the log draws brighter. Views recorded
    /// before the field read as false.
    #[serde(default)]
    pub by_viewer: bool,
    pub text: Msg,
    pub struck: bool,
    pub undoable: bool,
    pub blocked_by: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalView {
    pub id: u32,
    pub revision: u32,
    pub title: Msg,
    pub lines: Vec<ProposalLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalLine {
    pub id: u32,
    pub text: Msg,
    pub whose: Side,
    pub on: bool,
}

/// A state nudge. The host uses its id to look up the action when the viewer clicks it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelView {
    pub id: u32,
    pub on: TargetRef,
    pub text: Msg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each assist has its own switch"
)]
pub struct AssistsView {
    pub turn_upkeep: bool,
    pub combat: bool,
    pub state_nudges: bool,
    pub library_flows: bool,
    pub ability_menus: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_tap: bool,
}

/// Destinations shown by a manual sorting tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PileName {
    Top,
    Bottom,
    Graveyard,
}

/// A host-held prompt as seen by the seat answering it. Card IDs are stage
/// slots from that seat's view. In a sort, each row in `placed` is ordered
/// first card first and belongs to the pile at the same index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TablePrompt {
    Sort {
        title: String,
        cards: Vec<ObjectId>,
        piles: Vec<PileName>,
        placed: Vec<Vec<ObjectId>>,
    },
    Choose {
        title: String,
        options: Vec<String>,
        selected: Option<usize>,
    },
    Opening {
        hand: Vec<ObjectId>,
        mulligans: u16,
        to_bottom: Option<u16>,
        bottom: Vec<ObjectId>,
    },
}

/// A click in the authenticated seat's current prompt or assist. A placement index
/// counts cards in the destination after removing the card being placed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Answer {
    Place {
        card: ObjectId,
        pile: PileName,
        index: usize,
    },
    Unplace {
        card: ObjectId,
    },
    Pick {
        option: usize,
    },
    Keep,
    Mulligan,
    Bottom {
        card: ObjectId,
    },
    Done,
    Cancel,
    ProposalLine {
        id: u32,
        line: u32,
        on: bool,
    },
    ApplyProposal {
        id: u32,
        revision: u32,
    },
    /// Advance a local AI table from the revision shown to the player.
    AdvanceAi {
        revision: u32,
        session: super::SessionId,
        pass: bool,
        with_action: bool,
    },
    ApplyLabel {
        id: u32,
    },
    ActivateAbility {
        source: TableObjectRef,
        row: usize,
        x: Option<u16>,
    },
}

/// A player's ordered slots for the zones whose order is specific to manual play.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualPiles {
    /// Left to right.
    pub hand: Vec<ObjectId>,
    /// Bottom first.
    pub exile: Vec<ObjectId>,
    /// Bottom first.
    pub sideboard: Vec<ObjectId>,
}

impl ManualPiles {
    pub(crate) fn order(&self, zone: ZoneName) -> Option<&Vec<ObjectId>> {
        match zone {
            ZoneName::Hand => Some(&self.hand),
            ZoneName::Exile => Some(&self.exile),
            ZoneName::Sideboard => Some(&self.sideboard),
            _ => None,
        }
    }

    pub(crate) fn order_mut(&mut self, zone: ZoneName) -> Option<&mut Vec<ObjectId>> {
        match zone {
            ZoneName::Hand => Some(&mut self.hand),
            ZoneName::Exile => Some(&mut self.exile),
            ZoneName::Sideboard => Some(&mut self.sideboard),
            _ => None,
        }
    }
}

/// Ordered slots by the side whose zone contains them, relative to the viewer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualOrders {
    pub you: ManualPiles,
    pub opponent: ManualPiles,
}

/// A manual arrow between subjects in the viewer's current layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableArrow {
    pub arrow: Arrow,
    pub from: Subject,
    pub to: Subject,
    // Whether the viewer drew this arrow and can remove it.
    pub own: bool,
}

/// The other seat's connection as seen by the viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LinkState {
    #[default]
    Alone,
    Connected {
        direct: bool,
        round_trip_ms: Option<u32>,
    },
    Reconnecting,
    Left,
}

impl LinkState {
    fn is_alone(&self) -> bool {
        *self == Self::Alone
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiTableView {
    pub session: super::SessionId,
    pub revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Msg>,
}

/// What the viewer can see or use on a manual table in addition to the shared game view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<AiTableView>,
    pub log: Vec<LogLine>,
    pub proposals: Vec<ProposalView>,
    pub labels: Vec<LabelView>,
    pub assists: AssistsView,
    pub phase: TablePhase,
    pub seats: u8,
    /// The viewer's absolute seat, omitted for seat zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    pub orders: ManualOrders,
    /// Hidden zones lent to this viewer. Reveals authorize individual object actions.
    pub acting: Vec<ZoneRef>,
    /// References for actionable objects and stack markers shown in this view.
    pub object_actions: Vec<TableObjectAction>,
    /// Card command facts keyed by stage slot.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub card_commands: BTreeMap<ObjectId, TableCardCommands>,
    /// The viewer's library has Keep top card revealed enabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub top_revealed: bool,
    /// The viewer keeps looking at the top of their library.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub top_known: bool,
    /// Visible slots whose power and toughness were set by a player.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual_stats: Vec<super::ObjectId>,
    /// The viewer's latest draw, even when another entry blocks undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_draw: Option<u32>,
    /// The viewer's deck tokens, in deck list order, for the ten numbered shortcuts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deck_tokens: Vec<crate::ipc::decks::CardTokenLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<TablePrompt>,
    // A guided start is waiting for one seat to choose play or draw.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub choosing_first: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrows: Vec<TableArrow>,
    #[serde(default, skip_serializing_if = "LinkState::is_alone")]
    pub link: LinkState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_name: Option<String>,
    // Marks to restore when a viewer opens the latest view without the earlier scripts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal_marks: Option<Vec<ObjectId>>,
    /// The mana sources that would pay each eligible spell in the viewer's hand.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub auto_tap: BTreeMap<ObjectId, Vec<ObjectId>>,
}
