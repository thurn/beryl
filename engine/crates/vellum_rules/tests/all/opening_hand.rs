//! Actions from opening hands, taken after the mulligans and before the first turn, with
//! test-only cards: one that begins the game on the battlefield as the Leylines do, one that
//! does so with a luck counter and exiles a card from its owner's hand if its owner is not the
//! starting player as Gemstone Caverns does, a legendary one that begins the game with a
//! counter, and one revealed for a delayed ability at its owner's first upkeep as Devourer of
//! Destiny is.

use vellum_card::prelude::{
    choose, delay, exile, exile_linked, gain_life, hand_of, permanents, put_onto_battlefield,
    restart_game, reveal, sequence, this, those, you,
};
use vellum_card::{
    Ability, CardDef, Condition, CounterKind, Effect, Face, FaceIx, Filter, ManaCost, Objects,
    OpeningHand, Place, Players, Prompt, PutOnto, Supertypes, Trigger, Types,
};

use super::{LAND, fixture_slots};
use crate::facade::card::{Castings, Purpose};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Opt, Profile, Replay, Scratch,
    State, Step, apply, next,
};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// "Begin the game with it on the battlefield", under its owner's control, with these
/// counters.
const fn onto_battlefield(counters: Option<(CounterKind, u8)>) -> PutOnto {
    PutOnto {
        objects: Objects::This,
        under: None,
        tapped: false,
        linked: false,
        attacking: None,
        counters,
    }
}

static ONTO: PutOnto = onto_battlefield(None);
static ONTO_LUCKY: PutOnto = onto_battlefield(Some((CounterKind::Luck, 1)));
static BEGIN_ON_BATTLEFIELD: Effect = put_onto_battlefield(&ONTO);

/// An enchantment card's face: "If this card is in your opening hand, you may begin the game
/// with it on the battlefield."
static LEYLINE_FACE: [Face; 1] = [Face {
    types: Types::ENCHANTMENT,
    abilities: &[Ability::opening_hand(&OpeningHand {
        only_if: None,
        action: &BEGIN_ON_BATTLEFIELD,
    })],
    has_mana_cost: true,
    ..Face::EMPTY
}];

/// An enchantment card named `name` with [`LEYLINE_FACE`].
const fn leyline(name: &'static str) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces: &LEYLINE_FACE,
        tokens: &[],
    }
}

static LEYLINE: CardDef = leyline("Test Leyline");
static OTHER_LEYLINE: CardDef = leyline("Test Other Leyline");

/// A legendary artifact card: "If this card is in your opening hand, you may begin the game
/// with it on the battlefield with a luck counter on it."
static RELIC: CardDef = CardDef {
    name: "Test Relic",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::ARTIFACT,
        abilities: &[Ability::opening_hand(&OpeningHand {
            only_if: None,
            action: &put_onto_battlefield(&ONTO_LUCKY),
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A land card: "If this card is in your opening hand and you're not the starting player, you
/// may begin the game with this card on the battlefield with a luck counter on it. If you do,
/// exile a card from your hand."
static CAVERNS: CardDef = CardDef {
    name: "Test Caverns",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::opening_hand(&OpeningHand {
            only_if: Some(&Condition::Not(&Condition::StartingPlayer(Players::You))),
            action: &sequence(&[
                put_onto_battlefield(&ONTO_LUCKY),
                choose(
                    you(),
                    hand_of(&you()),
                    Prompt::new(Purpose::Choose)
                        .most(1)
                        .places(Place::Exile, Place::None),
                ),
                exile(those()),
            ]),
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature card: "You may reveal this card from your opening hand. If you do, at the
/// beginning of your first upkeep, you gain 1 life."
static REVEALER: CardDef = CardDef {
    name: "Test Revealer",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(0, [0, 0, 1, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[
            Ability::opening_hand(&OpeningHand {
                only_if: None,
                action: &sequence(&[reveal(this()), delay(1)]),
            }),
            Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You).next())
                .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A sorcery card costing {0}: "Exile each land, then restart the game, leaving in exile all
/// permanent cards exiled with this spell. Then put those cards onto the battlefield under your
/// control."
static RESTART: CardDef = CardDef {
    name: "Test Restart",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&sequence(&[
            exile_linked(permanents(Filter::Types(Types::LAND))),
            restart_game(Filter::Types(Types::PERMANENT)),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &LEYLINE,
    &OTHER_LEYLINE,
    &RELIC,
    &CAVERNS,
    &REVEALER,
    &RESTART,
]);

const DECK: &Decklist = &[
    (26, "Test Land"),
    (2, "Test Leyline"),
    (2, "Test Other Leyline"),
    (2, "Test Relic"),
    (2, "Test Caverns"),
    (4, "Test Revealer"),
    (2, "Test Restart"),
];

/// A game of [`DECK`] mirrors before its first decision.
struct Opening {
    t: GameTable,
    s: State,
    x: Scratch,
}

impl Opening {
    fn new() -> Opening {
        let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
        let s = State::new(&t, 11, Profile::EXACT).unwrap();
        Opening {
            t,
            s,
            x: Scratch::new(),
        }
    }

    fn decide(&mut self) -> Decision {
        match next(&mut self.s, &self.t, &mut self.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }

    fn choose(&mut self, c: Choice) {
        apply(&mut self.s, &self.t, &mut self.x, &mut Replay, c);
    }

    /// The starting player, and the other.
    fn seats(&self) -> (Seat, Seat) {
        let me = self.s.turn().starting_player();
        (me, me.opponent())
    }

    /// Plays first and answers the mulligans with a keep, after making each player's hand the
    /// cards `hands` names and lands ([`Opening::set_hand`]), and returns the first decision
    /// after them.
    fn keep_with(&mut self, hands: [&[&str]; 2]) -> Decision {
        let mut given = false;
        loop {
            let d = self.decide();
            match d.kind {
                DecisionKind::PlayOrDraw => self.choose(Choice(0)),
                DecisionKind::KeepOrMulligan => {
                    if !given {
                        given = true;
                        let (me, them) = self.seats();
                        for (player, names) in [(me, hands[0]), (them, hands[1])] {
                            self.set_hand(player, names);
                        }
                    }
                    let keep = offered(&d, Opt::Keep);
                    self.choose(keep);
                }
                _ => return d,
            }
        }
    }

    /// Makes `player`'s hand the cards `names` names, and lands up to seven cards.
    fn set_hand(&mut self, player: Seat, names: &[&str]) {
        for slot in fixture_slots(self.s.zone(ZoneKey::Of(player, Zone::Hand))) {
            self.s.board().place(slot, Zone::Library).unwrap();
        }
        for name in names {
            self.give_hand(player, name);
        }
        for _ in names.len()..7 {
            self.give_hand(player, LAND.name);
        }
    }

    /// Moves a card named `name` from `player`'s library to their hand.
    fn give_hand(&mut self, player: Seat, name: &str) -> Slot {
        let slot = self.in_zone(player, Zone::Library, name)[0];
        self.s.board().place(slot, Zone::Hand).unwrap();
        slot
    }

    /// The cards named `name` in `player`'s `zone`.
    fn in_zone(&self, player: Seat, zone: Zone, name: &str) -> Vec<Slot> {
        let cards = if zone == Zone::Battlefield {
            self.s.in_zone(Zone::Battlefield)
        } else {
            self.s.zone(ZoneKey::Of(player, zone))
        };
        fixture_slots(cards)
            .filter(|&slot| self.s.definition_name(&self.t, slot) == name)
            .filter(|&slot| zone != Zone::Battlefield || self.s.controller(slot) == player)
            .collect()
    }

    /// Answers an opening hand question by picking the cards named `names`, in that order,
    /// then ending.
    fn take(&mut self, mut d: Decision, player: Seat, names: &[&str]) {
        for name in names {
            assert_eq!(d.prompt.purpose, Purpose::OpeningHand);
            assert_eq!(d.player, player);
            let c = (0..d.len() as u16)
                .map(Choice)
                .find(|&c| {
                    d.candidates
                        .object(c)
                        .or(match d.candidates.option(c) {
                            Some(Opt::Object(slot)) => Some(slot),
                            _ => None,
                        })
                        .is_some_and(|slot| self.s.definition_name(&self.t, slot) == *name)
                })
                .unwrap_or_else(|| panic!("{name} not offered in {d:?}"));
            self.choose(c);
            d = self.decide();
        }
        if d.prompt.purpose == Purpose::OpeningHand && d.player == player {
            let done = offered(&d, Opt::Done);
            self.choose(done);
        }
    }

    /// Passes priority and answers every other decision with its first candidate until `stop`
    /// holds, and returns the decision it holds at.
    fn pass_until(&mut self, stop: impl Fn(&State, &Decision) -> bool) -> Decision {
        for _ in 0..400 {
            let d = self.decide();
            if stop(&self.s, &d) {
                return d;
            }
            let c = match d.kind {
                DecisionKind::Priority => offered(&d, Opt::Pass),
                _ => Choice(0),
            };
            self.choose(c);
        }
        panic!("never stopped");
    }
}

/// The choice of `d` that offers `opt`.
fn offered(d: &Decision, opt: Opt) -> Choice {
    (0..d.len() as u16)
        .map(Choice)
        .find(|&c| d.candidates.option(c) == Some(opt))
        .unwrap_or_else(|| panic!("{opt:?} not offered in {d:?}"))
}

/// Whether `d` is the active player's priority in `step` of turn `turn`.
fn at(s: &State, d: &Decision, turn: u16, step: TurnStep) -> bool {
    d.kind == DecisionKind::Priority && s.turn().number() == turn && s.turn().step() == step
}

#[test]
fn the_starting_player_is_asked_first_then_the_other() {
    let mut g = Opening::new();
    let first = g.keep_with([&[LEYLINE.name], &[LEYLINE.name]]);
    let (me, them) = g.seats();
    assert_eq!(first.prompt.purpose, Purpose::OpeningHand);
    assert_eq!(first.player, me);
    // Nothing has entered while the first player is asked, and the first turn has not begun.
    assert_eq!(g.s.turn().number(), 0);
    assert!(g.in_zone(me, Zone::Battlefield, LEYLINE.name).is_empty());
    g.take(first, me, &[LEYLINE.name]);
    let second = g.decide();
    assert_eq!(second.prompt.purpose, Purpose::OpeningHand);
    assert_eq!(second.player, them);
    g.take(second, them, &[LEYLINE.name]);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(g.s.turn().number(), 1);
    for player in [me, them] {
        assert_eq!(g.in_zone(player, Zone::Battlefield, LEYLINE.name).len(), 1);
        assert!(g.in_zone(player, Zone::Hand, LEYLINE.name).is_empty());
    }
}

#[test]
fn a_player_declines_one_action_and_takes_the_others_in_the_order_picked() {
    let mut g = Opening::new();
    let first = g.keep_with([&[LEYLINE.name, OTHER_LEYLINE.name, RELIC.name], &[]]);
    let (me, them) = g.seats();
    g.take(first, me, &[OTHER_LEYLINE.name, LEYLINE.name]);
    let d = g.decide();
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "the other player has nothing to ask"
    );
    let other = g.in_zone(me, Zone::Battlefield, OTHER_LEYLINE.name)[0];
    let leyline = g.in_zone(me, Zone::Battlefield, LEYLINE.name)[0];
    assert!(g.s.object(other).timestamp() < g.s.object(leyline).timestamp());
    assert_eq!(g.in_zone(me, Zone::Hand, RELIC.name).len(), 1);
    assert!(g.in_zone(me, Zone::Battlefield, RELIC.name).is_empty());
    assert!(g.in_zone(them, Zone::Battlefield, LEYLINE.name).is_empty());
}

#[test]
fn a_condition_on_who_starts_offers_the_action_to_one_seat_only() {
    let mut g = Opening::new();
    let first = g.keep_with([&[CAVERNS.name], &[CAVERNS.name, RESTART.name]]);
    let (me, them) = g.seats();
    // The starting player's copy is offered to nobody.
    assert_eq!(first.prompt.purpose, Purpose::OpeningHand);
    assert_eq!(first.player, them);
    let hand = g.s.hand_size(them);
    g.take(first, them, &[CAVERNS.name]);
    // The land is on the battlefield with its counter, and its owner exiles a card.
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Choose);
    assert_eq!(d.player, them);
    g.choose(Choice(0));
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    let caverns = g.in_zone(them, Zone::Battlefield, CAVERNS.name)[0];
    assert_eq!(g.s.counters(caverns).get(CounterKind::Luck), 1);
    assert_eq!(g.s.hand_size(them), hand - 2);
    assert_eq!(g.s.zone(ZoneKey::Of(them, Zone::Exile)).count(), 1);
    assert_eq!(g.in_zone(me, Zone::Hand, CAVERNS.name).len(), 1);
}

#[test]
fn two_legendary_copies_arrive_with_counters_and_the_legend_rule_waits_for_the_upkeep() {
    let mut g = Opening::new();
    let first = g.keep_with([&[RELIC.name, RELIC.name], &[LEYLINE.name]]);
    let (me, them) = g.seats();
    g.take(first, me, &[RELIC.name, RELIC.name]);
    // As the other player is asked, both copies are on the battlefield with their counters:
    // no state-based action is checked before the first turn.
    let second = g.decide();
    assert_eq!(second.player, them);
    let mut x = Scratch::new();
    let seen =
        crate::facade::turn::paused_step::replay_to_question(&g.s, &g.t, &mut x, None).unwrap();
    let relics: Vec<Slot> = fixture_slots(seen.in_zone(Zone::Battlefield))
        .filter(|&slot| seen.definition_name(&g.t, slot) == RELIC.name)
        .collect();
    assert_eq!(relics.len(), 2);
    for &relic in &relics {
        assert_eq!(seen.controller(relic), me);
        assert_eq!(seen.counters(relic).get(CounterKind::Luck), 1);
    }
    // The legend rule applies as the first turn's first priority comes. The two copies are
    // alike, so keeping either is one answer, which asks nothing.
    g.take(second, them, &[]);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(g.s.turn().number(), 1);
    let kept = g.in_zone(me, Zone::Battlefield, RELIC.name);
    assert_eq!(kept.len(), 1);
    assert_eq!(g.s.counters(kept[0]).get(CounterKind::Luck), 1);
    assert_eq!(g.in_zone(me, Zone::Graveyard, RELIC.name).len(), 1);
}

#[test]
fn a_revealed_card_fires_its_ability_at_its_owners_own_first_upkeep() {
    const START: i32 = 20;
    let mut g = Opening::new();
    let first = g.keep_with([&[REVEALER.name], &[REVEALER.name, REVEALER.name]]);
    let (me, them) = g.seats();
    g.take(first, me, &[REVEALER.name]);
    let second = g.decide();
    // The revealed card stays in hand, known to the other player.
    let mine = g.in_zone(me, Zone::Hand, REVEALER.name)[0];
    assert!(g.s.knows(them, mine));
    g.take(second, them, &[REVEALER.name, REVEALER.name]);
    let life = |g: &Opening, player: Seat| i32::from(g.s.player(player).life());
    g.pass_until(|s, d| at(s, d, 1, TurnStep::PrecombatMain));
    assert_eq!(life(&g, me), START + 1);
    assert_eq!(life(&g, them), START, "not at the starting player's upkeep");
    assert_eq!(g.s.delayed().len(), 2);
    g.pass_until(|s, d| at(s, d, 2, TurnStep::PrecombatMain));
    // Each revealed copy made its own ability.
    assert_eq!(life(&g, them), START + 2);
    assert_eq!(life(&g, me), START + 1);
}

#[test]
fn a_restarted_game_takes_the_actions_again_after_its_carried_cards_arrive() {
    let mut g = Opening::new();
    let first = g.keep_with([&[], &[]]);
    let (me, _) = g.seats();
    assert_eq!(
        first.kind,
        DecisionKind::Priority,
        "nobody has an action to take"
    );
    g.pass_until(|s, d| at(s, d, 1, TurnStep::PrecombatMain) && d.player == me);
    let land = g.in_zone(me, Zone::Library, LAND.name)[0];
    g.s.board().place(land, Zone::Battlefield).unwrap();
    let restart = g.give_hand(me, RESTART.name);
    let d = g.decide();
    g.choose(offered(
        &d,
        Opt::Cast {
            slot: restart,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    ));
    let first = g.pass_until(|_, d| d.kind != DecisionKind::Priority);
    assert_eq!(first.kind, DecisionKind::KeepOrMulligan);
    let first = g.keep_with([&[LEYLINE.name], &[]]);
    assert_eq!(first.prompt.purpose, Purpose::OpeningHand);
    assert_eq!(first.player, me);
    g.take(first, me, &[LEYLINE.name]);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    let carried = g.in_zone(me, Zone::Battlefield, LAND.name);
    assert_eq!(carried.len(), 1, "the carried land");
    let leyline = g.in_zone(me, Zone::Battlefield, LEYLINE.name)[0];
    assert!(g.s.object(carried[0]).timestamp() < g.s.object(leyline).timestamp());
}
