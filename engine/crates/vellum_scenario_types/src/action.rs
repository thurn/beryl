//! The actions and decision answers a scenario scripts.

use vellum_card::{AbilityIx, Castings, DecisionKind, FaceIx, ObjectAbility, Seat, TurnStep};

use crate::Assertion;

/// One step of a scenario.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// `player` plays the land card `card` from their hand, at a priority decision.
    PlayLand { player: Seat, card: &'static str },
    /// `player` begins casting the card `card` at a priority decision, with face `face` up
    /// and the casting options `costs` paid.
    /// The casting's own questions (X, targets, payment) follow as decisions.
    Cast {
        player: Seat,
        card: &'static str,
        face: FaceIx,
        costs: Castings,
    },
    /// `player` begins activating the ability `ability` of the permanent `card` at a priority
    /// decision.
    Activate {
        player: Seat,
        card: &'static str,
        ability: ObjectAbility,
    },
    /// `player` turns the face-down permanent `card` face up at a priority decision, a
    /// special action (CR 116.2b). Its payment's questions follow as decisions.
    TurnFaceUp { player: Seat, card: &'static str },
    /// `player` pays {3} to put their revealed companion from outside the game into their
    /// hand at a priority decision, a special action (CR 116.2g). Its payment's questions
    /// follow as decisions.
    Companion { player: Seat },
    /// Players pass priority until the top of the stack resolves, or until the next decision
    /// is not a priority decision (a question its resolution asks). The game then stops at
    /// the active player's next priority, even where passing is all they can do.
    Resolve,
    /// `player` concedes the active game. A suspended game resumes normally.
    Concede { player: Seat },
    /// `player` answers the open decision, which must be of this kind.
    Answer {
        player: Seat,
        kind: DecisionKind,
        pick: Pick,
    },
    /// Every player passes priority until the game reaches this turn and step, where it
    /// stops with the active player holding priority. Any other decision on the way is
    /// unscripted.
    AdvanceTo { turn: u16, step: TurnStep },
    /// Must be true at the current position: the open decision, or the end of the game.
    Assert { assertion: Assertion },
}

/// Shorthands for the common actions.
impl Action {
    /// `player` answers a decision of `kind` with `pick`.
    pub const fn answer(player: Seat, kind: DecisionKind, pick: Pick) -> Action {
        Action::Answer { player, kind, pick }
    }

    /// `player` passes priority.
    pub const fn pass(player: Seat) -> Action {
        Action::answer(player, DecisionKind::Priority, Pick::Pass)
    }

    /// `player` casts `card`'s front face at priority, with none of its casting options.
    pub const fn cast(player: Seat, card: &'static str) -> Action {
        Self::cast_face(player, card, FaceIx::FRONT)
    }

    /// `player` casts one face or half of `card` at priority without casting options.
    pub const fn cast_face(player: Seat, card: &'static str, face: FaceIx) -> Action {
        Action::Cast {
            player,
            card,
            face,
            costs: Castings::NONE,
        }
    }

    /// `player` activates ability `ability` (an index into the face's abilities) of `card`
    /// at priority.
    pub const fn activate(player: Seat, card: &'static str, ability: u8) -> Action {
        Action::Activate {
            player,
            card,
            ability: ObjectAbility::own(ability),
        }
    }

    /// `player` activates the `k`th ability other objects grant `card`, at priority.
    pub const fn activate_granted(player: Seat, card: &'static str, k: u8) -> Action {
        Action::Activate {
            player,
            card,
            ability: ObjectAbility::Granted(k),
        }
    }

    /// `player` activates the ability at `index` on the face of the card at `place` under the
    /// merged permanent `card`, counting from the top of the pile down
    /// ([`ObjectAbility::Merged`]), at priority.
    pub const fn activate_merged(player: Seat, card: &'static str, place: u8, index: u8) -> Action {
        Action::Activate {
            player,
            card,
            ability: ObjectAbility::Merged(place, AbilityIx::new(index)),
        }
    }

    /// `player` chooses the card named `card` for a decision of `kind`.
    pub const fn choose(player: Seat, kind: DecisionKind, card: &'static str) -> Action {
        Action::answer(player, kind, Pick::Card { card })
    }

    /// `player` puts a trigger of `card` on the stack next, using the ability's number.
    pub const fn order_trigger(player: Seat, card: &'static str, ability: u8) -> Action {
        Action::answer(
            player,
            DecisionKind::TriggerOrder,
            Pick::Trigger { card, ability },
        )
    }

    /// `assertion` must hold.
    pub const fn assert(assertion: Assertion) -> Action {
        Action::Assert { assertion }
    }
}

/// The answer to a decision.
#[derive(Clone, Copy, Debug)]
pub enum Pick {
    /// Pass priority.
    Pass,
    /// The first candidate that names a card of this name: a candidate object, or an option
    /// naming an object (an attacker, a blocker, a waiting trigger's source, a mana source).
    /// Use [`Pick::Cast`] to choose a face and casting options from an offer.
    Card {
        card: &'static str,
    },
    /// The first waiting trigger with this face name and ability identity. Own abilities
    /// use their index on the face. The engine assigns separate numbers to grants and
    /// delayed triggers from casting options.
    Trigger {
        card: &'static str,
        ability: u8,
    },
    /// Declare an attacker in a band started by `first`. If omitted, start a new band.
    Band {
        card: &'static str,
        first: Option<&'static str>,
    },
    /// The offered pick that declares the first offered attacker of this name and every
    /// creature interchangeable with it as attackers at once. It is offered only to a seat
    /// with `Profile::group_picks`, which no scenario's trace plays under, so the oracles are
    /// never asked it; a script written from an agent's game may name it.
    AttackAll {
        card: &'static str,
    },
    /// The offered cast of this card with this face and these casting options.
    Cast {
        card: &'static str,
        face: FaceIx,
        costs: Castings,
    },
    /// A number: X, or how many targets.
    Number {
        n: u64,
    },
    Yes,
    No,
    Keep,
    Mulligan,
    FreeMulligan,
    /// Finish a declaration or a division.
    Done,
    /// A player, as a target.
    Player {
        player: Seat,
    },
    /// The defending player, as what an attacker attacks.
    DefendingPlayer,
    /// The `i`th payment plan.
    Plan {
        i: u16,
    },
    /// The value named `name` among those a player chooses as a permanent enters or an effect
    /// begins: a creature type, a card name or a color, as the engine names it.
    Named {
        name: &'static str,
    },
}
