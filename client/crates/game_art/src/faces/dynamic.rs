//! Faces registered during play for text-changed cards and custom-text stack abilities.
//!
//! A match's printed faces are built once from its card records. When a text-changing effect
//! alters a card's rules text or type line (`ObjectView::text` / `type_line`), or an ability on
//! the stack, or one a script puts there, carries non-printed text (`StackItem::Ability::text`),
//! these helpers append a matching [`ListedFace`] to the list, which the host notices by its
//! length and prepares.

use beryl_protocol::protocol::{ObjectView, PlayerView, StackItem};
use beryl_protocol::script::Act;
use kit_ui::input::FaceId;

use super::{FaceList, Faces, ListedFace, Plate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChangedFace {
    base: FaceId,
    type_line: Option<String>,
    text: Option<String>,
    face: FaceId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CustomPlate {
    source: FaceId,
    triggered: bool,
    rules: String,
    face: FaceId,
}

impl FaceList {
    /// Registers dynamic faces for any text-changed object or custom-text stack ability in
    /// `view` not already in the list. Returns whether any face was added.
    pub fn sync_view(&mut self, view: &PlayerView) -> bool {
        let mut added = false;
        for object in &view.objects {
            if object.type_line.is_none() && object.text.is_none() {
                continue;
            }
            let Some(base) = self.find_printed_object(object) else {
                continue;
            };
            if self.find_changed_object(base, object).is_some() {
                continue;
            }
            let Some(id) = self.next_id() else {
                break;
            };
            let Some(printed) = self.faces.get(usize::from(base.0)).cloned() else {
                continue;
            };
            let mut text = printed.text;
            if let Some(type_line) = &object.type_line {
                text.type_line.clone_from(type_line);
            }
            if let Some(rules) = &object.text {
                text.rules = Some(rules.clone());
            }
            // The scan prints the card's old words, so the asset worker draws Beryl's frame
            // with the changed type line and rules text, and takes only the art from the scan.
            self.faces.push(ListedFace {
                image: printed.image,
                names: printed.names,
                colors: printed.colors,
                printed: printed.printed,
                text,
                plate: None,
                art_only: true,
            });
            self.changed_faces.push(ChangedFace {
                base,
                type_line: object.type_line.clone(),
                text: object.text.clone(),
                face: id,
            });
            added = true;
        }
        // An ability that goes on the stack and resolves within one script, as a cycling
        // ability does, is on no view's stack, so the script's `emerge` steps are read too.
        let emerging = (view.script.iter())
            .flat_map(|script| script.beats.iter().flatten())
            .filter_map(|step| match &step.act {
                Act::Emerge { item, .. } => Some(item),
                _ => None,
            });
        for item in view.stack_with_resolving().chain(emerging) {
            let StackItem::Ability {
                name,
                triggered,
                text: Some(rules),
                ..
            } = item
            else {
                continue;
            };
            let Some(source) = self.ability_source(name, view.ability_printing(item)) else {
                continue;
            };
            if self.find_custom_plate(source, *triggered, rules).is_some() {
                continue;
            }
            let Some(id) = self.next_id() else {
                break;
            };
            let Some(printed) = self.faces.get(usize::from(source.0)).cloned() else {
                continue;
            };
            self.faces.push(ListedFace {
                image: printed.image,
                names: Vec::new(),
                colors: printed.colors,
                printed: None,
                text: printed.text,
                plate: Some(Plate {
                    source,
                    triggered: *triggered,
                    choice: false,
                    rules: rules.clone(),
                }),
                art_only: false,
            });
            self.custom_plates.push(CustomPlate {
                source,
                triggered: *triggered,
                rules: rules.clone(),
                face: id,
            });
            added = true;
        }
        added
    }

    /// Zero-allocation lookup of a previously registered text-changed face.
    pub(super) fn find_changed_object(&self, base: FaceId, object: &ObjectView) -> Option<FaceId> {
        self.changed_faces
            .iter()
            .find(|entry| {
                entry.base == base
                    && entry.type_line == object.type_line
                    && entry.text == object.text
            })
            .map(|entry| entry.face)
    }

    /// Zero-allocation lookup of a previously registered custom-text ability plate.
    pub(super) fn find_custom_plate(
        &self,
        source: FaceId,
        triggered: bool,
        rules: &str,
    ) -> Option<FaceId> {
        self.custom_plates
            .iter()
            .find(|entry| {
                entry.source == source && entry.triggered == triggered && entry.rules == rules
            })
            .map(|entry| entry.face)
    }

    fn next_id(&self) -> Option<FaceId> {
        u16::try_from(self.faces.len()).ok().map(FaceId)
    }
}

impl Faces {
    /// Registers any text-changed card face or custom-text ability plate in `view`. New faces
    /// are appended with no layer yet, and every face listed before keeps its layers: the host
    /// sees the longer list, prepares only the new faces and grows its arrays around the faces
    /// already uploaded. [`Self::number`] stays the same, because a new number would tell the
    /// host to make its arrays again from placeholders, and every card on the table would show
    /// its placeholder until its face was prepared again.
    pub fn sync_view(&mut self, view: &PlayerView) {
        if self.list.sync_view(view) {
            let count = self.list.faces.len();
            self.board.resize(count, None);
            self.full.resize(count, None);
            self.asked.resize(count, false);
        }
    }
}
