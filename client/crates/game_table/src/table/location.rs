//! Maps game locations to the toolkit's labelled places.

use kit_frame::frame::Place as FramePlace;
use vellum_protocol::protocol::{RowName, Side, ZoneName};

use super::MAX_SIDES;

const REVEALED: &str = "revealed";

/// A card's zone, side and row, or a location outside the game board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Layer,
    Card {
        zone: ZoneName,
        side: Side,
        row: Option<RowName>,
    },
    /// A card in the shared library, graveyard or exile pile of a shared-deck table.
    SharedPile(ZoneName),
    Revealed,
}

macro_rules! with_rows {
    ($prefix:expr) => {
        [
            $prefix,
            concat!($prefix, ".creatures"),
            concat!($prefix, ".others"),
            concat!($prefix, ".lands"),
        ]
    };
}

// The stack's labels are shared by every player. Each opponent's own labels say "theirs",
// followed by their side's number from the third side on ("theirs2" for side 2), so that a tree
// or story names each opponent's zones apart.
macro_rules! zone_labels {
    (@sides owned $word:literal) => {
        [
            with_rows!(concat!($word, ".yours")),
            with_rows!(concat!($word, ".theirs")),
            with_rows!(concat!($word, ".theirs2")),
            with_rows!(concat!($word, ".theirs3")),
            with_rows!(concat!($word, ".theirs4")),
            with_rows!(concat!($word, ".theirs5")),
        ]
    };
    (@sides shared $word:literal) => {
        [with_rows!($word); MAX_SIDES]
    };
    ($($zone:ident => $scope:ident $word:literal),* $(,)?) => {
        const fn labels(zone: ZoneName) -> &'static [[&'static str; 4]; MAX_SIDES] {
            match zone {
                $(ZoneName::$zone => &zone_labels!(@sides $scope $word),)*
            }
        }

        fn zone_named(word: &str) -> Option<ZoneName> {
            match word {
                $($word => Some(ZoneName::$zone),)*
                _ => None,
            }
        }

        const fn shared_label(zone: ZoneName) -> &'static str {
            match zone {
                $(ZoneName::$zone => $word,)*
            }
        }
    };
}

zone_labels! {
    Library => owned "library",
    Hand => owned "hand",
    Battlefield => owned "battlefield",
    Graveyard => owned "graveyard",
    Exile => owned "exile",
    Stack => shared "stack",
    Nowhere => owned "nowhere",
    Sideboard => owned "sideboard",
    Merged => owned "merged",
    Command => owned "command",
}

impl Place {
    /// The place is a card's spot on the battlefield.
    #[must_use]
    pub fn on_battlefield(self) -> bool {
        matches!(
            self,
            Self::Card {
                zone: ZoneName::Battlefield,
                ..
            }
        )
    }

    /// The label printed for this place. Both players share one stack in the tree.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Layer => "",
            Self::Revealed => REVEALED,
            Self::SharedPile(zone) => shared_label(zone),
            Self::Card { zone, side, row } => {
                let row = match row {
                    None => 0,
                    Some(RowName::Creatures) => 1,
                    Some(RowName::Others) => 2,
                    Some(RowName::Lands) => 3,
                };
                labels(zone)[side.index()][row]
            }
        }
    }

    /// Reads a tree or story label. A stack label denotes the shared stack.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        if label == REVEALED {
            return Some(Self::Revealed);
        }
        let mut parts = label.split('.');
        let zone = zone_named(parts.next()?)?;
        let side = if zone == ZoneName::Stack {
            Side::YOU
        } else {
            match parts.next() {
                None if matches!(
                    zone,
                    ZoneName::Library | ZoneName::Graveyard | ZoneName::Exile
                ) =>
                {
                    return Some(Self::SharedPile(zone));
                }
                Some("yours") => Side::YOU,
                Some("theirs") => Side::OPPONENT,
                Some(word) => {
                    let number: u8 = word.strip_prefix("theirs")?.parse().ok()?;
                    if !(2..MAX_SIDES as u8).contains(&number) {
                        return None;
                    }
                    Side::new(number)
                }
                None => return None,
            }
        };
        let row = match parts.next() {
            None => None,
            Some("creatures") => Some(RowName::Creatures),
            Some("others") => Some(RowName::Others),
            Some("lands") => Some(RowName::Lands),
            _ => return None,
        };
        (parts.next().is_none()).then_some(Self::Card { zone, side, row })
    }

    /// Recovers a game location from a frame element without losing the owner of a stack object.
    #[must_use]
    pub fn in_frame(place: FramePlace) -> Option<Self> {
        if place == FramePlace::Layer {
            return Some(Self::Layer);
        }
        let mut location = Self::from_label(place.label())?;
        if let Self::Card {
            zone: ZoneName::Stack,
            side,
            ..
        } = &mut location
            && place.variant() != 0
        {
            // A stack object's frame place names its owner's side as its variant.
            *side = Side::new(place.variant());
        }
        Some(location)
    }
}

impl From<Place> for FramePlace {
    fn from(place: Place) -> Self {
        match place {
            Place::Layer => Self::Layer,
            Place::Card {
                zone: ZoneName::Stack,
                side,
                ..
            } if side != Side::YOU => {
                let variant = u8::try_from(side.index()).expect("at most `MAX_SIDES` sides");
                Self::with_variant(place.label(), variant)
            }
            _ => Self::named(place.label()),
        }
    }
}
