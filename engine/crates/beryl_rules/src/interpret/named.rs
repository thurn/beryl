//! A value a resolving spell or ability chooses, and the instructions after it that read
//! it: "Choose a card name, then target player mills a card. If a card with the chosen name
//! was milled this way, ...".
//!
//! The value is asked in the catalog prompt shape ([`crate::interpret::catalog`]), as a
//! permanent's choice as it enters is, and kept in the resolution's registers until it ends.
//! A question pauses the resolution, which runs again from its start with the answers given
//! so far, so the value is chosen again from the record each time.
//!
//! The instruction and the condition apply rules that other modules own: choosing a card
//! name (`beryl_kernel`'s table of names) and mill. A filter that compares names with an
//! object the resolution names ([`Filter::SameNameAs`]) is read here too.
//!
//! Implements: none. It carries out rules that other modules implement.

use beryl_card::{ChosenKind, Filter, Objects, Players, Words};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::filter::Evaluate as _;
use crate::interpret::{Outcome, Run, Scene, choices};
use crate::layout::Layout;
use crate::query::Copiable;
use beryl_kernel::event::Event;

/// [`Effect::ChooseValue`](beryl_card::Effect::ChooseValue): "[player] chooses a [kind]", as
/// the instruction is reached (see [CR 608.2d]): "If an effect of a spell or ability offers
/// any choices other than choices already made as part of casting the spell, activating the
/// ability, or otherwise putting the spell or ability on the stack, the player announces
/// these while applying the effect." With no such player nothing is chosen. The outcome is
/// that something was done, acting on no object.
///
/// Out of line: a game without a card that chooses so never comes here.
///
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    kind: ChosenKind,
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(player) else {
        return Ok(Outcome::NOTHING);
    };
    let (game, resolution) = run.resolving();
    let value = choices::catalog(game, resolution, player, kind, Bitboard::EMPTY)?;
    game.sink.note(Event::ValueChosen { player, value });
    run.remember_chosen(value);
    Ok(Outcome::of(Bitboard::EMPTY, 1)?)
}

impl<L: Layout> Scene<'_, L> {
    /// [`Condition::HasChosenName`](beryl_card::Condition::HasChosenName): whether one of the
    /// objects `names` names has the card name chosen earlier in this resolution (see
    /// [CR 201.2a]): "Two or more objects have the same name if they have at least one name in
    /// common". A milled card is read where it went if that zone is public (see [CR 701.17c]):
    /// "An effect that refers to a milled card can find that card in the zone it moved to from
    /// the library, as long as that zone is a public zone." "Another card" is no card's name.
    ///
    /// [CR 201.2a]: https://yawgatog.com/resources/magic-rules/#R2012a
    /// [CR 701.17c]: https://yawgatog.com/resources/magic-rules/#R70117c
    #[cold]
    #[inline(never)]
    pub(crate) fn has_chosen_name(&self, names: Objects) -> bool {
        let Some(name) = self
            .registers
            .chosen
            .and_then(|value| value.card_name(self.t))
        else {
            return false;
        };
        self.objects(names).any(|slot| {
            self.s.object(slot).zone().is_public() && self.s.copiable(slot).has_name(self.t, name)
        })
    }

    /// The members of `objects` that pass `filter`, which compares names with objects the
    /// resolution names ([`Filter::SameNameAs`]); its other parts are read as
    /// [`Scene::passing`] reads any filter. Out of line: only a game with a card that compares
    /// names comes here.
    #[cold]
    #[inline(never)]
    pub(crate) fn passing_by_name(
        &self,
        objects: Bitboard<L::Slot>,
        filter: Filter,
    ) -> Bitboard<L::Slot> {
        let words = self.words();
        objects.filter(|slot| self.passes_by_name(filter, slot, &words))
    }

    fn passes_by_name(&self, filter: Filter, slot: L::Slot, words: &Words) -> bool {
        match filter {
            Filter::SameNameAs(others) => self.shares_a_name(slot, *others),
            Filter::Not(filter) => !self.passes_by_name(*filter, slot, words),
            Filter::All(filters) => filters.iter().all(|&f| self.passes_by_name(f, slot, words)),
            Filter::AnyOf(filters) => filters.iter().any(|&f| self.passes_by_name(f, slot, words)),
            other @ (Filter::Any
            | Filter::Types(_)
            | Filter::Supertypes(_)
            | Filter::Keywords(_)
            | Filter::SubtypeWord(_)
            | Filter::ColorWords(_)
            | Filter::Colorless
            | Filter::Colored
            | Filter::Whose(_)
            | Filter::Owned(_)
            | Filter::Tapped
            | Filter::AttackedThisTurn
            | Filter::WithCounter(_)
            | Filter::Token
            | Filter::Named(_)
            | Filter::ManaValueAtMost(_)
            | Filter::ManaCostIs(_)
            | Filter::PowerAtMost(_)
            | Filter::ManaValueAtMostX
            | Filter::ManaValueAtMostPower
            | Filter::ManaValueIs(_)
            | Filter::InZone(_)
            | Filter::Attacking
            | Filter::Unblocked) => {
                other.matches_x(self.s, self.t, slot, self.you(), words, u32::from(self.x))
            }
        }
    }

    /// Whether the object in `slot` has a name in common with one of the objects `others`
    /// names (see [CR 201.2a]): "Two or more objects have the same name if they have at least
    /// one name in common, even if one or more of those objects have additional names." Names
    /// are copiable values, so a split card off the stack has both of its halves' and a copy
    /// has the name it copied. A target the effect has already moved is read as it was last
    /// known (see [CR 608.2h]): "if it's no longer in that zone, ... the effect uses the
    /// object's last known information."
    ///
    /// [CR 201.2a]: https://yawgatog.com/resources/magic-rules/#R2012a
    /// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
    fn shares_a_name(&self, slot: L::Slot, others: Objects) -> bool {
        let names = self.s.copiable(slot).names(self.t);
        let shares = |other: Copiable<L>| {
            names
                .into_iter()
                .flatten()
                .any(|name| other.has_name(self.t, name))
        };
        self.objects(others)
            .any(|other| shares(self.s.copiable(other)))
            || self
                .moved(others)
                .filter_map(|known| known.copiable)
                .any(shares)
    }
}
