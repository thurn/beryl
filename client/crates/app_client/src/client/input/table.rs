//! Maps table hits to individual cards and to piles or battlefield groups, and table objects
//! to the focus targets they make (`kit_scene::targets`).

use app_screens::screens::Screen;
use game_hud::inspect::Viewed;
use game_table::table::{Place as TablePlace, Table, has_attachments, host_slot};
use kit_frame::frame::{Place, Resolved, Role};
use kit_scene::input::Target;
use kit_scene::targets::TableTarget;
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::{ObjectId, Side, ZoneName};

use super::{Node, PointerScene, SceneTarget, tray_grid};

/// What deciding which node a table element stands for needs to know of the client: the
/// pointer's scene (`PointerScene::table_target`) and the list of focus targets
/// (`TableScene::focus_target`) read it alike, so a press and the focus treat the same
/// elements as one.
#[derive(Clone, Copy)]
pub(in crate::client) struct TableScene<'a> {
    pub table: &'a Table,
    pub view: Option<&'a PlayerView>,
    pub screen: Screen,
    /// Whether a sheet is open over the screen.
    pub sheet: bool,
    /// Whether a press on the library opens it, as at a manual table.
    pub manual_library: bool,
}

impl TableScene<'_> {
    /// The viewer of the battlefield row a card at `place` stands in, when that row is
    /// collapsed into one pile: every card of the pile shares the one target that opens it.
    fn collapsed_row(&self, place: Place) -> Option<Viewed> {
        if self.sheet || !matches!(self.screen, Screen::Game | Screen::Table) {
            return None;
        }
        let Some(TablePlace::Card {
            zone: ZoneName::Battlefield,
            side,
            row: Some(row),
        }) = TablePlace::in_frame(place)
        else {
            return None;
        };
        self.table.rows().collapsed(side, row)?;
        Some(Viewed::Row { side, row })
    }

    /// When attachments share a touch target, pressing the host opens the group.
    fn attachment_group(&self, element: &Resolved) -> Option<Viewed> {
        if !element.interactive || !self.table.layout().groups_attachments() {
            return None;
        }
        let TablePlace::Card {
            zone: ZoneName::Battlefield,
            row: Some(_),
            ..
        } = TablePlace::in_frame(element.place)?
        else {
            return None;
        };
        let view = self.view?;
        let host = u16::try_from(element.id.0).ok().map(ObjectId)?;
        has_attachments(view, host).then_some(Viewed::Attached(host))
    }

    /// The node a press on the table element `element` reaches.
    pub(in crate::client) fn table_node(&self, element: &Resolved) -> Node {
        // The top card and its pile share an input target.
        let pile = super::super::viewing::pointer_pile(
            element.place,
            self.screen,
            !self.sheet,
            self.manual_library,
        );
        match (element.role, pile) {
            (Role::Card, _) if let Some(row) = self.collapsed_row(element.place) => Node::Pile(row),
            (Role::Card, _) if let Some(group) = self.attachment_group(element) => {
                Node::Pile(group)
            }
            (Role::Pile, Some(pile)) => Node::Pile(pile),
            (Role::Card, Some(pile)) if !element.interactive => Node::Pile(pile),
            (Role::Card, _) => Node::Card(element.id.0 as usize),
            _ => tray_grid(element.id).map_or(Node::Other(element.id), Node::Tray),
        }
    }

    /// The focus target a table card, pile or player makes: its group, in the order the group
    /// keys walk them, and the key it shares with the elements a press treats as one (a
    /// collapsed row, an attachment group, a pile and its top card). `None` for an element of
    /// the flat layer other than a player's life total, which is judged as a flat control.
    pub(in crate::client) fn focus_target(&self, element: &Resolved) -> Option<TableTarget> {
        let group = match (element.role, TablePlace::in_frame(element.place)?) {
            (Role::Player, TablePlace::Layer) => PLAYERS,
            (_, TablePlace::Layer) => return None,
            (_, TablePlace::Card { zone, side, .. }) => match (zone, side) {
                (ZoneName::Hand, Side::YOU) => HAND,
                (ZoneName::Battlefield, Side::YOU) => YOURS,
                (ZoneName::Stack, _) => STACK,
                // The opponent's hand is drawn on their side of the table.
                (ZoneName::Battlefield | ZoneName::Hand, Side::OPPONENT) => THEIRS,
                (ZoneName::Library | ZoneName::Graveyard | ZoneName::Exile, _) => PILES,
                _ => return None,
            },
            (_, TablePlace::SharedPile(_)) => PILES,
            // The revealed cards are drawn in the middle of the table, by the stack.
            (_, TablePlace::Revealed) => STACK,
        };
        let shared = match self.table_node(element) {
            Node::Pile(viewed) => Some(viewed),
            _ => self.tucked_under(element).map(Viewed::Attached),
        };
        Some(TableTarget {
            group,
            shared: shared.map(shared_key),
        })
    }

    /// The host of a card that lies under it where attachments share their host's touch target
    /// (`attachment_group`): such a card cannot be pressed by itself, and its edge that shows
    /// belongs to its host's target.
    fn tucked_under(&self, element: &Resolved) -> Option<ObjectId> {
        if element.interactive
            || element.role != Role::Card
            || !self.table.layout().groups_attachments()
        {
            return None;
        }
        let view = self.view?;
        let find = |slot: ObjectId| view.objects.iter().find(|object| object.slot == slot);
        let slot = u16::try_from(element.id.0).ok().map(ObjectId)?;
        host_slot(find(slot)?, find)
    }
}

/// The table groups, in the order the group keys walk them.
const HAND: u8 = 1;
const YOURS: u8 = 2;
const STACK: u8 = 3;
const THEIRS: u8 = 4;
const PLAYERS: u8 = 5;
const PILES: u8 = 6;

/// A number that is the same for two pile viewers exactly when they are the same, which the
/// focus list merges targets by.
fn shared_key(viewed: Viewed) -> u64 {
    let side = |side: Side| match side {
        Side::YOU => 1,
        Side::OPPONENT => 2,
        _ => unreachable!("two seats"),
    };
    let (kind, value) = match viewed {
        Viewed::Pile(owner, zone) => (1, owner.map_or(0, side) << 8 | zone as u64),
        Viewed::Attached(host) => (2, u64::from(host.0)),
        Viewed::Revealed => (3, 0),
        Viewed::Row { side: owner, row } => (4, side(owner) << 8 | row as u64),
    };
    kind << 32 | value
}

impl PointerScene<'_> {
    pub(super) fn table_target(&self, element: &Resolved) -> SceneTarget {
        Target {
            node: self.table_scene().table_node(element),
            container: Some(element.place),
        }
    }

    pub(super) fn table_scene(&self) -> TableScene<'_> {
        TableScene {
            table: self.table,
            view: self.view,
            screen: self.screen,
            sheet: self.sheet,
            manual_library: self.manual_library,
        }
    }
}
