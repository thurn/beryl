//! Adventure card face metadata and registration for cards whose card-store layout is
//! `adventure`.
//!
//! Both halves of an Adventure card share one printed card and one Scryfall scan, so both lookups
//! (the permanent's name and the Adventure spell's name) carry the same combined printed faces.
//! Each lookup records which box is active ([`AdventureBox`]) so the drawn frame can highlight
//! the active Adventure box and the table can mark an Adventure spell on the stack without
//! matching card names.

use kit_ui::input::FaceId;
use vellum_protocol::card_records::CardEntry;

use super::{FaceList, ListedFace, PrintedText, name_hash, printed_text};

/// Which box of an Adventure card's combined frame a [`ListedFace`] represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdventureBox {
    /// The main permanent face (in hand, on the battlefield, in exile, or cast as the permanent).
    Permanent,
    /// The Adventure spell face (cast as an Adventure on the stack, or chosen in a cast prompt).
    Adventure,
}

/// The secondary Adventure face carried alongside the permanent face on a card whose card-store
/// layout is `adventure`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdventureFace {
    /// The Adventure spell's printed name, such as `"Petty Theft"` or `"Stomp"`.
    pub name: String,
    /// The Adventure spell's colors as the card store gives them (`W`, `U`, `B`, `R`, `G`).
    pub colors: Vec<String>,
    /// The Adventure spell's printed mana cost, type line and rules text.
    pub text: PrintedText,
    /// Which box of the combined frame is active for this lookup.
    pub active: AdventureBox,
}

impl ListedFace {
    /// Which box of an Adventure card is active for this face, or `None` for other layouts.
    #[must_use]
    pub fn adventure_box(&self) -> Option<AdventureBox> {
        self.adventure.as_ref().map(|adventure| adventure.active)
    }

    /// Whether this face represents the Adventure spell half of an Adventure card.
    #[must_use]
    pub fn is_adventure_active(&self) -> bool {
        self.adventure_box() == Some(AdventureBox::Adventure)
    }
}

/// Builds the [`AdventureFace`] carried on an Adventure card's faces, if `entry` has layout
/// `adventure` and at least two printed faces.
pub(super) fn entry_adventure(
    entry: &CardEntry,
    token: bool,
    active: AdventureBox,
) -> Option<AdventureFace> {
    if entry.layout != "adventure" || entry.faces.len() < 2 {
        return None;
    }
    let adventure = &entry.faces[1];
    let (_, text) = printed_text(adventure, token);
    Some(AdventureFace {
        name: adventure.name.clone(),
        colors: adventure.colors.clone(),
        text,
        active,
    })
}

impl FaceList {
    /// Lists both faces of an `adventure` card as combined frames sharing the permanent's scan,
    /// one with [`AdventureBox::Permanent`] active and one with [`AdventureBox::Adventure`] active.
    pub(super) fn add_adventure_entry(&mut self, asked: &str, entry: &CardEntry, token: bool) {
        let permanent = &entry.faces[0];
        let adventure = &entry.faces[1];
        let (printed, text) = printed_text(permanent, token);
        let perm_adventure = entry_adventure(entry, token, AdventureBox::Permanent);
        let mut perm_names = vec![permanent.name.clone(), entry.name.clone()];
        if asked != adventure.name {
            perm_names.push(asked.to_owned());
        }
        let perm_id = self.add(
            &permanent.images.large,
            perm_names,
            &permanent.colors,
            printed,
            text.clone(),
        );
        if self.faces[usize::from(perm_id.0)].adventure.is_none() {
            self.faces[usize::from(perm_id.0)].adventure = perm_adventure;
        }

        let adv_id = self.find(&adventure.name).unwrap_or_else(|| {
            let id = FaceId(u16::try_from(self.faces.len()).expect("a match has under 2^16 faces"));
            self.faces.push(ListedFace {
                image: permanent.images.large.clone(),
                // Keep the permanent's name first so the drawn frame's top bar and placeholders
                // title the card with its permanent name, matching Arena's full Adventure card.
                names: vec![permanent.name.clone(), adventure.name.clone()],
                colors: permanent.colors.clone(),
                printed: None,
                text,
                plate: None,
                printed_cost: None,
                printed_type_line: None,
                mode: None,
                adventure: entry_adventure(entry, token, AdventureBox::Adventure),
            });
            let hash = name_hash(&adventure.name);
            let search = self.by_name.binary_search_by(|(other_hash, other, _)| {
                (*other_hash, other.as_str()).cmp(&(hash, adventure.name.as_str()))
            });
            if let Err(at) = search {
                self.by_name.insert(at, (hash, adventure.name.clone(), id));
            }
            id
        });

        if !token {
            let ids = vec![perm_id, adv_id];
            for name in [asked, entry.name.as_str()] {
                self.cards
                    .entry(name.to_owned())
                    .or_insert_with(|| ids.clone());
            }
        }
    }
}
