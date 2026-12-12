//! Putting cards onto the battlefield face down by an effect: manifest and cloak.

use super::{Effect, Objects, Players};

/// "[Player] manifests [cards]" or "[player] cloaks [cards]" ([`Effect::Manifest`]): each card
/// becomes a 2/2 face-down creature and is put onto the battlefield under that player's
/// control, one at a time (CR 701.40e). Manifest: Mastery of the Unseen, Soul Summons,
/// Cloudform, Jeskai Infiltrator. Cloak: Ransom Note, Expose the Culprit, Hide in Plain Sight,
/// Cryptic Coat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Who manifests or cloaks, and controls the face-down permanents.
    pub player: Players,
    /// The cards turned face down: the top of a library ([`Objects::LibraryTop`]) or cards in
    /// another zone.
    pub cards: Objects,
    /// Which face-down characteristics they get.
    pub way: FaceDownWay,
}

/// The way an effect puts a card onto the battlefield face down, which decides its
/// characteristics there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FaceDownWay {
    /// Manifest (see CR 701.40a): a 2/2 with no text, [`crate::FaceIx::DOWN`].
    Manifest,
    /// Cloak (see CR 701.58a): a 2/2 with ward {2}, [`crate::FaceIx::DOWN_WARD`].
    Cloak,
}

impl FaceDownWay {
    /// The face a card put onto the battlefield this way has.
    pub const fn face(self) -> crate::FaceIx {
        match self {
            FaceDownWay::Manifest => crate::FaceIx::DOWN,
            FaceDownWay::Cloak => crate::FaceIx::DOWN_WARD,
        }
    }

    /// The other way: manifest for cloak, and cloak for manifest.
    #[must_use]
    pub const fn other(self) -> FaceDownWay {
        match self {
            FaceDownWay::Manifest => FaceDownWay::Cloak,
            FaceDownWay::Cloak => FaceDownWay::Manifest,
        }
    }

    /// The verb as rules text says it, and its third-person form: ("manifest", "manifests")
    /// or ("cloak", "cloaks").
    pub const fn verbs(self) -> (&'static str, &'static str) {
        match self {
            FaceDownWay::Manifest => ("manifest", "manifests"),
            FaceDownWay::Cloak => ("cloak", "cloaks"),
        }
    }
}

impl Effect {
    /// "Manifest the top [count] cards of [players]'s library".
    pub const fn manifest_top(players: &'static Players, count: u8) -> Effect {
        Effect::face_down_top(players, count, FaceDownWay::Manifest)
    }

    /// "Cloak the top [count] cards of [players]'s library".
    pub const fn cloak_top(players: &'static Players, count: u8) -> Effect {
        Effect::face_down_top(players, count, FaceDownWay::Cloak)
    }

    /// "Manifest [cards]", cards in a zone other than the library, by the ability's
    /// controller.
    pub const fn manifest(cards: Objects) -> Effect {
        Effect::Manifest(Manifest {
            player: Players::You,
            cards,
            way: FaceDownWay::Manifest,
        })
    }

    /// "Cloak [cards]", cards in a zone other than the library, by the ability's controller.
    pub const fn cloak(cards: Objects) -> Effect {
        Effect::Manifest(Manifest {
            player: Players::You,
            cards,
            way: FaceDownWay::Cloak,
        })
    }

    const fn face_down_top(players: &'static Players, count: u8, way: FaceDownWay) -> Effect {
        Effect::Manifest(Manifest {
            player: *players,
            cards: Objects::LibraryTop { players, count },
            way,
        })
    }
}
