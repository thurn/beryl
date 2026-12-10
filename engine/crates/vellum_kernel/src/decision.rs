//! Decisions and their answers (architecture §3, §7.1, decision D6), and how a game ends
//! (§12.2).
//!
//! Implements: none. Defines the records for questions, answers and game outcomes.

mod collapse;

pub use collapse::{collapse, collapse_in_order, interchangeable};

use crate::bitboard::{Bitboard, Slots};
use crate::chosen::ANOTHER;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Number, Queue, Small};
use crate::observation::Observation;
use crate::reference::Permanent;
use crate::state::{StackEntry, State};
use vellum_card::{Castings, FaceIx, FilterIx, ManaColor, ObjectAbility, Prompt, Subtype};

// The kinds are vocabulary: a scenario names the kind of question it answers, and a card's
// scenarios compile against `vellum_card` alone.
pub use vellum_card::DecisionKind;

/// What `next` returns: a decision to make, or the end of the game. A decision is a flat
/// value with its candidates inline, so it can live in the state and be copied with it.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step<L: Layout = Small> {
    Decide(Decision<L>),
    Over(Outcome),
}

impl Copy for Step<Small> {}

/// An answer to a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Index(u16),
    Number(u64),
}

impl std::hash::Hash for Choice {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        // Existing rollout corpora pin hashes of indexed answers.
        match self {
            Self::Index(index) => index.hash(h),
            Self::Number(number) => (u16::MAX, number).hash(h),
        }
    }
}

// Keep the constructor for the common indexed answer.
#[allow(non_snake_case)]
pub const fn Choice(index: u16) -> Choice {
    Choice::Index(index)
}

impl Choice {
    /// The index of an enumerated answer.
    pub fn index(self) -> u16 {
        match self {
            Self::Index(index) => index,
            Self::Number(_) => panic!("a numeric answer has no candidate index"),
        }
    }
}

/// One factored single pick for one player.
///
/// A decision has two players: the one it belongs to, whose choice the rules or a card ask
/// for, and the one who answers it. They differ only while one player controls another
/// (see [CR 724.5]): "While controlling another player, a player makes all choices and decisions
/// the controlled player is allowed to make or is told to make by the rules or by any
/// objects."
///
/// [CR 724.5]: https://yawgatog.com/resources/magic-rules/#R7245
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision<L: Layout = Small> {
    /// The player the decision belongs to: whose resources it spends, whose turn's choice it
    /// is, what a card's "you" or "that player" means for it.
    pub player: Seat,
    /// The player who answers it: `player` itself, or the player controlling `player` this
    /// turn ([`State::decider`]). Every agent and the session are asked for this player.
    pub decider: Seat,
    pub kind: DecisionKind,
    pub candidates: Candidates<L>,
    /// The prompt this pick belongs to, said once where the rules or a card's code asks it,
    /// so that consumers (the UI, agents) need not recover it from the card asking: what the
    /// question is for, how the player answers it and which part of that this pick is. The
    /// kind says the form of this one answer.
    pub prompt: Prompt,
    /// The objects the prompt is about beyond this pick's candidates, which [`Prompt`], having
    /// no slots, cannot hold. What they are is fixed by the prompt's shape and part
    /// ([`vellum_card::prompt`], "The object set").
    pub about: Bitboard<L::Slot>,
    /// Which filter of the resolving spell or ability the candidates passed, where the
    /// prompt takes cards a filter describes (a search, a look, a card put from a hand), so
    /// that the prompt can name them as the card does: "Search for an artifact card with
    /// mana value 1 or less." `None` where no filter narrower than "a card" chose them.
    pub filter: Option<FilterIx>,
}

impl Copy for Decision<Small> {}

/// Every field, but the decider only where it is not the player: a decision its own player
/// answers hashes as it did before decisions had a decider, so the states the benchmark
/// corpora pin by their hashes still hash the same. The filter is left out for the same
/// reason: it names a part of the resolving spell or ability, which the state already holds.
impl<L: Layout> std::hash::Hash for Decision<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        let Decision {
            player,
            decider,
            kind,
            candidates,
            prompt,
            about,
            filter: _,
        } = self;
        player.hash(h);
        if decider != player {
            decider.hash(h);
        }
        (kind, candidates, prompt, about).hash(h);
    }
}

/// The most options a [`Small`] decision holds ([`Candidates::Options`]); a decision with more
/// is built in the [`Large`](crate::layout::Large) layout.
///
/// Why 63 and not 64: a decision is copied with the state and moved on every engine step, so
/// its size is paid on every step. Its fields outside the candidates (the object set, the
/// prompt, the player, the decider, the kind and the filter) take 51 bytes. With 64 options of
/// 4 bytes the candidates are 264 bytes: the 256 of the options, the list's length and the
/// enum's tag, padded to the 8-byte alignment of their object set. That makes 315 bytes,
/// padded to 320.
/// With 63 the candidates are 256 and the decision 312, as it was before decisions named the
/// player who answers them.
pub const OPTIONS: usize = 63;

// A decision is copied with the state: the prompt and its object set take the bytes the
// question each card once had its own variant for took, and no more.
const _: () = assert!(size_of::<Decision<Small>>() == 312);

impl<L: Layout> Decision<L> {
    /// A pick of `prompt` among the objects `candidates`.
    pub fn objects(
        player: Seat,
        kind: DecisionKind,
        candidates: Bitboard<L::Slot>,
        prompt: Prompt,
    ) -> Decision<L> {
        Decision {
            player,
            decider: player,
            kind,
            candidates: Candidates::Objects(candidates),
            prompt,
            about: Bitboard::EMPTY,
            filter: None,
        }
    }

    /// A pick of `prompt` among the options `list`.
    pub fn options(
        player: Seat,
        kind: DecisionKind,
        list: L::Queue<Opt<L>, OPTIONS>,
        prompt: Prompt,
    ) -> Decision<L> {
        Decision {
            player,
            decider: player,
            kind,
            candidates: Candidates::Options(list),
            prompt,
            about: Bitboard::EMPTY,
            filter: None,
        }
    }

    /// Any whole number from zero through `max`, inclusive.
    pub fn number_range(player: Seat, prompt: Prompt, max: L::Count) -> Decision<L> {
        Decision {
            player,
            decider: player,
            kind: DecisionKind::Mode,
            candidates: Candidates::NumberRange(max),
            prompt,
            about: Bitboard::EMPTY,
            filter: None,
        }
    }

    /// A catalog page whose last choice opens another page.
    pub fn catalog_page(player: Seat, prompt: Prompt, page: CatalogPage) -> Decision<L> {
        Decision {
            player,
            decider: player,
            kind: DecisionKind::ChooseObject,
            candidates: Candidates::Catalog(page),
            prompt,
            about: Bitboard::EMPTY,
            filter: None,
        }
    }

    /// The objects this decision offers, in the order a [`Choice`] counts them. Empty for
    /// option candidates.
    ///
    /// A set of objects built outside the kernel cannot be walked in slot order:
    ///
    /// ```compile_fail,E0624
    /// use vellum_kernel::{Bitboard, Candidates, Small};
    ///
    /// let set: Bitboard<<Small as vellum_kernel::Layout>::Slot> = Bitboard::EMPTY;
    /// let _ = Candidates::<Small>::Objects(set).objects();
    /// ```
    #[inline]
    pub fn object_candidates(&self) -> Slots<L::Slot> {
        self.candidates.objects()
    }

    /// This pick, of a prompt about the objects `about` ([`Decision::about`]).
    #[must_use]
    pub fn about(mut self, about: Bitboard<L::Slot>) -> Decision<L> {
        self.about = about;
        self
    }

    /// This decision, its candidates described by the filter at `filter` of the resolving
    /// spell or ability ([`Decision::filter`]).
    #[must_use]
    pub fn described_by(mut self, filter: Option<FilterIx>) -> Decision<L> {
        self.filter = filter;
        self
    }

    /// Whether this answer selects an offered candidate or a value in the numeric range.
    pub fn accepts(&self, choice: Choice) -> bool {
        match choice {
            Choice::Index(i) => usize::from(i) < self.len(),
            Choice::Number(_) => self.candidates.option(choice).is_some(),
        }
    }

    pub fn len(&self) -> usize {
        self.candidates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.candidates.len() == 0
    }
}

/// The candidates of a decision. A `Choice(i)` names the `i`th object in ascending slot order,
/// or the `i`th option.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Candidates<L: Layout = Small> {
    Objects(Bitboard<L::Slot>),
    Options(L::Queue<Opt<L>, OPTIONS>),
    /// A page of numeric choices with more values after it.
    Catalog(CatalogPage),
    /// A contiguous numeric range with zero as the default indexed answer.
    NumberRange(L::Count),
}

impl Copy for Candidates<Small> {}

impl<L: Layout> Candidates<L> {
    /// Appends the options for each object in the order a recorded [`Choice`] expects.
    /// The callback may append several options for one object, such as its casting modes.
    #[inline]
    pub fn extend_options(
        out: &mut L::Queue<Opt<L>, OPTIONS>,
        objects: Bitboard<L::Slot>,
        add: impl Fn(&mut L::Queue<Opt<L>, OPTIONS>, L::Slot) -> Result<(), Full>,
    ) -> Result<(), Full> {
        objects.try_for_each(|slot| add(out, slot))
    }

    pub fn len(&self) -> usize {
        match self {
            Candidates::Objects(b) => {
                usize::try_from(b.count()).expect("a bit count fits in usize")
            }
            Candidates::Options(o) => o.len(),
            Candidates::Catalog(_) => OPTIONS,
            Candidates::NumberRange(_) => 2,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The objects offered, in the order a [`Choice`] counts them. Empty for option candidates.
    /// Only the kernel calls this: outside it, [`Decision::object_candidates`] reads the
    /// objects of a decision that was asked, never of a set the caller built, so slot order
    /// cannot reach an event, a save or a tie-break through a hand-built value.
    #[inline]
    pub(crate) fn objects(&self) -> Slots<L::Slot> {
        match self {
            Candidates::Objects(b) => b.iter(),
            Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
                Bitboard::EMPTY.iter()
            }
        }
    }

    /// The object a choice names, for object candidates.
    pub fn object(&self, c: Choice) -> Option<L::Slot> {
        let Choice::Index(i) = c else { return None };
        match self {
            Candidates::Objects(b) => b.nth(usize::from(i)),
            Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => None,
        }
    }

    /// The option a choice names, for option candidates.
    pub fn option(&self, c: Choice) -> Option<Opt<L>> {
        if let Candidates::NumberRange(max) = self {
            let number = match c {
                Choice::Number(n) => L::Count::try_from_u64(n)?,
                Choice::Index(0) => L::Count::ZERO,
                Choice::Index(1) => *max,
                Choice::Index(_) => return None,
            };
            return (number <= *max).then_some(Opt::Number(number));
        }
        let Choice::Index(i) = c else { return None };
        match self {
            Candidates::Objects(_) | Candidates::NumberRange(_) => None,
            Candidates::Options(o) => o.as_slice().get(usize::from(i)).copied(),
            Candidates::Catalog(page) => page
                .numbers()
                .nth(usize::from(i))
                .map(|n| Opt::Number(L::Count::from(n))),
        }
    }

    /// The options in choice order. Empty for a decision among objects.
    pub fn options(&self) -> impl Iterator<Item = Opt<L>> + '_ {
        let listed = match self {
            Candidates::Options(options) => options.as_slice(),
            Candidates::Objects(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => &[],
        };
        let catalog = match self {
            Candidates::Catalog(page) => {
                Some(page.numbers().map(|n| Opt::Number(L::Count::from(n))))
            }
            Candidates::Objects(_) | Candidates::Options(_) | Candidates::NumberRange(_) => None,
        };
        let bounds = match self {
            Candidates::NumberRange(max) => Some([Opt::Number(L::Count::ZERO), Opt::Number(*max)]),
            Candidates::Objects(_) | Candidates::Options(_) | Candidates::Catalog(_) => None,
        };
        listed
            .iter()
            .copied()
            .chain(catalog.into_iter().flatten())
            .chain(bounds.into_iter().flatten())
    }
}

/// A full page of a catalog with more values after it. All values are numbers, so the
/// offered values and a set of all later ones fit in the space of a list of general options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CatalogPage {
    offered: [u8; OPTIONS - 1],
    later: [u64; 4],
}

impl CatalogPage {
    pub fn new(offered: [u8; OPTIONS - 1], later: impl Iterator<Item = u8>) -> Self {
        let mut words = [0; 4];
        for n in later.map(usize::from) {
            words[n / 64] |= 1 << (n % 64);
        }
        Self {
            offered,
            later: words,
        }
    }

    /// The options in choice order. The last opens the next page.
    pub fn numbers(&self) -> impl Iterator<Item = u8> + '_ {
        self.offered.iter().copied().chain(std::iter::once(ANOTHER))
    }

    /// Whether the catalog offers this number on any later page.
    pub fn offers_later(&self, number: u8) -> bool {
        let n = usize::from(number);
        self.later[n / 64] & (1 << (n % 64)) != 0
    }
}

/// One option of a decision whose candidates are not simply objects.
///
/// An option names an object by its bare slot, not by an
/// [`ObjectRef`](crate::state::ObjectRef) or a typed reference: a decision is answered in the
/// state that offered it, where the slot names the object it named as it was offered. A
/// reference holds an incarnation too, which would make an option at least six bytes where it
/// is four, paid in each of a [`Small`] decision's [`OPTIONS`] places on every engine step. The
/// slots of [`Candidates::Objects`], [`Decision::about`] and an open question
/// ([`crate::state::Pending`]) are bare for the same reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Opt<L: Layout = Small> {
    /// Pass priority.
    #[default]
    Pass,
    /// Play the land card in this slot.
    PlayLand(L::Slot),
    /// Take the first turn.
    Play,
    /// Let the other player take the first turn.
    Draw,
    Keep,
    Mulligan,
    /// The waiting trigger at this index.
    Trigger(L::Index),
    Yes,
    No,
    /// Finish a declaration or a division.
    Done,
    /// Declare the creature in this slot as an attacker.
    Attack {
        slot: L::Slot,
        /// None attacks alone; the attacker's own slot starts a band.
        band: Option<L::Slot>,
    },
    /// Declare as attackers, alone and attacking the defending player, the creature in this
    /// slot and every other eligible attacker interchangeable with it (§7.2), in battlefield
    /// order: the same as declaring each with [`Opt::Attack`]. Offered only to a seat with
    /// [`crate::profile::Profile::group_picks`], and only where those single picks would ask
    /// nothing in between.
    AttackAll(L::Slot),
    /// Attack the planeswalker in this slot, or, for `None`, the defending player.
    Defender(Option<L::Slot>),
    /// Declare the creature in this slot as a blocker.
    Block(L::Slot),
    /// Assign lethal combat damage to the creature in this slot.
    Lethal(L::Slot),
    /// Cast the card in `slot` with face `face` up, paying the casting options `costs`.
    Cast {
        slot: L::Slot,
        face: FaceIx,
        costs: Castings,
    },
    /// Activate an ability of the object in `slot`.
    Activate {
        slot: L::Slot,
        ability: ObjectAbility,
    },
    /// Tap the mana source in `slot` for one mana of `color`.
    Mana {
        slot: L::Slot,
        color: ManaColor,
    },
    /// Spend floating mana of `color`.
    Pool(ManaColor),
    /// A number: X, or how many targets.
    Number(L::Count),
    /// The `i`th payment plan.
    Plan(L::Index),
    /// A player, as a target.
    Player(Seat),
    /// The activated or triggered ability at this place on the stack, counted from the
    /// bottom, as a target.
    Ability(L::Index),
    /// The object in this slot, among options that also offer [`Opt::Done`].
    Object(L::Slot),
    /// Turn the face-down permanent in this slot face up, a special action (see CR 116.2b).
    TurnFaceUp(L::Slot),
    /// Pay {3} and put the player's revealed companion from outside the game into their hand,
    /// a special action (see CR 116.2g).
    Companion,
    /// Reveal the opening hand and redraw without counting a mulligan
    /// (`Mulligan::LondonWithFreeRedraw`).
    FreeMulligan,
    /// Tap this creature to pay a hybrid symbol. The pair is a mask of its two colors.
    ConvokeHybrid {
        slot: L::Slot,
        pair: u8,
    },
    /// Attack this defending player, in a game with more than one (see CR 802.3). A game with
    /// one defending player offers [`Opt::Defender`]`(None)` instead, so its decisions stay as
    /// they were before games seated more than two.
    AttackPlayer(Seat),
}

const _: () = assert!(size_of::<Opt<Small>>() == 4);

impl<L: Layout> Opt<L> {
    /// Declares an attacker without joining a band.
    pub const fn attack(slot: L::Slot) -> Self {
        Opt::Attack { slot, band: None }
    }

    /// The object this option names, if it names one: the card to play, cast, activate or
    /// turn face up, a creature to attack or block with, a blocker, a mana source, a
    /// planeswalker to attack, an object chosen, or a waiting trigger's or a targeted
    /// ability's source.
    pub fn object_named(self, s: &State<L>) -> Option<L::Slot> {
        match self {
            Opt::PlayLand(slot)
            | Opt::Attack { slot, .. }
            | Opt::AttackAll(slot)
            | Opt::Block(slot)
            | Opt::Lethal(slot)
            | Opt::Cast { slot, .. }
            | Opt::Activate { slot, .. }
            | Opt::Mana { slot, .. }
            | Opt::ConvokeHybrid { slot, .. }
            | Opt::Object(slot)
            | Opt::TurnFaceUp(slot) => Some(slot),
            Opt::Defender(slot) => slot,
            Opt::Trigger(i) => s
                .triggers()
                .get(Into::<usize>::into(i))
                .and_then(|tr| tr.of.source)
                .map(|r| r.slot),
            Opt::Ability(place) => s
                .stack()
                .get(Into::<usize>::into(place))
                .and_then(StackEntry::source)
                .map(|r| r.slot),
            Opt::Pass
            | Opt::Play
            | Opt::Draw
            | Opt::Keep
            | Opt::Mulligan
            | Opt::FreeMulligan
            | Opt::Yes
            | Opt::No
            | Opt::Done
            | Opt::Pool(_)
            | Opt::Number(_)
            | Opt::Plan(_)
            | Opt::Player(_)
            | Opt::AttackPlayer(_)
            | Opt::Companion => None,
        }
    }
}

/// How a game ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    Win(Seat),
    /// A rules draw (see [CR 104.4a](https://yawgatog.com/resources/magic-rules/#R1044a)): "If all
    /// the players remaining in a game lose simultaneously, the game is a draw."
    Draw,
    /// The engine gave up: a budget or capacity ran out. Never a rules outcome.
    Stalled(StallReason),
}

/// Why a player can't cast a card from their hand or play it as a land at priority now
/// (`vellum_engine::refusal`): the first rule its most nearly legal way of playing it breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal<L: Layout = Small> {
    /// Only at sorcery speed, which it is not: an opponent's permanent `by` limits the player
    /// to casting spells at sorcery speed, if the card could be cast now without it.
    Timing { by: Option<Permanent<L>> },
    /// A land, and the player has played their land this turn.
    LandPlayed,
    /// Its mana cost can't be paid.
    Mana,
    /// Another of its costs, such as cards to exile, can't be paid.
    Cost,
    /// A target it requires can't be chosen.
    Target,
    /// The creature is tapped, so it can't attack.
    Tapped,
    /// The creature has summoning sickness without haste, so it can't attack.
    SummoningSickness,
    /// A rule forbids the creature from attacking.
    CantAttack,
    /// A rule forbids the creature from attacking unless the defending player controls a
    /// permanent with this subtype (after text-changing effects).
    DefenderNeeds(Subtype),
}

/// Which budget or capacity a stalled game exhausted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StallReason {
    DecisionsPerTurn,
    Turns,
    StateBasedIterations,
    /// A fixed-capacity queue or zone was full.
    Capacity,
}

/// Where a card body's mid-resolution choices come from (§3, §7.3).
///
/// An inline source, the rollout policy, answers every question as it is asked, so a body
/// runs once on the committed state and never pauses. Any other source pauses: the body runs
/// on a scratch copy, and a question the choice record cannot answer becomes the next
/// decision.
pub trait Answers<L: Layout = Small> {
    /// Whether this source answers every question inline.
    fn inline(&self) -> bool {
        false
    }

    /// Answers `d`, observed by `d.decider`. Asked only of an inline source, which must
    /// answer.
    fn answer(&mut self, obs: Observation<'_, L>, d: &Decision<L>) -> Option<Choice>;

    /// Answers `d` with the public ability that asks it. The interpreter holds that ability
    /// after removing the resolving entry from the stack. Used for choices whose payoff is
    /// described by the ability's instructions.
    fn answer_for_ability(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        _ability: &'static vellum_card::Ability,
    ) -> Option<Choice> {
        self.answer(obs, d)
    }
}

/// The answer source for tree nodes and the UI: the engine answers from the choice record in
/// the state, and pauses when it runs out.
pub struct Replay;

impl<L: Layout> Answers<L> for Replay {
    fn answer(&mut self, _obs: Observation<'_, L>, _d: &Decision<L>) -> Option<Choice> {
        None
    }
}
