//! Faces registered during play for text-changed cards and custom-text stack abilities.
//!
//! A match's printed faces are built once from its card records. When a text-changing effect
//! alters a card's rules text or type line (`ObjectView::text` / `type_line`), a cost reduction
//! changes what a card in hand costs (`ObjectView::cost`), or an ability on
//! the stack, or one a script puts there, carries non-printed text (`StackItem::Ability::text`),
//! these helpers append a matching [`ListedFace`] to the list, which the host notices by its
//! length and prepares.

use kit_ui::input::FaceId;
use vellum_protocol::prompt::ShapeBody;
use vellum_protocol::protocol::{
    Candidate, CandidateView, CastingName, ObjectView, PlayerView, StackItem, Status,
};
use vellum_protocol::script::Act;

use super::{FaceList, Faces, ListedFace, Plate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChangedFace {
    base: FaceId,
    type_line: Option<String>,
    text: Option<String>,
    cost: Option<String>,
    mode: bool,
    face: FaceId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CustomPlate {
    source: FaceId,
    triggered: bool,
    choice: bool,
    rules: String,
    face: FaceId,
}

/// What a changed face prints in place of its card's: a type line, rules text and a mana cost,
/// each where it differs, and whether the rules are one mode of a modal spell, which the face
/// prints over its scan's rules box.
#[derive(Clone, Copy)]
struct Changed<'a> {
    type_line: Option<&'a str>,
    rules: Option<&'a str>,
    cost: Option<&'a str>,
    mode: bool,
}

impl<'a> Changed<'a> {
    /// The face of a modal spell's chooser that shows only the mode whose words are `rules`.
    const fn mode(type_line: Option<&'a str>, rules: &'a str) -> Self {
        Changed {
            type_line,
            rules: Some(rules),
            cost: None,
            mode: true,
        }
    }
}

impl FaceList {
    /// Registers dynamic faces for any text-changed object or custom-text stack ability in
    /// `view` not already in the list. Returns whether any face was added.
    pub fn sync_view(&mut self, view: &PlayerView) -> bool {
        let mut added = self.add_class_sections(view);
        for object in &view.objects {
            if object.type_line.is_none() && object.text.is_none() && object.cost.is_none() {
                continue;
            }
            let Some(base) = self.find_printed_object(object) else {
                continue;
            };
            let changed = Changed {
                type_line: object.type_line.as_deref(),
                rules: object.text.as_deref(),
                cost: object.cost.as_deref(),
                mode: false,
            };
            added |= self.add_text_face(base, changed);
        }
        if let Status::Deciding { decision } = &view.status
            && let ShapeBody::Mode {
                about,
                selection: Some(selection),
                ..
            } = &decision.prompt.body
            && let Some(slot) = about.first()
            && let Some(object) = view.objects.iter().find(|o| o.slot == *slot)
            && let Some(base) = self.find_printed_object(object)
        {
            // A mode's label is its printed text, which the session sends as a literal.
            for label in selection
                .options
                .iter()
                .filter_map(|o| o.label.as_literal())
            {
                added |=
                    self.add_text_face(base, Changed::mode(object.type_line.as_deref(), label));
            }
        }
        if let Status::Deciding { decision } = &view.status {
            for candidate in &decision.candidates {
                match candidate.option {
                    Candidate::Cast { slot, .. } => {
                        if let Some(object) = view.objects.iter().find(|object| object.slot == slot)
                            && let Some((base, changed)) = self.cast_choice(object, candidate)
                            && (changed.rules.is_some() || changed.cost.is_some())
                        {
                            added |= self.add_text_face(base, changed);
                        }
                    }
                    Candidate::Activate { slot, .. } => {
                        if let Some(rules) = candidate.text.as_deref()
                            && let Some(object) =
                                view.objects.iter().find(|object| object.slot == slot)
                            && let Some(source) = self.activation_choice_source(object)
                        {
                            added |= self.add_custom_plate(source, false, true, rules);
                        }
                    }
                    _ => {}
                }
            }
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
            added |= self.add_custom_plate(source, *triggered, false, rules);
        }
        added
    }

    /// Zero-allocation lookup of a previously registered text-changed face.
    pub(super) fn find_changed_object(&self, base: FaceId, object: &ObjectView) -> Option<FaceId> {
        self.text_face(
            base,
            Changed {
                type_line: object.type_line.as_deref(),
                rules: object.text.as_deref(),
                cost: object.cost.as_deref(),
                mode: false,
            },
        )
    }

    /// A copy of the spell's face that shows only one mode, whose words are `rules`.
    #[must_use]
    pub fn mode_face(&self, object: &ObjectView, rules: &str) -> Option<FaceId> {
        let base = self.find_printed_object(object)?;
        self.text_face(base, Changed::mode(object.type_line.as_deref(), rules))
    }

    /// The face of one way to cast the card, with its rules text for that choice.
    #[must_use]
    pub fn cast_choice_face(
        &self,
        object: &ObjectView,
        candidate: &CandidateView,
    ) -> Option<FaceId> {
        let (base, changed) = self.cast_choice(object, candidate)?;
        Some(self.text_face(base, changed).unwrap_or(base))
    }

    fn cast_choice<'a>(
        &self,
        object: &'a ObjectView,
        candidate: &'a CandidateView,
    ) -> Option<(FaceId, Changed<'a>)> {
        let Candidate::Cast {
            face,
            ref casting_costs,
            ..
        } = candidate.option
        else {
            return None;
        };
        let (base, type_line) = self.cast_choice_base(object, face)?;
        let cost = casting_costs
            .iter()
            .find(|cost| cost.kind == CastingName::Alternative);
        let cost = cost.map(|cost| {
            if cost.mana.is_empty() {
                "{0}"
            } else {
                cost.mana.as_str()
            }
        });
        Some((
            base,
            Changed {
                type_line,
                rules: candidate.text.as_deref(),
                cost,
                mode: false,
            },
        ))
    }

    /// The plate of an activated ability whose choice has current rules text.
    #[must_use]
    pub fn activation_choice_face(&self, object: &ObjectView, rules: &str) -> Option<FaceId> {
        let source = self.activation_choice_source(object)?;
        self.custom_plate(source, false, true, rules)
    }

    fn activation_choice_source(&self, object: &ObjectView) -> Option<FaceId> {
        self.ability_source(object.name.as_deref()?, object.printing)
    }

    fn cast_choice_base<'a>(
        &self,
        object: &'a ObjectView,
        face: u8,
    ) -> Option<(FaceId, Option<&'a str>)> {
        let base = self.face_of(object.name.as_deref()?, face)?;
        let type_line = object
            .type_line
            .as_deref()
            .filter(|_| self.find_printed_object(object) == Some(base));
        Some((base, type_line))
    }

    fn text_face(&self, base: FaceId, changed: Changed<'_>) -> Option<FaceId> {
        self.changed_faces
            .iter()
            .find(|entry| {
                entry.base == base
                    && entry.type_line.as_deref() == changed.type_line
                    && entry.text.as_deref() == changed.rules
                    && entry.cost.as_deref() == changed.cost
                    && entry.mode == changed.mode
            })
            .map(|entry| entry.face)
    }

    fn add_text_face(&mut self, base: FaceId, changed: Changed<'_>) -> bool {
        let Changed {
            type_line,
            rules,
            cost,
            mode,
        } = changed;
        if self.text_face(base, changed).is_some() {
            return false;
        }
        let Some(id) = self.next_id() else {
            return false;
        };
        let Some(mut printed) = self.faces.get(usize::from(base.0)).cloned() else {
            return false;
        };
        if let Some(type_line) = type_line
            && printed.text.type_line != type_line
        {
            let current = type_line.to_owned();
            printed.printed_type_line =
                Some(std::mem::replace(&mut printed.text.type_line, current));
        }
        if let Some(rules) = rules {
            printed.text.rules = Some(rules.to_owned());
        }
        // A mode's words are printed over the scan's rules box, as Arena's mode chooser shows
        // each mode. Other changed words leave the scan as printed.
        printed.mode = rules.filter(|_| mode).map(str::to_owned);
        // The picture stays the card's scan. A changed type line is drawn over the scan's type
        // line, and a changed cost over its cost corner; changed rules text is said by the
        // inspector and by the plates of the abilities the card puts on the stack.
        if let Some(cost) = cost
            && printed.text.mana_cost.as_deref() != Some(cost)
        {
            printed.printed_cost = Some(printed.text.mana_cost.take().unwrap_or_default());
            printed.text.mana_cost = Some(cost.to_owned());
        }
        self.faces.push(printed);
        self.changed_faces.push(ChangedFace {
            base,
            type_line: type_line.map(str::to_owned),
            text: rules.map(str::to_owned),
            cost: cost.map(str::to_owned),
            mode,
            face: id,
        });
        true
    }

    /// Zero-allocation lookup of a previously registered custom-text ability plate.
    pub(super) fn find_custom_plate(
        &self,
        source: FaceId,
        triggered: bool,
        rules: &str,
    ) -> Option<FaceId> {
        self.custom_plate(source, triggered, false, rules)
    }

    fn custom_plate(
        &self,
        source: FaceId,
        triggered: bool,
        choice: bool,
        rules: &str,
    ) -> Option<FaceId> {
        self.custom_plates
            .iter()
            .find(|entry| {
                entry.source == source
                    && entry.triggered == triggered
                    && entry.choice == choice
                    && entry.rules == rules
            })
            .map(|entry| entry.face)
    }

    fn add_custom_plate(
        &mut self,
        source: FaceId,
        triggered: bool,
        choice: bool,
        rules: &str,
    ) -> bool {
        if self
            .custom_plate(source, triggered, choice, rules)
            .is_some()
        {
            return false;
        }
        let Some(id) = self.next_id() else {
            return false;
        };
        let Some(printed) = self.faces.get(usize::from(source.0)).cloned() else {
            return false;
        };
        self.faces.push(ListedFace {
            image: printed.image,
            names: Vec::new(),
            colors: printed.colors,
            printed: None,
            text: printed.text,
            plate: Some(Plate {
                source,
                triggered,
                choice,
                rules: rules.to_owned(),
            }),
            printed_cost: None,
            printed_type_line: None,
            mode: None,
            adventure: None,
        });
        self.custom_plates.push(CustomPlate {
            source,
            triggered,
            choice,
            rules: rules.to_owned(),
            face: id,
        });
        true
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
