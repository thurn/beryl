//! Evaluating a [`Filter`], the predicates targets and affected sets are written in
//! (architecture §6.2), against a game state.
//!
//! Implements: CR 102.2

pub use vellum_card::Filter;
use vellum_card::definition::Shape;
use vellum_card::{CardDef, Colors, Face, FaceIx, Keywords, Players, Words};

use crate::bitboard::Bitboard;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::query::zone_characteristics::SoFar;
use crate::state::{Flag, State};
use crate::table::{Capability, GameTable};

/// What a [`Filter`] accepts in a game. Evaluating one is a pass over a candidate set; the
/// hot ones become ANDs over per-slot attribute bitboards as the cards that need them arrive.
///
/// The filter is vocabulary (`vellum_card`), which knows nothing of the state, so its meaning
/// is this trait: bring it into scope to evaluate one.
///
/// A filter is read for the spell or ability it is part of: `you` is its controller, and
/// `words` are the text changes of the object it is printed on ([`State::words_of`]), through
/// which the color words and subtypes it names are read ([`vellum_card::words`]).
pub trait Evaluate {
    /// Whether the object in `slot` passes, evaluated for player `you` through `words`,
    /// where X is 0.
    fn matches<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
        you: Seat,
        words: &Words,
    ) -> bool {
        self.matches_x(s, t, slot, you, words, 0)
    }

    /// Whether the object in `slot` passes, evaluated for player `you` through `words` and
    /// the value `x` of X.
    fn matches_x<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
        you: Seat,
        words: &Words,
        x: u32,
    ) -> bool;

    /// The members of `within` that pass, where X is 0.
    fn select<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        within: Bitboard<L::Slot>,
        you: Seat,
        words: &Words,
    ) -> Bitboard<L::Slot> {
        self.select_x(s, t, within, you, words, 0)
    }

    /// The members of `within` that pass, for the value `x` of X.
    fn select_x<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        within: Bitboard<L::Slot>,
        you: Seat,
        words: &Words,
        x: u32,
    ) -> Bitboard<L::Slot> {
        within.filter(|slot| self.matches_x(s, t, slot, you, words, x))
    }
}

impl Evaluate for Filter {
    fn matches_x<L: Layout>(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
        you: Seat,
        words: &Words,
        x: u32,
    ) -> bool {
        let o = s.object(slot);
        let face = || s.definition(slot).face(t);
        let derived = || o.on_battlefield().then(|| s.derived(slot));
        // A permanent's characteristics are the layers' results. Anything else's are its
        // face's while no effect reaches other zones, and the kernel's reads of them
        // otherwise ([`crate::query::zone_characteristics`]), out of line.
        let elsewhere = || {
            (s.reaches_elsewhere() || t.can(Capability::OtherZoneCharacteristics))
                .then(|| s.elsewhere(t, slot))
        };
        match *self {
            Filter::Any => true,
            Filter::Types(types) => match derived() {
                Some(d) => d.types,
                None => elsewhere().map_or_else(|| face().types, |c| c.types),
            }
            .intersects(types),
            Filter::Supertypes(supertypes) => match derived() {
                Some(d) => d.supertypes,
                None => elsewhere().map_or_else(|| face().supertypes, |c| c.supertypes),
            }
            .intersects(supertypes),
            Filter::SubtypeWord(word) => {
                let subtype = word.read(words);
                match derived() {
                    Some(d) => d.subtypes.contains(t.subtypes(), subtype),
                    None => match elsewhere() {
                        Some(c) => c.subtypes.contains(t.subtypes(), subtype),
                        // The candidate's type line is its own text, read through its own
                        // words.
                        None => face().subtypes.read(&s.words_of(slot)).contains(subtype),
                    },
                }
            }
            Filter::Keywords(keywords) => s.keywords(t, slot).matches(keywords),
            Filter::ColorWords(colors) => match derived() {
                Some(d) => d.colors,
                None => elsewhere().map_or_else(|| face().colors, |c| c.colors),
            }
            .intersects(colors.read(words)),
            // The object's colors after characteristic-defining abilities (see CR 105.2c), so a
            // card with devoid is colorless wherever it is.
            Filter::Colorless => s.colors(t, slot).is_empty(),
            Filter::Colored => !s.colors(t, slot).is_empty(),
            // See CR 108.4a: a card that is no permanent or spell has no controller, and "its
            // owner" is used instead, which is what the query answers ([`State::controller`]).
            // A card in a shared library or graveyard has no owner and is each player's, as
            // for `Owned`. A permanent is in neither, so it is not asked.
            Filter::Whose(players) => match derived() {
                Some(d) => is_for(players, d.controller, you),
                None => {
                    is_for(players, o.base_controller, you)
                        || (s.zones.mask == 0 && owned_by_all(s, slot, players, you))
                }
            },
            // A card in a shared library or graveyard is each player's (the shared-deck
            // format: "Anything referring to 'your' graveyard or library is referencing the
            // shared zone").
            Filter::Owned(players) => {
                o.owner.is_some_and(|owner| is_for(players, owner, you))
                    || (s.zones.mask == 0 && owned_by_all(s, slot, players, you))
            }
            Filter::Tapped => o.flags.has(Flag::Tapped),
            // See CR 508.1k: "Each chosen creature still controlled by the active player
            // becomes an attacking creature." See CR 508.4: creatures put onto the
            // battlefield attacking "remain attacking creatures until they're removed
            // from combat or the combat phase ends".
            // See CR 506.4: a creature removed from combat "stops being an attacking,
            // blocking, blocked, and/or unblocked creature."
            Filter::Attacking => o.is_attacking(),
            Filter::Unblocked => unblocked(s, o),
            Filter::AttackedThisTurn => s.tracked(crate::trackers::Tracker::AttackedThisTurn, slot),
            Filter::EnteredThisTurn => s.tracked(crate::trackers::Tracker::EnteredThisTurn, slot),
            Filter::WithCounter(kind) => !crate::layout::Number::is_zero(s.counters_of(slot, kind)),
            Filter::Token => o.is_token(),
            Filter::Commander => s.is_commander(slot),
            // A face-down permanent's name is the empty string, which no card names.
            Filter::Named(name) => s.definition(slot).name(t) == name,
            Filter::ManaValueAtMost(n) => s.mana_value(t, slot) <= u64::from(n),
            // Its copiable mana cost, which a face with no mana cost lacks (see CR 202.1b).
            Filter::ManaCostIs(costs) => mana_cost_is(s, t, slot, costs),
            // The reader passes the power of the filter's source (or evaluated amount) where it
            // would pass X.
            Filter::ManaValueAtMostX
            | Filter::ManaValueAtMostPower
            | Filter::ManaValueAtMostOf(_) => s.mana_value(t, slot) <= u64::from(x),
            // The reader passes the amount, read for the filter's source, where it would pass X.
            Filter::ManaValueIs(_) => s.mana_value(t, slot) == u64::from(x),
            // Only a resolution names the other object or chooses a name, and its interpreter
            // reads the names itself (`vellum_rules`' `Scene::passing`): here there is no object
            // or name to compare with.
            Filter::SameNameAs(_) | Filter::HasChosenName | Filter::ManaValueGreaterThan(_) => {
                false
            }
            Filter::PowerAtMost(n) => s.power(t, slot) <= L::Pt::from(n),
            Filter::PowerAtLeast(n) => s.power(t, slot) >= L::Pt::from(n),
            Filter::ToughnessAtMost(n) => s.toughness(t, slot) <= L::Pt::from(n),
            Filter::InZone(zone) => o.zone == zone,
            // The filters of a few mechanics are read out of line too, so the common ones'
            // match stays as small as it was.
            Filter::Not(_)
            | Filter::All(_)
            | Filter::AnyOf(_)
            | Filter::PowerLessThanThis
            | Filter::Unpaired
            | Filter::Renowned
            | Filter::RingBearer(_)
            | Filter::FaceDown
            | Filter::Saddled => combined(self, s, t, slot, you, words, x),
        }
    }
}

/// Whether `o` is an unblocked attacking creature (see [CR 509.1h]): "one with no creatures
/// declared as blockers for it becomes an unblocked creature. This remains unchanged until
/// the creature is removed from combat, an effect says that it becomes blocked or unblocked,
/// or the combat phase ends". Before blockers are declared no attacker is either, so only
/// the steps from declare blockers to the end of combat have one.
///
/// [CR 509.1h]: https://yawgatog.com/resources/magic-rules/#R5091h
#[cold]
#[inline(never)]
fn unblocked<L: Layout>(s: &State<L>, o: &crate::object::Object<L>) -> bool {
    use crate::state::TurnStep;
    o.is_attacking()
        && !o.is_blocked()
        && matches!(
            s.turn().step(),
            TurnStep::DeclareBlockers
                | TurnStep::FirstStrikeDamage
                | TurnStep::CombatDamage
                | TurnStep::EndOfCombat
        )
}

/// [`Evaluate::matches_x`] for a filter made of other filters. Out of line: a loop that calls
/// back into `matches_x` keeps its operands in saved registers, and inlined there it made
/// every call save them, even for the single test most filters are.
#[inline(never)]
fn combined<L: Layout>(
    filter: &Filter,
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    you: Seat,
    words: &Words,
    x: u32,
) -> bool {
    match *filter {
        Filter::Not(f) => !f.matches_x(s, t, slot, you, words, x),
        Filter::All(fs) => fs.iter().all(|f| f.matches_x(s, t, slot, you, words, x)),
        Filter::AnyOf(fs) => fs.iter().any(|f| f.matches_x(s, t, slot, you, words, x)),
        // The reader passes the power of the filter's source where it would pass X, as for
        // `ManaValueAtMostPower`.
        Filter::PowerLessThanThis => crate::layout::Number::to_i64(s.power(t, slot)) < i64::from(x),
        // See CR 702.112b: "Only permanents can be or become renowned." The mark ends with its
        // permanent, so a card elsewhere has none.
        Filter::Renowned => s.marks(slot).contains(crate::memos::ObjectMarks::RENOWNED),
        // See CR 702.95e: a creature that is no longer paired is unpaired, and a card off the
        // battlefield is never paired.
        Filter::Unpaired => s.paired_with(slot).is_none(),
        // See CR 701.54e: "is on the battlefield under your control and has the Ring-bearer
        // designation." The designation is a player's, so only its own player's control counts.
        Filter::RingBearer(players) => {
            s.object(slot).zone == vellum_card::Zone::Battlefield && {
                let controller = s.controller(slot);
                is_for(players, controller, you) && s.ring_bearer(controller) == Some(slot)
            }
        }
        Filter::FaceDown => s.object(slot).on_battlefield() && s.object(slot).face().is_face_down(),
        // See CR 702.171b: "Once a permanent has become saddled, it stays saddled until the end
        // of the turn or it leaves the battlefield." The mark ends with its permanent.
        Filter::Saddled => s.marks(slot).contains(crate::memos::ObjectMarks::SADDLED),
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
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
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::InZone(_) => filter.matches_x(s, t, slot, you, words, x),
    }
}

/// Whether the object in `slot`, which is not a permanent, passes `filter` read for `you`
/// through `words`, its characteristics being `so_far`: what the effects that reach other
/// zones applied before the one whose filter this is made of it ([`crate::query::zone_characteristics`]). A
/// filter that reads a characteristic an earlier effect changed sees the change, as the
/// layers find a static ability's set against the layers before it (see CR 613.1). Out of line,
/// apart from [`Evaluate::matches_x`]: only a game with such an effect comes here.
#[cold]
#[inline(never)]
pub(crate) fn passes_so_far<L: Layout>(
    filter: &Filter,
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    you: Seat,
    words: &Words,
    so_far: &SoFar,
) -> bool {
    let passes = |f: &Filter| passes_so_far(f, s, t, slot, you, words, so_far);
    match *filter {
        Filter::Types(types) => so_far.types.intersects(types),
        Filter::Supertypes(supertypes) => so_far.supertypes.intersects(supertypes),
        Filter::SubtypeWord(word) => so_far.subtypes.contains(t.subtypes(), word.read(words)),
        Filter::ColorWords(colors) => so_far.colors.intersects(colors.read(words)),
        Filter::Colorless => so_far.colors.is_empty(),
        Filter::Colored => !so_far.colors.is_empty(),
        Filter::Not(f) => !passes(f),
        Filter::All(fs) => fs.iter().all(passes),
        Filter::AnyOf(fs) => fs.iter().any(passes),
        // The rest read no characteristic an effect here changes.
        Filter::Any
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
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
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::InZone(_) => filter.matches(s, t, slot, you, words),
    }
}

/// Whether the object in `slot` has a mana cost and it is one of `costs`
/// ([`Filter::ManaCostIs`]): its copiable one, so a copy has the cost of what it copies and a
/// face-down permanent, which has no mana cost (see CR 708.2a), has none of them, nor has a
/// copy made "except it has no mana cost". Out of line: few cards ask it, and it stays out of
/// the match every filter test runs.
#[inline(never)]
pub fn mana_cost_is<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    costs: &[vellum_card::ManaCost],
) -> bool {
    let face = s.definition(slot).face(t);
    face.has_mana_cost
        && costs.contains(&face.cost)
        && !(s.object(slot).flags.has(Flag::Copy) && copy_lacks_mana_cost(s, t, slot))
}

/// Whether the copy in `slot` was made "except it has no mana cost"
/// ([`crate::query::Copiable::lacks_mana_cost`]). Out of line, so that a mana cost filter pays one
/// flag test for it.
#[cold]
#[inline(never)]
fn copy_lacks_mana_cost<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.copiable(slot).lacks_mana_cost(t)
}

/// Tests a card that a wish could bring in. No zone effects or status apply here
/// (see [CR 400.11c]). A split card has the combined printed characteristics of both
/// halves (see [CR 709.4]), while a double-faced card has its front face (see [CR 712.6a]).
///
/// [CR 400.11c]: https://yawgatog.com/resources/magic-rules/#R40011c
/// [CR 709.4]: https://yawgatog.com/resources/magic-rules/#R7094
/// [CR 712.6a]: https://yawgatog.com/resources/magic-rules/#R7126a
pub fn matches_outside(filter: &Filter, card: &CardDef, owner: Seat, words: &Words, x: u8) -> bool {
    let back = matches!(card.shape, Shape::Split { .. }).then(|| card.face(FaceIx::BACK));
    matches_printed(filter, card.front(), back, owner, words, u32::from(x), 0)
}

/// Tests the face of a card that a player would cast, with `x_paid` as the value of X in its
/// mana cost, as a permission to cast "a spell with mana value 2 or less" reads it. Only the
/// printed characteristics of that face count: no effect or status applies.
pub fn matches_cast_face(
    filter: &Filter,
    face: &Face,
    owner: Seat,
    words: &Words,
    x_paid: u8,
) -> bool {
    matches_printed(filter, face, None, owner, words, 0, x_paid)
}

/// Tests printed characteristics: of `front`, joined with those of `back` where both halves
/// of a split card count. `x` is the value a filter's X reads, and `x_paid` the value of X in
/// the mana cost.
fn matches_printed(
    filter: &Filter,
    front: &Face,
    back: Option<&Face>,
    owner: Seat,
    words: &Words,
    x: u32,
    x_paid: u8,
) -> bool {
    let mana_value = || {
        front
            .cost
            .total(u64::from(x_paid))
            .saturating_add(back.map_or(0, |f| f.cost.total(0)))
    };
    let passes =
        |subfilter: &Filter| matches_printed(subfilter, front, back, owner, words, x, x_paid);
    match *filter {
        Filter::Any => true,
        Filter::Types(types) => {
            front.types.intersects(types) || back.is_some_and(|f| f.types.intersects(types))
        }
        Filter::Supertypes(types) => {
            front.supertypes.intersects(types)
                || back.is_some_and(|f| f.supertypes.intersects(types))
        }
        Filter::SubtypeWord(word) => {
            let subtype = word.read(words);
            front.subtypes.read(&Words::NONE).contains(subtype)
                || back.is_some_and(|f| f.subtypes.read(&Words::NONE).contains(subtype))
        }
        Filter::Keywords(keywords) => front
            .keywords
            .union(back.map_or(Keywords::NONE, |f| f.keywords))
            .matches(keywords),
        Filter::ColorWords(colors) => {
            let colors = colors.read(words);
            let combined = front.colors.union(back.map_or(Colors::NONE, |f| f.colors));
            let keywords = front
                .keywords
                .union(back.map_or(Keywords::NONE, |f| f.keywords));
            keywords.define_colors(combined).intersects(colors)
        }
        Filter::Colorless | Filter::Colored => {
            let combined = front.colors.union(back.map_or(Colors::NONE, |f| f.colors));
            let keywords = front
                .keywords
                .union(back.map_or(Keywords::NONE, |f| f.keywords));
            keywords.define_colors(combined).is_empty() == matches!(filter, Filter::Colorless)
        }
        Filter::Whose(players) | Filter::Owned(players) => is_for(players, owner, owner),
        Filter::ManaValueAtMost(n) => mana_value() <= u64::from(n),
        // A split card's mana cost is its two halves' together (see CR 709.4b), which is never
        // one cost of a list such as {0} and {1}, so only a card of one face is compared.
        Filter::ManaCostIs(costs) => {
            back.is_none() && front.has_mana_cost && costs.contains(&front.cost)
        }
        Filter::ManaValueAtMostX | Filter::ManaValueAtMostPower | Filter::ManaValueAtMostOf(_) => {
            mana_value() <= u64::from(x)
        }
        Filter::ManaValueIs(_) => mana_value() == u64::from(x),
        Filter::PowerAtMost(n) => front.power.unwrap_or(0) <= n,
        Filter::PowerLessThanThis => i64::from(front.power.unwrap_or(0)) < i64::from(x),
        Filter::PowerAtLeast(n) => front.power.unwrap_or(0) >= n,
        Filter::ToughnessAtMost(n) => front.toughness.unwrap_or(0) <= n,
        Filter::Named(name) => front.name == name || back.is_some_and(|f| f.name == name),
        Filter::Not(f) => !passes(f),
        Filter::All(fs) => fs.iter().all(passes),
        Filter::AnyOf(fs) => fs.iter().any(passes),
        Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueGreaterThan(_)
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::InZone(_) => false,
    }
}

/// Whether the engine reads `players` where no spell or ability is resolving: in a filter, a
/// trigger or a rule a static ability changes. It reads "you", "each opponent" and "each
/// player", which a player and the reader's controller settle. The rest need a resolution
/// (a target, "that player") or an object to ask (its controller, its owner), and are read by
/// the interpreter alone; a game's card table is built only from cards that say none of them
/// here ([`crate::table::TableError::Players`], [`crate::listener::Unmatched::Whose`]).
#[inline]
pub const fn reads(players: &Players) -> bool {
    matches!(
        players,
        Players::You | Players::EachOpponent | Players::EachPlayer
    )
}

/// Whether `players` owns the object in `slot` in a game whose players share a library and a
/// graveyard: a card there is each player's. Out of line, so the per-player tests of
/// [`Filter::Owned`] and [`Filter::Whose`] stay as small as they were.
#[cold]
#[inline(never)]
fn owned_by_all<L: Layout>(s: &State<L>, slot: L::Slot, players: &Players, you: Seat) -> bool {
    crate::state::is_shared(s.object(slot).zone) && s.seated().any(|p| is_for(players, p, you))
}

/// Whether `player` is one of the players `players` names, read for `you`. Every reading of
/// a [`Players`] outside a resolution comes here: the controller or owner of an object
/// ([`Filter::Whose`]), a player a target may choose, the player of a trigger's event and a
/// player a rule is changed for.
///
/// # Panics
///
/// For players [`reads`] refuses, which nothing in a game's table says here.
#[inline]
pub fn is_for(players: &Players, player: Seat, you: Seat) -> bool {
    match players {
        // See CR 109.5: "The words 'you' and 'your' on an object refer to the object's
        // controller".
        Players::You => player == you,
        Players::EachOpponent => is_an_opponent(player, you),
        // See CR 102.1: "A player is one of the people in the game."
        Players::EachPlayer => true,
        Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::GiftRecipient
        | Players::SubgameNonwinners
        | Players::EachOther(_) => {
            unreachable!("the card table refuses these players outside a resolution")
        }
    }
}

/// Whether every filter of a card names only players the engine reads there ([`reads`]):
/// the filters of its targets, triggers, conditions and effect data, at any depth.
pub(crate) fn reads_players_of(def: &CardDef) -> bool {
    let mut read = true;
    let mut bound_casting_player = false;
    def.filters(&mut |filter| {
        // The walk visits this comparison before its amount. The supported land count
        // contains one controller filter, which the casting rule reads for the caster.
        if let Filter::ManaValueGreaterThan(amount) = filter {
            bound_casting_player = amount.counts_casters_lands();
        } else if let Filter::Whose(players) = filter {
            read &= std::mem::take(&mut bound_casting_player) || reads(players);
        }
    });
    read
}

/// How many [`Filter::ManaValueIs`] terms appear directly in `filter`'s boolean structure,
/// without descending into an amount or object expression inside it.
fn direct_mana_value_is(filter: &Filter) -> usize {
    match filter {
        Filter::ManaValueIs(_) => 1,
        Filter::Not(inner) => direct_mana_value_is(inner),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().map(direct_mana_value_is).sum()
        }
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::HasChosenName
        | Filter::Named(_)
        | Filter::SameNameAs(_)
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
        | Filter::ManaValueAtMostOf(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::InZone(_) => 0,
    }
}

/// Whether every [`Filter::ManaValueIs`] on `def` appears as a single direct term of a cast
/// trigger's subject filter. Only the cast-trigger matcher evaluates its amount; everywhere
/// else [`Evaluate::matches_x`] would silently compare against `x` (usually 0).
pub(crate) fn reads_mana_value_of(def: &CardDef) -> bool {
    let mut total = 0usize;
    def.filters(&mut |filter| {
        if matches!(filter, Filter::ManaValueIs(_)) {
            total += 1;
        }
    });
    if total == 0 {
        return true;
    }
    let mut allowed = 0usize;
    for face in def.faces {
        for ability in face.abilities.iter().chain(face.grants) {
            let Some(trigger) = ability.trigger() else {
                continue;
            };
            if !matches!(
                trigger.event,
                vellum_card::TriggerEvent::Casts | vellum_card::TriggerEvent::CastsFrom(_)
            ) {
                continue;
            }
            if let vellum_card::Subject::A(filter) | vellum_card::Subject::Another(filter) =
                trigger.subject
            {
                let count = direct_mana_value_is(&filter);
                if count > 1 {
                    return false;
                }
                allowed += count;
            }
        }
    }
    allowed == total
}

/// [`Players::EachOpponent`]: whether `player` is one of `you`'s opponents ([CR 102.2]): "In a
/// two-player game, a player's opponent is the other player."
///
/// The one place that entry is read, and [`crate::State::opponents_of`] is the set it tests. With
/// more players and no teams every other player is an opponent, as written here. Between teams,
/// "the player's opponents are all players not on their team" (see [CR 102.3]): this function changes
/// then, and no card does.
///
/// [CR 102.2]: https://yawgatog.com/resources/magic-rules/#R1022
/// [CR 102.3]: https://yawgatog.com/resources/magic-rules/#R1023
#[inline]
pub fn is_an_opponent(player: Seat, you: Seat) -> bool {
    player != you
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_is_among_the_players_named_for_you() {
        let (you, other) = (Seat::P0, Seat::P1);
        assert!(is_for(&Players::You, you, you));
        assert!(!is_for(&Players::You, other, you));
        assert!(is_for(&Players::EachOpponent, other, you));
        assert!(!is_for(&Players::EachOpponent, you, you));
        assert!(is_for(&Players::EachPlayer, you, you));
        assert!(is_for(&Players::EachPlayer, other, you));
    }
}
