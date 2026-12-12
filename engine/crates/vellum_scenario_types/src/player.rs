//! Shorthands that read as sentences about one player: `ME.casts(card)`, `ME.yes()`,
//! `THEM.has(Zone::Hand, card, 1)`. Each builds an [`Action`] the long way would spell out as
//! an `Action::answer(..)` or an `Action::assert(Assertion::..)` struct literal.

use vellum_card::{
    Castings, Colors, CounterKind, DecisionKind, FaceIx, ManaColor, ObjectAbility, Seat, Subtype,
    TextWord, TurnStep, Zone,
};

use crate::{Action, Assertion, Ending, Pick};

/// One player of a scenario, for the shorthands below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player(pub Seat);

/// Player 0, whose card the scenario is usually about.
pub const ME: Player = Player(Seat::P0);
/// Player 1.
pub const THEM: Player = Player(Seat::P1);

/// The top of the stack resolves: see [`Action::Resolve`].
pub use Action::Resolve;

/// Every player passes priority until the game reaches `step` of turn `turn`: see
/// [`Action::AdvanceTo`].
pub const fn advance_to(turn: u16, step: TurnStep) -> Action {
    Action::AdvanceTo { turn, step }
}

/// The open decision is the end of the game, which `player` has won.
pub const fn wins(player: Player) -> Action {
    Action::assert(Assertion::Outcome {
        outcome: Ending::Win { player: player.0 },
    })
}

/// The open decision is the end of the game, which is a draw.
pub const fn ends_in_draw() -> Action {
    Action::assert(Assertion::Outcome {
        outcome: Ending::Draw,
    })
}

/// It is day or night, or neither (CR 732.1).
pub const fn it_is(time: vellum_card::TimeOfDay) -> Action {
    Action::assert(Assertion::DayNight { time })
}

/// How many spells and abilities are on the stack.
pub const fn stack(count: u8) -> Action {
    Action::assert(Assertion::Stack { count })
}

/// Decisions and actions.
impl Player {
    /// The seat, for the builder methods that take one.
    pub const fn seat(self) -> Seat {
        self.0
    }

    /// Answers a decision of `kind` with `pick`.
    pub const fn answers(self, kind: DecisionKind, pick: Pick) -> Action {
        Action::answer(self.0, kind, pick)
    }

    /// Chooses the card named `card` for a decision of `kind`.
    pub const fn chooses(self, kind: DecisionKind, card: &'static str) -> Action {
        Action::choose(self.0, kind, card)
    }

    /// Casts `card`'s front face with none of its casting options.
    pub const fn casts(self, card: &'static str) -> Action {
        Action::cast(self.0, card)
    }

    /// Casts the given face or half of `card` with none of its casting options.
    pub const fn casts_face(self, card: &'static str, face: FaceIx) -> Action {
        Action::cast_face(self.0, card, face)
    }

    /// Casts `card`'s front face from their graveyard with the escape an effect grants it
    /// (CR 702.138a), with none of its own casting options.
    pub const fn escapes(self, card: &'static str) -> Action {
        Action::Cast {
            player: self.0,
            card,
            face: FaceIx::FRONT,
            costs: Castings::ESCAPE,
        }
    }

    /// Plays the land `card` from their hand.
    pub const fn plays(self, card: &'static str) -> Action {
        Action::PlayLand {
            player: self.0,
            card,
        }
    }

    /// Activates ability `ability` (an index into the face's abilities, from 0) of `card`.
    pub const fn activates(self, card: &'static str, ability: u8) -> Action {
        Action::activate(self.0, card, ability)
    }

    /// Activates the ability at `index` of the card at `place` under the merged permanent
    /// `card` ([`Action::activate_merged`]).
    pub const fn activates_merged(self, card: &'static str, place: u8, index: u8) -> Action {
        Action::activate_merged(self.0, card, place, index)
    }

    /// Activates the `k`th ability lent to `card` by row `row` ([`ObjectAbility::Lent`]).
    pub const fn activates_lent(self, card: &'static str, row: u8, k: u8) -> Action {
        Action::Activate {
            player: self.0,
            card,
            ability: ObjectAbility::Lent(row, k),
        }
    }

    /// Pays {3} to put their revealed companion into their hand ([`Action::Companion`]).
    pub const fn takes_companion(self) -> Action {
        Action::Companion { player: self.0 }
    }

    /// Passes priority.
    pub const fn passes(self) -> Action {
        Action::pass(self.0)
    }

    /// Answers a yes-or-no question with yes.
    pub const fn yes(self) -> Action {
        self.answers(DecisionKind::YesNo, Pick::Yes)
    }

    /// Answers a yes-or-no question with no.
    pub const fn no(self) -> Action {
        self.answers(DecisionKind::YesNo, Pick::No)
    }

    /// Chooses the card named `card` where one object is chosen.
    pub const fn picks(self, card: &'static str) -> Action {
        self.chooses(DecisionKind::ChooseObject, card)
    }

    /// Chooses the card named `card` where any number up to a limit are chosen.
    pub const fn picks_up_to(self, card: &'static str) -> Action {
        self.chooses(DecisionKind::ChooseUpTo, card)
    }

    /// Finishes choosing "up to" a number of objects.
    pub const fn done_picking(self) -> Action {
        self.answers(DecisionKind::ChooseUpTo, Pick::Done)
    }

    /// Targets the card named `card`.
    pub const fn targets(self, card: &'static str) -> Action {
        self.chooses(DecisionKind::Target, card)
    }

    /// Targets the player `player`.
    pub const fn targets_player(self, player: Player) -> Action {
        self.answers(DecisionKind::Target, Pick::Player { player: player.0 })
    }

    /// Chooses how many targets.
    pub const fn target_count(self, n: u8) -> Action {
        self.answers(DecisionKind::TargetCount, Pick::Number { n: n as u64 })
    }

    /// Chooses one color, as "the color of your choice" asks. The engine offers the colors as
    /// numbers in the order of [`Colors::EACH`], white first.
    pub const fn chooses_color(self, color: Colors) -> Action {
        let n = color.0.trailing_zeros() as u8;
        self.answers(DecisionKind::ChooseObject, Pick::Number { n: n as u64 })
    }

    /// Chooses a color word or a basic land type, as a text-changing effect asks first for the
    /// word it replaces and then for the word to replace it with. The engine offers the words
    /// as numbers in [`TextWord`]'s order.
    pub const fn chooses_word(self, word: TextWord) -> Action {
        self.answers(
            DecisionKind::ChooseObject,
            Pick::Number {
                n: word.number() as u64,
            },
        )
    }

    /// Chooses the card name `card`, as "choose a card name" asks.
    pub const fn names(self, card: &'static str) -> Action {
        self.answers(DecisionKind::ChooseObject, Pick::Card { card })
    }

    /// Chooses a card name no card of the game has: "another card", the last candidate,
    /// numbered 255.
    pub const fn names_another_card(self) -> Action {
        self.answers(
            DecisionKind::ChooseObject,
            Pick::Number { n: u8::MAX as u64 },
        )
    }

    /// Chooses the value named `name`, as "choose a creature type" asks: "Human", or
    /// "another creature type" for one no card of the game names.
    pub const fn chooses_named(self, name: &'static str) -> Action {
        self.answers(DecisionKind::ChooseObject, Pick::Named { name })
    }

    /// Chooses the value of X.
    pub const fn x(self, n: u8) -> Action {
        self.answers(DecisionKind::X, Pick::Number { n: n as u64 })
    }

    /// Declares the creature named `card` as an attacker.
    pub const fn attacks_with(self, card: &'static str) -> Action {
        self.chooses(DecisionKind::Attacker, card)
    }

    /// Finishes declaring attackers.
    pub const fn done_attacking(self) -> Action {
        self.answers(DecisionKind::Attacker, Pick::Done)
    }
}

/// Assertions about this player's cards and life.
impl Player {
    /// They own `count` cards named `card` in `zone`.
    pub const fn has(self, zone: Zone, card: &'static str, count: u8) -> Action {
        Action::assert(Assertion::Count {
            player: self.0,
            zone,
            card: Some(card),
            count,
        })
    }

    /// They own `count` cards in `zone`, whatever their names.
    pub const fn has_cards(self, zone: Zone, count: u8) -> Action {
        Action::assert(Assertion::Count {
            player: self.0,
            zone,
            card: None,
            count,
        })
    }

    /// Their commander has dealt `victim` `damage` combat damage over the game (CR 903.10a).
    pub const fn commander_damage_to(self, victim: Seat, damage: u8) -> Action {
        Action::assert(Assertion::CommanderDamage {
            victim,
            commander: self.0,
            damage,
        })
    }

    /// They control `count` permanents named `card`.
    pub const fn controls(self, card: &'static str, count: u8) -> Action {
        Action::assert(Assertion::Controls {
            player: self.0,
            card,
            count,
        })
    }

    /// `count` of the permanents named `card` they control are tapped.
    pub const fn tapped(self, card: &'static str, count: u8) -> Action {
        Action::assert(Assertion::Tapped {
            player: self.0,
            card,
            count,
        })
    }

    /// `count` of the permanents named `card` they control are face down.
    pub const fn face_down(self, card: &'static str, count: u8) -> Action {
        Action::assert(Assertion::FaceDown {
            player: self.0,
            card,
            count,
        })
    }

    /// `count` of the permanents named `card` they control are attacking.
    pub const fn attacking(self, card: &'static str, count: u8) -> Action {
        Action::assert(Assertion::Attacking {
            player: self.0,
            card,
            count,
        })
    }

    /// The Ring has tempted them `level` times, up to four (CR 701.54c).
    pub const fn ring_level(self, level: u8) -> Action {
        Action::assert(Assertion::RingLevel {
            player: self.0,
            level,
        })
    }

    /// Their Ring-bearer is their permanent named `card`, or with `None` they have none.
    pub const fn ring_bearer(self, card: Option<&'static str>) -> Action {
        Action::assert(Assertion::RingBearer {
            player: self.0,
            card,
        })
    }

    /// Their life total is `life`.
    /// This player's speed is `speed`, 0 for none (CR 702.179).
    pub const fn speed(self, speed: u8) -> Action {
        Action::assert(Assertion::Speed {
            player: self.0,
            speed,
        })
    }

    pub const fn life(self, life: i16) -> Action {
        Action::assert(Assertion::Life {
            player: self.0,
            life,
        })
    }

    /// Whether their priority offers activating an ability, other than a mana ability, of a
    /// permanent named `card` they control ([`Assertion::ActivationAvailable`]).
    pub const fn can_activate(self, card: &'static str, available: bool) -> Action {
        Action::assert(Assertion::ActivationAvailable {
            player: self.0,
            card,
            available,
        })
    }

    /// Whether this player has the designation.
    pub const fn designation(
        self,
        designation: vellum_card::PlayerDesignation,
        held: bool,
    ) -> Action {
        Action::assert(Assertion::Designation {
            player: self.0,
            designation,
            held,
        })
    }

    /// The top cards of their library, top first.
    pub const fn library_top(self, top: &'static [&'static str]) -> Action {
        Action::assert(Assertion::Library {
            player: self.0,
            top,
        })
    }

    /// The first permanent named `card` they control, a card, has this power and toughness.
    pub const fn pt(self, card: &'static str, power: i8, toughness: i8) -> Action {
        Action::assert(Assertion::Pt {
            player: self.0,
            card,
            token: false,
            power,
            toughness,
        })
    }

    /// The first token named `card` they control has this power and toughness.
    pub const fn token_pt(self, card: &'static str, power: i8, toughness: i8) -> Action {
        Action::assert(Assertion::Pt {
            player: self.0,
            card,
            token: true,
            power,
            toughness,
        })
    }

    /// The first object named `card` in `zone` has exactly the colors `colors`: a permanent
    /// they control, a spell they control on the stack, or a card they own elsewhere.
    pub const fn colored(self, zone: Zone, card: &'static str, colors: Colors) -> Action {
        Action::assert(Assertion::Colors {
            player: self.0,
            zone,
            card,
            colors,
        })
    }

    /// The first object named `card` in `zone` has this power and toughness: a permanent they
    /// control, a spell they control on the stack, or a card they own elsewhere.
    pub const fn pt_in(self, zone: Zone, card: &'static str, power: i8, toughness: i8) -> Action {
        Action::assert(Assertion::PtIn {
            player: self.0,
            zone,
            card,
            power,
            toughness,
        })
    }

    /// Whether the first permanent named `card` they control is a creature.
    pub const fn creature(self, card: &'static str, creature: bool) -> Action {
        Action::assert(Assertion::Creature {
            player: self.0,
            card,
            creature,
        })
    }

    /// Whether the first permanent named `card` they control is monstrous.
    pub const fn monstrous(self, card: &'static str, monstrous: bool) -> Action {
        Action::assert(Assertion::Monstrous {
            player: self.0,
            card,
            monstrous,
        })
    }

    /// Whether some permanent named `card` they control has `subtype`.
    pub const fn has_subtype(self, card: &'static str, subtype: Subtype, has: bool) -> Action {
        Action::assert(Assertion::Subtype {
            player: self.0,
            card,
            subtype,
            has,
        })
    }

    /// The first permanent named `card` they control has `count` counters of `kind`.
    pub const fn counters(self, card: &'static str, kind: CounterKind, count: u8) -> Action {
        Action::assert(Assertion::Counters {
            player: self.0,
            card,
            kind,
            count,
        })
    }

    /// They have `count` counters of `kind`.
    pub const fn player_counters(self, kind: CounterKind, count: u32) -> Action {
        Action::assert(Assertion::PlayerCounters {
            player: self.0,
            kind,
            count,
        })
    }

    /// The first permanent named `card` they control has `count` loyalty counters. (Not
    /// `loyalty`: the card build refuses `.loyalty(` in a card file, which would type a
    /// printed characteristic.)
    pub const fn has_loyalty(self, card: &'static str, count: u8) -> Action {
        self.counters(card, CounterKind::Loyalty, count)
    }

    /// They have `amount` unspent mana of `color`.
    pub const fn mana(self, color: ManaColor, amount: u8) -> Action {
        Action::assert(Assertion::Mana {
            player: self.0,
            color,
            amount,
        })
    }

    /// The open decision is theirs to answer, of `kind`, among `candidates` candidates.
    pub const fn deciding(self, kind: DecisionKind, candidates: u8) -> Action {
        Action::assert(Assertion::Decision {
            player: self.0,
            kind,
            candidates,
        })
    }
}
