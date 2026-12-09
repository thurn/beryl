//! Printed front-face inputs for the battlefield layer walk.
//!
//! Implements: none. Indexes layer inputs without applying effects.

use vellum_card::{Colors, Face};

use crate::event::{Listens, Replaces};
use crate::ids::CardId;
use crate::layout::{Large, Layout, PerLayout, Small};
use crate::object::Derived;
use crate::rule_changes::Rules;
use crate::subtypes::GameSubtypes;

use super::{FaceFacts, GameTable};

/// The front-face values shared by every permanent with the same definition.
#[derive(Clone, Copy, Debug)]
pub struct LayerFace {
    small: Derived<Small>,
    large: Derived<Large>,
    pub facts: FaceFacts,
    pub listening: Listens,
    pub replacing: Replaces,
    /// Rules that apply to every player without reading settled characteristics.
    pub rules_for_all: Rules,
    /// Whether the face's rules need to be evaluated after the layers.
    pub deferred_rules: bool,
}

struct LayerRow;

impl PerLayout for LayerRow {
    type Of<L: Layout> = Derived<L>;
}

impl LayerFace {
    pub(super) fn new(
        face: &'static Face,
        subtypes: GameSubtypes,
        facts: FaceFacts,
        listening: Listens,
        replacing: Replaces,
        player_rules: Rules,
    ) -> Self {
        fn row<L: Layout>(face: &Face, subtypes: GameSubtypes) -> Derived<L> {
            Derived {
                power: L::Pt::from(face.power.unwrap_or(0)),
                toughness: L::Pt::from(face.toughness.unwrap_or(0)),
                types: face.types,
                supertypes: face.supertypes,
                colors: face.colors,
                protection: Colors::NONE,
                keywords: face.keywords,
                subtypes,
                ..Derived::default()
            }
        }

        // Coverage builds record the abilities individually.
        let defer_rules = cfg!(debug_assertions) || !facts.unconditional_rules_for_all();
        Self {
            small: row(face, subtypes),
            large: row(face, subtypes),
            facts,
            listening,
            replacing,
            rules_for_all: if defer_rules {
                Rules::NONE
            } else {
                player_rules
            },
            deferred_rules: defer_rules && !player_rules.is_empty(),
        }
    }

    #[inline]
    pub(crate) fn row<L: Layout>(&self) -> Derived<L> {
        L::of::<LayerRow>(self.small, self.large)
    }
}

impl GameTable {
    #[inline]
    pub(crate) fn front_layer_face(&self, card: impl CardId) -> &LayerFace {
        &self.layer_faces[card.index()]
    }
}
