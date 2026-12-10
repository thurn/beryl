//! The scenario value types: what a card file writes to test itself (architecture §17.1).
//!
//! A [`Scenario`] is a value: a [`Setup`] (where each card is, life, the turn and step), then
//! [`Action`]s, each a scripted decision or an [`Assertion`]. Card files declare them as
//! constants with the `const` builder below.
//!
//! This crate depends on the vocabulary (`vellum_card`) and nothing else, so a rules or kernel
//! edit rebuilds no card crate, even with its scenarios compiled in. The runner that plays a
//! scenario through the engine and the JSON dump the oracle exporters read are
//! `vellum_scenario`'s, which re-exports every type here; it serializes them from outside, so
//! no serializer is a dependency of a card crate either.
//!
//! The actions and assertions are the ones the engine's mechanics support so far.

use vellum_card::{
    Colors, CounterKind, DecisionKind, FaceIx, Keywords, ManaColor, PlayerDesignation, Seat,
    Subtype, Subtypes, TurnStep, Types, Zone,
};

mod action;
mod player;

pub use action::{Action, Pick};
pub use player::{ME, Player, Resolve, THEM, advance_to, ends_in_draw, stack, wins};

/// Everything a card file's scenarios module uses: `use vellum_scenario_types::prelude::*;`.
pub mod prelude {
    pub use crate::{
        Action, Assertion, Counters, ME, P0, P1, Permanent, Pick, Player, Resolve, Scenario,
        SnapshotRef, THEM, advance_to, ends_in_draw, stack, wins,
    };
    pub use vellum_card::{CounterKind, DecisionKind, ManaColor, TurnStep, Zone};
}

/// The players, in seat order.
pub const P0: Seat = Seat::P0;
pub const P1: Seat = Seat::P1;

/// One scenario: a position, then what happens and what must be true.
#[derive(Clone, Copy, Debug)]
pub struct Scenario {
    pub name: &'static str,
    pub setup: Setup,
    pub actions: &'static [Action],
    /// The other cards this scenario is about, when it shows how particular cards interact
    /// ([`Scenario::interaction`]). Any other scenario names only its own card, that card's
    /// tokens, basic lands and the designated props, so one card's change cannot break
    /// another card's tests. The oracles don't read it.
    pub interaction: &'static [&'static str],
}

/// Where the game starts. Every card named belongs to the player whose list names it; the
/// decks are exactly those cards.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    /// The game's seed, for its shuffles and other randomness.
    pub seed: u64,
    /// The turn number, from 1. The active player takes the odd turns.
    pub turn: u16,
    pub active: Seat,
    /// The step the game starts in, with the active player holding priority and the step's
    /// turn-based actions already done.
    pub step: TurnStep,
    pub players: [PlayerSetup; 2],
    /// The shared library and graveyard of a `Format::SHARED_DECK` game, when set.
    pub shared: Option<SharedSetup>,
}

/// The shared zones of a `Format::SHARED_DECK` setup.
#[derive(Clone, Copy, Debug)]
pub struct SharedSetup {
    /// Top first: the whole shared library, in order. A shared setup that doesn't set it gets
    /// [`FILLER_LIBRARY`].
    pub library: &'static [&'static str],
    /// Top first.
    pub graveyard: &'static [&'static str],
}

/// One player's part of the setup.
#[derive(Clone, Copy, Debug)]
pub struct PlayerSetup {
    pub life: i16,
    /// Starting counters on this player, one entry per kind.
    pub counters: &'static [Counters],
    pub hand: &'static [&'static str],
    /// Untapped permanents with nothing else to say about them, by card name: lands, mostly.
    /// They come before `permanents` on the battlefield.
    pub battlefield: &'static [&'static str],
    /// The permanents that are tapped, tokens, face down or otherwise not plain cards.
    pub permanents: &'static [Permanent],
    /// Top first.
    pub graveyard: &'static [&'static str],
    pub exile: &'static [&'static str],
    /// The cards available to bring in from outside the game.
    pub sideboard: &'static [&'static str],
    /// The card of `sideboard` this player revealed as their companion before the game
    /// began ([`Scenario::companion`]).
    pub companion: Option<&'static str>,
    /// Top first: the whole library, in order. A scenario that doesn't set it gets
    /// [`FILLER_LIBRARY`].
    pub library: &'static [&'static str],
}

impl PlayerSetup {
    /// Every permanent on this player's battlefield at the start, in order: the plain ones
    /// named in `battlefield`, then `permanents`.
    pub fn all_permanents(&self) -> impl Iterator<Item = Permanent> + '_ {
        self.battlefield
            .iter()
            .map(|&card| Permanent::new(card))
            .chain(self.permanents.iter().copied())
    }
}

/// The library a player starts with when the scenario doesn't give one: a basic land, so that
/// a player who draws a card doesn't lose the game
/// ([CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b): "If a player attempted to
/// draw a card from a library with no cards in it since the last time state-based actions were
/// checked, that player loses the game"). A scenario that needs an empty library says
/// `.library(player, &[])`.
pub const FILLER_LIBRARY: &[&str] = &["Island"];

/// A permanent on the battlefield at the start, under its owner's control. It has been there
/// since its controller's turn began. A planeswalker has the printed loyalty of its face up
/// unless `counters` says otherwise.
#[derive(Clone, Copy, Debug)]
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
}

/// Counters of one kind on a permanent or player at the start.
#[derive(Clone, Copy, Debug)]
pub struct Counters {
    pub kind: CounterKind,
    pub count: u8,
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

    /// Face down, as a manifested permanent (CR 701.40a): a 2/2 creature with no name or
    /// text, which only its controller knows.
    #[must_use]
    pub const fn face_down(self) -> Permanent {
        Permanent {
            face: FaceIx::DOWN,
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

/// A permanent or graveyard card identified among other objects with the same public name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotRef {
    pub zone: Zone,
    /// The controller of a permanent or the owner of a card in a graveyard.
    pub player: Seat,
    /// None for a face-down permanent.
    pub name: Option<&'static str>,
    /// Zero-based index in zone-entry order among the objects with this player and name.
    pub index: u16,
}

/// A permanent's public characteristics and current state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermanentState {
    pub colors: Colors,
    pub types: Types,
    /// If it has every creature type, this holds only its other subtypes.
    pub subtypes: Subtypes,
    pub all_creature_types: bool,
    pub keywords: Keywords,
    pub damage: u8,
    pub attached_to: Option<SnapshotRef>,
    pub enchanted_player: Option<Seat>,
    /// Power and toughness of a creature.
    pub pt: Option<(i8, i8)>,
}

/// A fact about the current position.
#[derive(Clone, Copy, Debug)]
pub enum Assertion {
    Life {
        player: Seat,
        life: i16,
    },
    /// Whether this player has a designation.
    Designation {
        player: Seat,
        designation: PlayerDesignation,
        held: bool,
    },
    /// How many cards `player` owns in `zone`: all of them, or those named `card`.
    Count {
        player: Seat,
        zone: Zone,
        card: Option<&'static str>,
        count: u8,
    },
    /// How many of the permanents named `card` that `player` controls are tapped.
    Tapped {
        player: Seat,
        card: &'static str,
        count: u8,
    },
    /// How many of the permanents `player` controls that have a mana ability are tapped. The
    /// snapshot records it only while each of those permanents makes one mana for tapping it
    /// alone and is not a creature, so that the count is the same whichever of them paid a
    /// cost.
    TappedMana {
        player: Seat,
        count: u8,
    },
    /// The open decision: who answers it (the player it belongs to, or the player controlling
    /// them), what, and among how many candidates.
    Decision {
        player: Seat,
        kind: DecisionKind,
        candidates: u8,
    },
    /// Whether the player's priority decision offers a cast of this card from the given zone.
    CastAvailable {
        player: Seat,
        zone: Zone,
        card: &'static str,
        available: bool,
    },
    /// Whether the player's priority decision offers activating an ability, other than a mana
    /// ability, of a permanent named `card` they control: how a scenario shows that an ability
    /// limited to once each turn, or once, is not offered again.
    ActivationAvailable {
        player: Seat,
        card: &'static str,
        available: bool,
    },
    /// Whether and how the game has ended.
    Outcome {
        outcome: Ending,
    },
    /// How many permanents named `card` `player` controls.
    Controls {
        player: Seat,
        card: &'static str,
        count: u8,
    },
    /// How many of the permanents named `card` that `player` controls are face down. A
    /// face-down permanent has no name (CR 708.2a); the scenario names it by its card.
    FaceDown {
        player: Seat,
        card: &'static str,
        count: u8,
    },
    /// How many of the permanents named `card` that `player` controls are attacking.
    Attacking {
        player: Seat,
        card: &'static str,
        count: u8,
    },
    /// The power and toughness of the first permanent named `card` that `player` controls
    /// and that is a token, or a card.
    Pt {
        player: Seat,
        card: &'static str,
        token: bool,
        power: i8,
        toughness: i8,
    },
    /// Whether the first permanent named `card` that `player` controls is a creature.
    Creature {
        player: Seat,
        card: &'static str,
        creature: bool,
    },
    /// Whether the first permanent named `card` that `player` controls is monstrous.
    Monstrous {
        player: Seat,
        card: &'static str,
        monstrous: bool,
    },
    /// Whether some permanent named `card` that `player` controls has `subtype`. A copy has
    /// its original's name, so a scenario about a copy can only ask about the pair.
    Subtype {
        player: Seat,
        card: &'static str,
        subtype: Subtype,
        has: bool,
    },
    /// How many counters of `kind` the first permanent named `card` that `player` controls
    /// has.
    Counters {
        player: Seat,
        card: &'static str,
        kind: CounterKind,
        count: u8,
    },
    /// How many counters of `kind` the player has.
    PlayerCounters {
        player: Seat,
        kind: CounterKind,
        count: u32,
    },
    /// The colors of the first object named `card` in `zone`: a permanent `player` controls
    /// on the battlefield, a spell they control on the stack, or a card they own anywhere
    /// else.
    Colors {
        player: Seat,
        zone: Zone,
        card: &'static str,
        colors: Colors,
    },
    /// The power and toughness of the first object named `card` in `zone`, found as for
    /// [`Assertion::Colors`]: off the battlefield, what a characteristic-defining ability
    /// defines there, such as Tarmogoyf's in a graveyard.
    PtIn {
        player: Seat,
        zone: Zone,
        card: &'static str,
        power: i8,
        toughness: i8,
    },
    /// The current state of the permanent identified by `object`.
    PermanentState {
        object: SnapshotRef,
        state: PermanentState,
    },
    /// The exact mana value of the battlefield permanent identified by `object`.
    ManaValue {
        object: SnapshotRef,
        value: u8,
    },
    /// A spell or ability, counted from the top (zero). An ability is named by its source.
    StackObject {
        depth: u16,
        name: &'static str,
        spell: bool,
        controller: Seat,
    },
    /// How many spells and abilities are on the stack.
    Stack {
        count: u8,
    },
    /// The top cards of `player`'s library, top first.
    Library {
        player: Seat,
        top: &'static [&'static str],
    },
    /// How much unspent mana the player has, in `ManaColor::ALL` order.
    ManaPool {
        player: Seat,
        amounts: [u8; 6],
    },
    /// How much unspent mana of `color` `player` has.
    Mana {
        player: Seat,
        color: ManaColor,
        amount: u8,
    },
}

/// How a game stands, for [`Assertion::Outcome`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    InProgress,
    Win { player: Seat },
    Draw,
}

const NEW_PLAYER: PlayerSetup = PlayerSetup {
    life: 20,
    counters: &[],
    hand: &[],
    battlefield: &[],
    permanents: &[],
    graveyard: &[],
    exile: &[],
    sideboard: &[],
    companion: None,
    library: FILLER_LIBRARY,
};

const NEW_SHARED: SharedSetup = SharedSetup {
    library: FILLER_LIBRARY,
    graveyard: &[],
};

/// The builder: `Scenario::new(name)` starts at turn 1's precombat main phase, player 0
/// active, both at 20 life with no cards anywhere; each method sets one part.
impl Scenario {
    pub const fn new(name: &'static str) -> Scenario {
        Scenario {
            name,
            setup: Setup {
                seed: 0,
                turn: 1,
                active: P0,
                step: TurnStep::PrecombatMain,
                players: [NEW_PLAYER; 2],
                shared: None,
            },
            actions: &[],
            interaction: &[],
        }
    }

    /// A setup with no name yet, for several scenarios that start from the same position:
    /// `const BASE: Scenario = Scenario::setup().hand(..)`, then `BASE.titled("..")` in each.
    pub const fn setup() -> Scenario {
        Scenario::new("")
    }

    /// This scenario, with the name `name`: one of several that share a setup. (Not `named`:
    /// the card build refuses `.named(` in a card file, which would type a face's name.)
    #[must_use]
    pub const fn titled(mut self, name: &'static str) -> Scenario {
        self.name = name;
        self
    }

    #[must_use]
    pub const fn seed(mut self, seed: u64) -> Scenario {
        self.setup.seed = seed;
        self
    }

    /// Starts at `step` of turn `turn`, with `active` the active player.
    #[must_use]
    pub const fn at(mut self, turn: u16, active: Seat, step: TurnStep) -> Scenario {
        self.setup.turn = turn;
        self.setup.active = active;
        self.setup.step = step;
        self
    }

    /// Starts before turn 1, with `starting` choosing to play and opening hands dealt from the
    /// ordered libraries, so the actions begin at mulligans.
    #[must_use]
    pub const fn pregame(mut self, starting: Seat) -> Scenario {
        self.setup.turn = 0;
        self.setup.active = starting;
        self
    }

    #[must_use]
    pub const fn life(mut self, player: Seat, life: i16) -> Scenario {
        self.setup.players[player.index()].life = life;
        self
    }

    /// Starts `player` with these counters already on them.
    #[must_use]
    pub const fn player_counters(mut self, player: Seat, counters: &'static [Counters]) -> Self {
        self.setup.players[player.index()].counters = counters;
        self
    }

    #[must_use]
    pub const fn hand(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].hand = cards;
        self
    }

    /// Untapped permanents with nothing else to say about them, by card name.
    #[must_use]
    pub const fn battlefield(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].battlefield = cards;
        self
    }

    /// Permanents that are tapped, tokens, face down, or have counters or exiled cards: see
    /// [`Permanent`]'s builder.
    #[must_use]
    pub const fn permanents(mut self, player: Seat, permanents: &'static [Permanent]) -> Scenario {
        self.setup.players[player.index()].permanents = permanents;
        self
    }

    /// The whole battlefield of `player`, plain permanents included, for tools that rebuild
    /// a setup: clears the plain list that [`Scenario::battlefield`] sets.
    #[must_use]
    pub const fn replace_permanents(
        mut self,
        player: Seat,
        permanents: &'static [Permanent],
    ) -> Scenario {
        self.setup.players[player.index()].battlefield = &[];
        self.setup.players[player.index()].permanents = permanents;
        self
    }

    /// The graveyard, top first.
    #[must_use]
    pub const fn graveyard(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].graveyard = cards;
        self
    }

    #[must_use]
    pub const fn exile(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].exile = cards;
        self
    }

    /// The whole library, top first, in place of [`FILLER_LIBRARY`].
    #[must_use]
    pub const fn library(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].library = cards;
        self
    }

    /// Marks this scenario as a `Format::SHARED_DECK` game, using [`FILLER_LIBRARY`] and an
    /// empty shared graveyard unless set otherwise.
    #[must_use]
    pub const fn shared(mut self) -> Scenario {
        if self.setup.shared.is_none() {
            self.setup.shared = Some(NEW_SHARED);
        }
        self
    }

    /// The shared library of a `Format::SHARED_DECK` game, top first, in place of
    /// [`FILLER_LIBRARY`].
    #[must_use]
    pub const fn shared_library(mut self, cards: &'static [&'static str]) -> Scenario {
        let mut shared = match self.setup.shared {
            Some(s) => s,
            None => NEW_SHARED,
        };
        shared.library = cards;
        self.setup.shared = Some(shared);
        self
    }

    /// The shared graveyard of a `Format::SHARED_DECK` game, top first.
    #[must_use]
    pub const fn shared_graveyard(mut self, cards: &'static [&'static str]) -> Scenario {
        let mut shared = match self.setup.shared {
            Some(s) => s,
            None => NEW_SHARED,
        };
        shared.graveyard = cards;
        self.setup.shared = Some(shared);
        self
    }

    /// Gives this player a sideboard, with one name per copy.
    #[must_use]
    pub const fn sideboard(mut self, player: Seat, cards: &'static [&'static str]) -> Scenario {
        self.setup.players[player.index()].sideboard = cards;
        self
    }

    /// Records that this player revealed `card`, a card of their sideboard, as their
    /// companion before the game began (CR 103.2b), as they could only if the setup's deck
    /// fulfills its companion condition. The setup fails if `card` is not in the sideboard or
    /// the deck does not fulfill the condition: a scenario about a deck that may not reveal a
    /// companion leaves this out and finds that no companion action is offered.
    #[must_use]
    pub const fn companion(mut self, player: Seat, card: &'static str) -> Scenario {
        self.setup.players[player.index()].companion = Some(card);
        self
    }

    #[must_use]
    pub const fn actions(mut self, actions: &'static [Action]) -> Scenario {
        self.actions = actions;
        self
    }

    /// Marks this scenario as one about how its card interacts with `cards` in particular,
    /// which it may then name beside its own card, tokens, basic lands and props.
    #[must_use]
    pub const fn interaction(mut self, cards: &'static [&'static str]) -> Scenario {
        self.interaction = cards;
        self
    }
}
