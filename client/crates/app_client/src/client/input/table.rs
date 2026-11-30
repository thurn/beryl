//! Maps table hits to individual cards and to piles or battlefield groups.

use app_screens::screens::Screen;
use beryl_protocol::protocol::{ObjectId, ZoneName};
use game_hud::inspect::Viewed;
use game_table::table::{Place as TablePlace, attached_cards};
use kit_frame::frame::{Place, Resolved, Role};
use kit_scene::input::Target;

use super::{Node, PointerScene, SceneTarget, tray_grid};

impl PointerScene<'_> {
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
        (attached_cards(view, host).next().is_some()).then_some(Viewed::Attached(host))
    }

    pub(super) fn table_target(&self, element: &Resolved) -> SceneTarget {
        // The top card and its pile share an input target.
        let pile = super::super::viewing::pointer_pile(
            element.place,
            self.screen,
            !self.sheet,
            self.manual_library,
        );
        let node = match (element.role, pile) {
            (Role::Card, _) if let Some(row) = self.collapsed_row(element.place) => Node::Pile(row),
            (Role::Card, _) if let Some(group) = self.attachment_group(element) => {
                Node::Pile(group)
            }
            (Role::Pile, Some(pile)) => Node::Pile(pile),
            (Role::Card, Some(pile)) if !element.interactive => Node::Pile(pile),
            (Role::Card, _) => Node::Card(element.id.0 as usize),
            _ => tray_grid(element.id).map_or(Node::Other(element.id), Node::Tray),
        };
        Target {
            node,
            container: Some(element.place),
        }
    }
}
