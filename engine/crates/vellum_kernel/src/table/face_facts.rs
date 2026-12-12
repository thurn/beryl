//! Facts about a face that are reused in per-permanent scans.
//!
//! Implements: none. Indexes facts from the card vocabulary.

use vellum_card::{
    AbilityIx, AbilityKind, Amount, CardDef, Designation, Face, FaceIx, Players, Words,
};

use crate::ids::CardId;
use crate::static_ability::Inputs;

use super::{Capabilities, Capability, GameTable, ManaFace, is_costly, is_tap_for_mana, land_mana};

const MANA_CHANGE: u8 = 1;
const OFF_BATTLEFIELD_STATIC: u8 = 2;
const TAPS_FOR_MULTIPLE: u8 = 4;
const LAYER_EFFECT: u8 = 8;
const UNCONDITIONAL_RULES_FOR_ALL: u8 = 16;
const RECONFIGURES: u8 = 32;
const DAYBOUND: u8 = 64;
const NIGHTBOUND: u8 = 128;

/// The bits of `FaceFacts::mana_flags`.
const COSTLY_MANA: u8 = 1;
const MANA_BEYOND_TAP: u8 = 2;
/// A face flag kept in `FaceFacts::mana_flags`, whose byte has room that `flags` lacks.
const STARTS_ENGINES: u8 = 4;

/// What the engine's scans over every permanent read of a face, found once per game rather
/// than from its abilities each time.
#[derive(Clone, Copy, Debug)]
pub struct FaceFacts {
    /// What it makes as a mana source.
    pub mana: ManaFace,
    /// The kinds of mana the intrinsic abilities of its basic land types make that its
    /// abilities do not write out, a bit per [`vellum_card::ManaColor`] ([`land_mana`]).
    pub land_mana: u8,
    /// Whether the face has a `{T}` mana ability whose mana is restricted (`Ability::spend`).
    pub has_restricted_mana: bool,
    /// The face flags share a byte to keep each face's facts in 16 bytes.
    flags: u8,
    /// The face's mana flags, sharing a byte for the same reason: whether it has a mana ability
    /// that does more than add its mana ([`FaceFacts::has_costly_mana`]), and one whose cost is
    /// more than {T} ([`FaceFacts::has_mana_beyond_tap`]). It also holds start your engines!
    /// ([`FaceFacts::starts_engines`]), for which `flags` has no bit left.
    mana_flags: u8,
    /// What its static abilities read as the layers apply that no layer writes.
    pub inputs: Inputs,
    /// A bit per [`AbilityIx`] of its activated abilities.
    activated: u64,
}

const _: () = assert!(std::mem::size_of::<FaceFacts>() == 16);

impl FaceFacts {
    /// No face: never read, as no object has it up.
    pub(super) const NONE: FaceFacts = FaceFacts {
        mana: ManaFace::Read { other: false },
        land_mana: 0,
        has_restricted_mana: false,
        flags: 0,
        mana_flags: 0,
        inputs: Inputs::NONE,
        activated: 0,
    };

    /// Whether the face has a mana-changing ability ([`AbilityKind::ManaChange`]).
    #[inline]
    pub fn has_mana_change(self) -> bool {
        self.flags & MANA_CHANGE != 0
    }

    /// Whether a printed ability on this face supplies a layer effect.
    #[inline]
    pub fn has_layer_effect(self) -> bool {
        self.flags & LAYER_EFFECT != 0
    }

    /// Whether every printed static rule applies unconditionally to all players.
    #[inline]
    pub fn unconditional_rules_for_all(self) -> bool {
        self.flags & UNCONDITIONAL_RULES_FOR_ALL != 0
    }

    /// Whether the face has reconfigure (see [CR 301.5c]): "An Equipment that's also a creature
    /// can't equip a creature unless that Equipment has reconfigure".
    ///
    /// [CR 301.5c]: https://yawgatog.com/resources/magic-rules/#R3015c
    #[inline]
    pub fn reconfigures(self) -> bool {
        self.flags & RECONFIGURES != 0
    }

    /// Whether the face changes its own characteristics only outside the battlefield.
    #[inline]
    pub fn has_off_battlefield_static(self) -> bool {
        self.flags & OFF_BATTLEFIELD_STATIC != 0
    }

    /// Whether the face has daybound (`vellum_card`'s `Ability::daybound`), which the rules of
    /// day and night read of every permanent.
    #[inline]
    pub fn daybound(self) -> bool {
        self.flags & DAYBOUND != 0
    }

    /// Whether the face has nightbound (`vellum_card`'s `Ability::nightbound`).
    #[inline]
    pub fn nightbound(self) -> bool {
        self.flags & NIGHTBOUND != 0
    }

    /// Whether the face has start your engines! (`vellum_card`'s
    /// `Ability::start_your_engines`), which the state-based actions read of every permanent
    /// while a player has no speed.
    #[inline]
    pub fn starts_engines(self) -> bool {
        self.mana_flags & STARTS_ENGINES != 0
    }

    /// Whether a printed tap ability can produce more than one mana before replacements.
    #[inline]
    pub fn taps_for_multiple(self) -> bool {
        self.flags & TAPS_FOR_MULTIPLE != 0
    }

    /// Whether the face has a mana ability whose cost, its mana aside, is more than {T} alone:
    /// one that sacrifices its source ([`super::is_sacrificed`]), one without {T}, which a tapped
    /// permanent may still activate, or an outlet ([`crate::payable::outlet_part`]). The mana
    /// solver reads a permanent's abilities for one of those only where this, or an ability
    /// from elsewhere than its face, says it may have one.
    #[inline]
    pub fn has_mana_beyond_tap(self) -> bool {
        self.mana_flags & MANA_BEYOND_TAP != 0
    }

    /// Whether the face has a mana ability that does more than add its mana ([`is_costly`]).
    #[inline]
    pub fn has_costly_mana(self) -> bool {
        self.mana_flags & COSTLY_MANA != 0
    }

    /// Whether it has an activated ability (see [CR 602.1]): "Activated abilities have a cost and an
    /// effect."
    ///
    /// [CR 602.1]: https://yawgatog.com/resources/magic-rules/#R6021
    #[inline]
    pub fn activates(self) -> bool {
        self.activated != 0
    }

    /// Its activated abilities, in the face's order.
    #[inline]
    pub fn activated(self) -> impl Iterator<Item = AbilityIx> {
        Self::ability_indices(self.activated)
    }

    #[inline]
    fn ability_indices(mut left: u64) -> impl Iterator<Item = AbilityIx> {
        std::iter::from_fn(move || {
            (left != 0).then(|| {
                let i = u8::try_from(left.trailing_zeros()).expect("an ability bit fits in u8");
                left &= left - 1;
                AbilityIx::new(i)
            })
        })
    }

    /// Out of line: [`super::GameTable::facts`] is inlined into the engine's scans of every
    /// permanent, and this is its rare path (a face past the second, or face down). Inlined
    /// there it costs the rollout benchmark 1.6% of its instructions.
    #[inline(never)]
    pub(super) fn of(face: &Face) -> FaceFacts {
        assert!(face.abilities.len() <= 64, "a face of at most 64 abilities");
        let mut facts = FaceFacts {
            mana: ManaFace::of(face),
            land_mana: land_mana(face, &Words::NONE),
            has_restricted_mana: face
                .abilities
                .iter()
                .any(|a| is_tap_for_mana(a) && a.spend().is_some()),
            flags: UNCONDITIONAL_RULES_FOR_ALL,
            mana_flags: if face.abilities.iter().any(is_costly) {
                COSTLY_MANA
            } else {
                0
            },
            inputs: Inputs::of(face),
            activated: 0,
        };
        for (i, a) in face.abilities.iter().enumerate() {
            if a.kind() == AbilityKind::Activated {
                facts.activated |= 1 << i;
            }
            if a.kind() == AbilityKind::ManaChange {
                facts.flags |= MANA_CHANGE;
            }
            if a.is_reconfigure() {
                facts.flags |= RECONFIGURES;
            }
            if a.is_daybound() {
                facts.flags |= DAYBOUND;
            }
            if a.is_nightbound() {
                facts.flags |= NIGHTBOUND;
            }
            if a.is_start_your_engines() {
                facts.mana_flags |= STARTS_ENGINES;
            }
            if a.kind() == AbilityKind::Mana && a.cost().parts() != [vellum_card::CostPart::TAP] {
                facts.mana_flags |= MANA_BEYOND_TAP;
            }
            if a.kind() == AbilityKind::Mana
                && a.cost().does(vellum_card::CostAction::Tap)
                && (a.produces().amount > 1
                    || match a.product() {
                        [] => false,
                        [term] => !matches!(term.amount, Amount::Fixed(0 | 1)),
                        [_, _, ..] => true,
                    })
            {
                facts.flags |= TAPS_FOR_MULTIPLE;
            }
            if a.kind() == AbilityKind::Static
                && a.rule().is_some_and(|rule| {
                    rule.players != Players::EachPlayer
                        || a.condition().is_some()
                        || a.designation() != Designation::None
                })
            {
                facts.flags &= !UNCONDITIONAL_RULES_FOR_ALL;
            }
            if let Some(layer) = a.layer() {
                facts.flags |= LAYER_EFFECT;
                if layer.is_off_battlefield_self_static() {
                    facts.flags |= OFF_BATTLEFIELD_STATIC;
                }
            }
        }
        facts
    }
}

/// Index only games with abilities that the designation pass handles.
pub(super) fn designated_by_face(defs: &[&CardDef], capabilities: Capabilities) -> Vec<[u64; 2]> {
    if !capabilities.contains(Capability::DesignatedAbilities) {
        return Vec::new();
    }
    defs.iter()
        .map(|def| std::array::from_fn(|i| def.faces.get(i).map_or(0, designated)))
        .collect()
}

fn designated(face: &Face) -> u64 {
    face.abilities.iter().enumerate().fold(0, |mask, (i, a)| {
        if matches!(
            a.designation(),
            Designation::AtLevel(_) | Designation::Solved | Designation::MaxSpeed
        ) {
            mask | (1 << i)
        } else {
            mask
        }
    })
}

impl GameTable {
    /// The abilities whose presence depends on a Class level, a solved Case or max speed, in
    /// face order.
    #[inline]
    pub fn designated_abilities(
        &self,
        card: impl CardId,
        face: FaceIx,
    ) -> Option<impl Iterator<Item = AbilityIx>> {
        let indexed = self.designated.get(card.index())?;
        let mask = indexed
            .get(usize::from(face.get()))
            .copied()
            .unwrap_or_else(|| designated(self.def(card).face(face)));
        (mask != 0).then(|| FaceFacts::ability_indices(mask))
    }
}
