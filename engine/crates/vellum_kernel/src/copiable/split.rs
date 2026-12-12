//! Combined copiable characteristics of a split card outside the stack.
//!
//! Implements: CR 709.4

use std::hash::{Hash, Hasher};

use vellum_card::definition::Shape;
use vellum_card::{
    Ability, Colors, CopyChange, Face, FaceIx, Keywords, ManaCost, Supertypes, Types,
};

use super::Copiable;
use crate::layout::Layout;
use crate::table::GameTable;

// A spell or permanent's copiable record hashes as before. Only the values read
// off the stack can mark a split card as having both halves.
impl<L: Layout> Hash for Copiable<L> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.card.hash(h);
        self.face.hash(h);
        self.additions.hash(h);
        self.read.hash(h);
        self.component_face.hash(h);
        if self.off_stack {
            self.off_stack.hash(h);
        }
    }
}

impl<L: Layout> Copiable<L> {
    /// The values to read off the stack.
    #[inline]
    pub(crate) const fn with_other_half(mut self) -> Self {
        self.off_stack = true;
        self
    }

    /// The other half when both exist ([CR 709.4]): "In every zone except the stack,
    /// the characteristics of a split card are those of its two halves combined."
    ///
    /// [CR 709.4]: https://yawgatog.com/resources/magic-rules/#R7094
    #[inline]
    pub(super) fn other_half(self, t: &GameTable) -> Option<&'static Face> {
        (self.off_stack
            && !self.face.is_face_down()
            && matches!(self.shape(t), Shape::Split { .. }))
        .then(|| t.def(self.card).face(FaceIx::BACK))
    }

    /// The abilities of the other half of a split card off the stack, which it has as well as
    /// those of its face up ([CR 709.4c]): "A split card has each card type specified on
    /// either of its halves and each ability in the text box of each half." None for any
    /// other values. [`crate::State::abilities`] lists them after the face's own.
    ///
    /// [CR 709.4c]: https://yawgatog.com/resources/magic-rules/#R7094c
    #[inline]
    pub fn other_half_abilities(self, t: &GameTable) -> &'static [Ability] {
        self.other_half(t).map_or(&[], |half| half.abilities)
    }

    /// The copiable keyword abilities, including those of both halves where they exist
    /// (see CR 709.4c), merged components (see CR 702.140e), and copy exceptions
    /// (see CR 707.9a).
    pub fn keywords(self, t: &GameTable) -> Keywords {
        let keywords = self.face(t).keywords;
        let keywords = self
            .other_half(t)
            .map_or(keywords, |half| keywords.union(half.keywords));
        self.with_keyword_additions(t, keywords)
    }

    /// Reads copy exceptions and merged components in order. A color exception omits the
    /// characteristic-defining abilities that define color (see [CR 707.9d]). A later copy
    /// exception or merge can add one.
    ///
    /// [CR 707.9d]: https://yawgatog.com/resources/magic-rules/#R7079d
    #[cold]
    #[inline(never)]
    fn with_keyword_additions(self, t: &GameTable, mut keywords: Keywords) -> Keywords {
        for addition in self.additions() {
            if addition.is_every_ability() {
                keywords = keywords.union(t.def(addition.card()).face(addition.face()).keywords);
            }
            let changes = addition.changes(t);
            if changes
                .iter()
                .any(|change| matches!(change, CopyChange::Colors(_)))
            {
                keywords = keywords.minus(Keywords::DEVOID);
            }
            for change in changes {
                if let CopyChange::AddKeywords(added) = *change {
                    keywords = keywords.union(added);
                }
            }
        }
        keywords
    }

    /// The printed card types of the values, including both halves where they exist.
    pub fn types(self, t: &GameTable) -> Types {
        let types = self.face(t).types;
        self.other_half(t)
            .map_or(types, |half| types.union(half.types))
    }

    /// The printed supertypes of the values, including both halves where they exist.
    pub fn supertypes(self, t: &GameTable) -> Supertypes {
        let types = self.face(t).supertypes;
        self.other_half(t)
            .map_or(types, |half| types.union(half.supertypes))
    }

    /// The mana cost of the copiable characteristics before any value of X is applied.
    pub fn mana_cost(self, t: &GameTable) -> ManaCost {
        let cost = self.face(t).cost;
        self.other_half(t).map_or(cost, |half| cost.plus(half.cost))
    }

    /// The names the object has. [CR 709.4a]: "An object has the chosen name if one
    /// of its names is the chosen name."
    ///
    /// [CR 709.4a]: https://yawgatog.com/resources/magic-rules/#R7094a
    #[must_use]
    pub fn names(self, t: &GameTable) -> [Option<&'static str>; 2] {
        // CR 709.4d: "The characteristics of a fused split spell on the stack are also
        // those of its two halves combined".
        if self.face == FaceIx::FUSED {
            let def = t.def(self.card);
            return [
                Some(def.face_name(FaceIx::FRONT)),
                Some(def.face_name(FaceIx::BACK)),
            ];
        }
        let first = self.name(t);
        [
            (!first.is_empty()).then_some(first),
            self.other_half(t).map(|half| half.name),
        ]
    }

    /// Whether the object has a particular name.
    pub fn has_name(self, t: &GameTable, name: &str) -> bool {
        self.names(t)
            .into_iter()
            .flatten()
            .any(|actual| actual == name)
    }

    /// Whether the spell would have the name if cast with the supplied face
    /// (see CR 709.3b and CR 709.4a). A face-down spell has no name (see CR 708.2a).
    pub fn has_name_as_spell(self, t: &GameTable, face: &Face, name: &str) -> bool {
        let def = t.def(self.card);
        def.face_ixs()
            .find(|&index| std::ptr::eq(def.face(index), face))
            .is_some_and(|index| self.turned(t, index).has_name(t, name))
    }

    pub(super) fn printed_colors(self, t: &GameTable) -> Colors {
        let colors = self.face(t).colors;
        self.other_half(t)
            .map_or(colors, |half| colors.union(half.colors))
    }
}
