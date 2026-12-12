//! A permanent of a scenario's setup and its builder.

use vellum_card::{CounterKind, FaceIx};

use crate::Counters;

/// A permanent on the battlefield at the start, under its owner's control. It has been there
/// since its controller's turn began. A planeswalker has the printed loyalty of its face up
/// unless `counters` says otherwise.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent setup facts a scenario's builder sets one at a time"
)]
pub struct Permanent {
    pub card: &'static str,
    pub tapped: bool,
    /// The face up: the back face for a double-faced card that entered transformed.
    pub face: FaceIx,
    pub counters: Option<Counters>,
    /// Cards its owner owns in exile "exiled with" it, as its own ability would have exiled
    /// them (CR 607.2a).
    pub exiled_with: &'static [&'static str],
    /// A token, not a card (CR 111.1): one a card of the setup creates.
    pub token: bool,
    /// It came under its controller's control this turn, so it can't attack or use its tap
    /// abilities yet ([CR 302.6](https://yawgatog.com/resources/magic-rules/#R3026)).
    pub sick: bool,
    /// Face down because it was manifested or cloaked, so it can be turned face up for its
    /// mana cost.
    pub manifested: bool,
}

impl Permanent {
    pub const fn new(card: &'static str) -> Permanent {
        Permanent {
            card,
            tapped: false,
            face: FaceIx::FRONT,
            counters: None,
            exiled_with: &[],
            token: false,
            sick: false,
            manifested: false,
        }
    }

    /// A token named `card`, the name its definition gives it, which some card of the setup
    /// creates, so the game has its definition
    /// ([CR 111.1](https://yawgatog.com/resources/magic-rules/#R1111)): "A token is a marker
    /// used to represent any permanent that isn't represented by a card."
    pub const fn token(card: &'static str) -> Permanent {
        Permanent {
            token: true,
            ..Permanent::new(card)
        }
    }

    /// Summoning sick ([CR 302.6](https://yawgatog.com/resources/magic-rules/#R3026)): "A
    /// creature's activated ability with the tap symbol or the untap symbol in its activation
    /// cost can't be activated unless the creature has been under its controller's control
    /// continuously since their most recent turn began. A creature can't attack unless it has
    /// been under its controller's control continuously since their most recent turn began."
    #[must_use]
    pub const fn sick(self) -> Permanent {
        Permanent { sick: true, ..self }
    }

    /// With `cards` in exile "exiled with" it.
    #[must_use]
    pub const fn exiled_with(self, cards: &'static [&'static str]) -> Permanent {
        Permanent {
            exiled_with: cards,
            ..self
        }
    }

    /// With its back face up, as a double-faced card put onto the battlefield transformed.
    #[must_use]
    pub const fn transformed(self) -> Permanent {
        Permanent {
            face: FaceIx::BACK,
            ..self
        }
    }

    /// With the alternative characteristics of a flipped permanent.
    #[must_use]
    pub const fn flipped(self) -> Permanent {
        Permanent {
            face: FaceIx::BACK,
            ..self
        }
    }

    /// Face down: a 2/2 creature with no name or text, which only its controller knows. A
    /// card with disguise is face down as a resolved disguise spell is, with ward {2}; any
    /// other card as manifest dread leaves it.
    #[must_use]
    pub const fn face_down(self) -> Permanent {
        Permanent {
            face: FaceIx::DOWN,
            ..self
        }
    }

    /// Manifested (CR 701.40a): face down, and can be turned face up for its mana cost if it is
    /// a creature card.
    #[must_use]
    pub const fn manifested(self) -> Permanent {
        Permanent {
            face: FaceIx::DOWN,
            manifested: true,
            ..self
        }
    }

    /// Cloaked (CR 701.58a): manifested with ward {2}.
    #[must_use]
    pub const fn cloaked(self) -> Permanent {
        Permanent {
            face: FaceIx::DOWN_WARD,
            manifested: true,
            ..self
        }
    }

    /// With `count` counters of `kind`.
    #[must_use]
    pub const fn counters(self, kind: CounterKind, count: u8) -> Permanent {
        Permanent {
            counters: Some(Counters { kind, count }),
            ..self
        }
    }

    #[must_use]
    pub const fn tapped(self) -> Permanent {
        Permanent {
            tapped: true,
            ..self
        }
    }
}
