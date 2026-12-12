//! Abilities that define or set power and toughness off the battlefield.
//!
//! Implements: CR 604.3
//!
//! A characteristic-defining ability works in every zone ([CR 604.3]): "Characteristic-defining
//! abilities function in all zones. They also function outside the game and before the game
//! begins." On the battlefield the layers apply it in layer 7a (`vellum_rules`' `layers`). A
//! card in a graveyard, hand, library or exile, or a spell on the stack, has no layer results,
//! so a read of its power or toughness evaluates the ability here: Tarmogoyf in a graveyard
//! counts the card types among cards in all graveyards, itself included.
//!
//! The card table admits a "power is equal to [amount]" only as a characteristic-defining
//! ability (`static_ability::read_amounts`), and only amounts the layers can read as they
//! apply, so this module evaluates exactly those. A game with no such card pays one test of
//! [`Capability::DefinesPt`] for each read off the battlefield.
//!
//! [CR 604.3]: https://yawgatog.com/resources/magic-rules/#R6043

use vellum_card::{Amount, Filter, Modification, Objects, Players, Types, Words, Zone};

use crate::filter::Evaluate;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::object::Flag;
use crate::player_set::PlayerSet;
use crate::state::{State, ZoneKey};
use crate::static_ability::GraveyardScope;
use crate::table::{Capability, GameTable};

impl<L: Layout> State<L> {
    /// The power and toughness of the object in `slot`, which is not a permanent: its
    /// copiable values ([`State::copiable_pt`]), then what its characteristic-defining
    /// abilities define (see [CR 613.4a]): "Layer 7a: Effects from characteristic-defining
    /// abilities that define power and/or toughness are applied." The effects that reach other
    /// zones change no power, but the object's own static ability may set its base values
    /// in layer 7b. One test while no card of the game has either kind of ability.
    ///
    /// [CR 613.4a]: https://yawgatog.com/resources/magic-rules/#R6134a
    #[inline]
    pub(crate) fn pt_elsewhere(&self, t: &GameTable, slot: L::Slot) -> (L::Pt, L::Pt) {
        if t.can(Capability::DefinesPt) {
            self.defined_pt(t, slot)
        } else {
            let (power, toughness) = self.copiable_pt(t, slot);
            (L::Pt::from(power), L::Pt::from(toughness))
        }
    }

    /// [`State::pt_elsewhere`] in a game with a card that defines its power. Out of line: a
    /// game comes here only with such a card in it.
    #[cold]
    #[inline(never)]
    fn defined_pt(&self, t: &GameTable, slot: L::Slot) -> (L::Pt, L::Pt) {
        let (power, toughness) = self.copiable_pt(t, slot);
        let (mut power, mut toughness) = (L::Pt::from(power), L::Pt::from(toughness));
        let values = self.copiable(slot);
        let omits_definitions = values.omits_pt_definitions(t);
        let self_static = values.facts(t).has_off_battlefield_static();
        if omits_definitions && !self_static {
            return (power, toughness);
        }
        // see CR 108.4a: "If anything asks for the controller of a card that doesn't have one
        // (because it's not a permanent or spell), use its owner instead." A card in a shared
        // library or graveyard has no owner, so any count that depends on "you" is zero.
        let you = self.controller_or_owner(slot);
        let words = self.words_of(slot);
        let number = |amount: &Amount| {
            use crate::layout::Number as _;
            L::Pt::saturating_from_usize(self.defined(t, amount, you, &words))
        };
        for ability in values.face(t).abilities {
            let Some(spec) = ability.layer() else {
                continue;
            };
            // The table admits layer 7a definitions only on the object itself.
            if spec.condition.is_some() || omits_definitions {
                continue;
            }
            for modification in spec.modifications {
                match *modification {
                    Modification::SetPower(amount) => power = number(amount),
                    Modification::SetPt(p, tough) => {
                        (power, toughness) = (number(p), number(tough));
                    }
                    Modification::Control
                    | Modification::AddTypes(_)
                    | Modification::AddSupertypes(_)
                    | Modification::RemoveTypes(_)
                    | Modification::SetTypes(_)
                    | Modification::AddSubtypeWord(_)
                    | Modification::SetSubtypeWord(_)
                    | Modification::SetLandTypeWords(_)
                    | Modification::AddKeywords(_)
                    | Modification::Grant(_)
                    | Modification::ModifyPt(..)
                    | Modification::ModifyPtBy(..)
                    | Modification::LoseAllAbilities
                    | Modification::LoseAbility(_)
                    | Modification::SetColorWords(_)
                    | Modification::AddColorWords(_)
                    | Modification::AddChosenColor
                    | Modification::SetBasePt(..)
                    | Modification::SwitchPt
                    | Modification::AddProtection(_)
                    | Modification::GrantEscape
                    | Modification::GrantRetrace
                    | Modification::AddEveryCreatureType
                    | Modification::Lend(_) => {}
                }
            }
        }
        if self_static {
            // See CR 613.4b: "Layer 7b: Effects that set power and/or toughness to a specific
            // number or value are applied." Base values apply after layer 7a.
            let base = |amount: &Amount| {
                if matches!(*amount, Amount::ManaValue(Objects::Those)) {
                    use crate::layout::Number as _;
                    L::Pt::saturating_from_usize(
                        usize::try_from(self.mana_value(t, slot)).unwrap_or(usize::MAX),
                    )
                } else {
                    number(amount)
                }
            };
            for modification in super::zone_characteristics::self_static_parts(values, t) {
                if let Modification::SetBasePt(p, tough) = modification {
                    (power, toughness) = (base(p), base(tough));
                }
            }
        }
        (power, toughness)
    }

    /// The value of `amount`, which a characteristic-defining ability of an object off the
    /// battlefield reads for `you`, its owner (or `None` in a shared library or graveyard),
    /// through `words`, its text changes: the amounts `static_ability::read_amounts` admits.
    /// A count of permanents reads their layer results, as they stand.
    fn defined(&self, t: &GameTable, amount: &Amount, you: Option<Seat>, words: &Words) -> usize {
        match *amount {
            Amount::Fixed(n) => usize::from(n),
            // Card factors are `u8` and battlefield counts fit in `u16`, so `usize` cannot overflow.
            Amount::Times(n, amount) => usize::from(n) * self.defined(t, amount, you, words),
            Amount::Plus(n, amount) => self.defined(t, amount, you, words) + usize::from(n),
            Amount::DividedBy { of, by } => self.defined(t, of, you, words) / usize::from(by),
            Amount::Half { of, round_up } => {
                let whole = self.defined(t, of, you, words);
                if round_up {
                    whole.div_ceil(2)
                } else {
                    whole / 2
                }
            }
            Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter,
            }) => {
                let Some(you) = you.or_else(|| (!depends_on_you(filter)).then_some(Seat::P0))
                else {
                    return 0;
                };
                (self.battlefield().iter())
                    .filter(|&&slot| filter.matches(self, t, slot, you, words))
                    .count()
            }
            Amount::Count(objects) => self.cards_in_graveyard_scope(
                GraveyardScope::of(objects).expect("card table checks graveyard amounts"),
                you,
            ),
            Amount::CardTypesAmong(objects) => self.card_types_in_graveyard_scope(
                t,
                GraveyardScope::of(objects).expect("card table checks graveyard amounts"),
                you,
            ),
            // An X/X token's X lasts as long as the permanent (`Ability::sized_by_x`): off the
            // battlefield, until it ceases to exist, it has none.
            Amount::X => 0,
            Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)
            | Amount::DifferentPowers(_)
            | Amount::Party(_) => unreachable!(
                "the card table refuses an amount a characteristic-defining ability cannot read"
            ),
        }
    }

    /// Counts cards in the named graveyards, counting a shared graveyard once.
    /// The ordered piles give the count by length. Only objects in the shared slot pool
    /// can be temporary noncards (see [CR 111.6]: "A token isn't a card").
    ///
    /// [CR 111.6]: https://yawgatog.com/resources/magic-rules/#R1116
    #[cold]
    #[inline(never)]
    pub fn cards_in_graveyard_scope(&self, scope: GraveyardScope, you: Option<Seat>) -> usize {
        let piles = match scope {
            GraveyardScope::All => self.zone_owners(Zone::Graveyard),
            GraveyardScope::Controller => you.map_or(PlayerSet::NOBODY, PlayerSet::only),
        };
        let len: usize = piles
            .in_seat_order()
            .map(|seat| self.graveyard(seat).len())
            .sum();
        if len == 0 {
            return 0;
        }
        let noncards: usize = piles
            .in_seat_order()
            .map(|seat| {
                let pool = self.zone(ZoneKey::Of(seat, Zone::Graveyard)) & L::TOKEN_POOL;
                pool.iter()
                    .filter(|&slot| {
                        let object = self.object(slot);
                        object.is_token() || object.flags().has(Flag::Copy)
                    })
                    .count()
            })
            .sum();
        len - noncards
    }

    /// The number of distinct card types across all graveyards.
    pub fn card_types_in_graveyards(&self, t: &GameTable) -> usize {
        self.card_types_in_graveyard_scope(t, GraveyardScope::All, None)
    }

    /// The cards of the given types in one player's graveyard. See [CR 111.6]: "A token isn't
    /// a card". Like the distinct-type count, this uses the
    /// cards' own type lines and abilities while the layers are being recomputed.
    ///
    /// [CR 111.6]: https://yawgatog.com/resources/magic-rules/#R1116
    #[cold]
    #[inline(never)]
    pub fn graveyard_cards_of_types(&self, t: &GameTable, player: Seat, types: Types) -> usize {
        self.graveyard(player)
            .iter()
            .filter(|&&slot| {
                let object = self.object(slot);
                !object.is_token()
                    && !object.flags().has(Flag::Copy)
                    && self.types_without_reach(t, slot).intersects(types)
            })
            .count()
    }

    /// The number of card types among the cards in the named graveyards (see [CR 300.1]): "The card
    /// types are artifact, battle, conspiracy, creature, dungeon, enchantment, instant,
    /// kindred, land, phenomenon, plane, planeswalker, scheme, sorcery, and vanguard." Each type
    /// counts once, however many cards have it. A token in a graveyard is not a card
    /// (see [CR 108.2]) and counts for nothing in the moment before it ceases to exist
    /// (see [CR 111.7]): "A token that's in a zone other than the battlefield ceases to exist." The
    /// graveyards are read in seat order, a shared graveyard once. The layers pass the
    /// ability's controller as they apply (see [CR 109.5]): "For a static ability, this is
    /// the current controller of the object it's on."
    ///
    /// A split card has the card types of both halves there (see [CR 709.4c]): "A split card
    /// has each card type specified on either of its halves". The effects that change the
    /// characteristics of cards in other zones are not read here: their filters may read a
    /// graveyard card's power, which a characteristic-defining ability of this kind defines
    /// by this count.
    ///
    /// [CR 300.1]: https://yawgatog.com/resources/magic-rules/#R3001
    /// [CR 108.2]: https://yawgatog.com/resources/magic-rules/#R1082
    /// [CR 111.7]: https://yawgatog.com/resources/magic-rules/#R1117
    /// [CR 709.4c]: https://yawgatog.com/resources/magic-rules/#R7094c
    /// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
    #[cold]
    #[inline(never)]
    pub fn card_types_in_graveyard_scope(
        &self,
        t: &GameTable,
        scope: GraveyardScope,
        you: Option<Seat>,
    ) -> usize {
        let owners = match scope {
            GraveyardScope::All => self.zone_owners(Zone::Graveyard),
            GraveyardScope::Controller => you.map_or(PlayerSet::NOBODY, PlayerSet::only),
        };
        usize::try_from(self.graveyard_card_types(t, owners).0.count_ones())
            .expect("a bit count fits in usize")
    }

    /// The card types counted by [`Self::card_types_in_graveyard_scope`], also used by the
    /// inspector to list the distinct types behind a count.
    pub fn graveyard_card_types(&self, t: &GameTable, owners: PlayerSet) -> Types {
        let mut types = Types::NONE;
        for player in owners.in_seat_order() {
            for &slot in self.graveyard(player) {
                if self.object(slot).is_token() {
                    continue;
                }
                types = types.union(if t.can(Capability::OtherZoneCharacteristics) {
                    self.types_without_reach(t, slot)
                } else {
                    self.definition(slot).face(t).types
                });
            }
        }
        types
    }
}

/// Whether `filter` reads `you` (through a player reference other than `EachPlayer`).
fn depends_on_you(filter: Filter) -> bool {
    match filter {
        Filter::Whose(p) | Filter::Owned(p) => !matches!(p, Players::EachPlayer),
        Filter::Not(f) => depends_on_you(*f),
        Filter::All(fs) | Filter::AnyOf(fs) => fs.iter().any(|&f| depends_on_you(f)),
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::InZone(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use vellum_card::definition::Shape;
    use vellum_card::{
        Ability, Amount, CardDef, Face, LayerSpec, Modification, Objects, Types, Zone,
    };

    use crate::format::Format;
    use crate::ids::Seat;
    use crate::layout::Small;
    use crate::profile::Profile;
    use crate::state::State;
    use crate::table::{CardTable, GameTable};

    static HUGE_POWER: CardDef = CardDef {
        name: "Test Huge Power",
        shape: Shape::Single,
        faces: &[Face {
            name: "Test Huge Power",
            types: Types::CREATURE,
            abilities: &[Ability::static_ability(&LayerSpec {
                affected: Objects::This,
                condition: None,
                modifications: &[Modification::SetPower(&Amount::Times(
                    255,
                    &Amount::Times(
                        255,
                        &Amount::Times(255, &Amount::Times(255, &Amount::Fixed(1))),
                    ),
                ))],
            })],
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static TABLE: CardTable = CardTable::new(&[&HUGE_POWER]);

    #[test]
    fn large_defined_power_exceeds_i32_max() {
        let deck: &[(u8, &str)] = &[(60, "Test Huge Power")];
        let t = GameTable::new(Format::CONSTRUCTED, &TABLE, [deck, deck]).unwrap();
        let mut s = State::<Small>::new(&t, 1, Profile::EXACT).unwrap().widen();
        let slot = s.library(Seat::P0)[0];
        s.board().place(slot, Zone::Graveyard).unwrap();
        let expected = 255_i64.pow(4);
        assert!(expected > i64::from(i32::MAX));
        assert_eq!(s.power(&t, slot), expected);
    }
}
