//! Triggers on a card arriving in or leaving a graveyard ([`TriggerEvent::PutIntoGraveyard`],
//! [`TriggerEvent::LeavesGraveyard`]), shown with test cards: one that triggers as it is put
//! into its owner's graveyard from their library, as Narcomoeba does; one that triggers from
//! anywhere, as Emrakul, the Aeons Torn does; a permanent that triggers as a card leaves its
//! controller's graveyard, as Murktide Regent does; and a card in a graveyard that sees
//! every other card arrive.

use vellum_card::Duration;
use vellum_card::effect::build::{gain_life, return_to_battlefield, you};

use super::begin;
use super::events::{find, put, resolve_all};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, AbilityIx, CardDef, Effect, Face, Objects, Players, Replacement, Subject, Trigger,
    TriggerEvent, Types,
};
use crate::facade::filter::Filter;
use crate::facade::fixed::Full;
use crate::facade::ids::Seat;
use crate::facade::layout::{Large, Layout};
use crate::facade::replacement::event::{self, Entry, Reason, Sink};
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "When this card is put into your graveyard from your library, return it to the
/// battlefield."
static MOEBA: CardDef = CardDef {
    name: "Test Moeba",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(2),
        abilities: &[Ability::triggered(&Trigger::put_into_graveyard(
            Players::You,
            Some(Zone::Library),
        ))
        .in_graveyard()
        .effect(&return_to_battlefield(Objects::This))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "When this card is put into a graveyard from anywhere, you gain 1 life."
static TITAN: CardDef = CardDef {
    name: "Test Titan",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(15),
        toughness: Some(15),
        abilities: &[
            Ability::triggered(&Trigger::put_into_graveyard(Players::EachPlayer, None))
                .in_graveyard()
                .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Whenever a card leaves your graveyard, you gain 1 life."
static WATCHER: CardDef = CardDef {
    name: "Test Watcher",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        abilities: &[
            Ability::triggered(&Trigger::leaves_graveyard(Players::You, Filter::Any))
                .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "When this card leaves your graveyard, you gain 1 life", which looks back in time to see
/// itself leave (CR 603.10a).
static GHOST: CardDef = CardDef {
    name: "Test Ghost",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(
            &Trigger::of(TriggerEvent::LeavesGraveyard, Subject::This).whose(Players::You),
        )
        .in_graveyard()
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Whenever another card is put into a graveyard from anywhere, you gain 1 life", from the
/// graveyard.
static COLLECTOR: CardDef = CardDef {
    name: "Test Collector",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(
            &Trigger::of(
                TriggerEvent::PutIntoGraveyard { from: None },
                Subject::Another(Filter::Any),
            )
            .whose(Players::EachPlayer),
        )
        .in_graveyard()
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "When this creature enters, until end of turn, whenever a creature enters, you gain 1
/// life."
static HERALD: CardDef = CardDef {
    name: "Test Herald",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[
            Ability::triggered(&Trigger::ENTERS).effect(&Effect::GrantTrigger {
                ability: AbilityIx::new(1),
            }),
            Ability::triggered(
                &Trigger::of(
                    TriggerEvent::Enters,
                    Subject::A(Filter::Types(Types::CREATURE)),
                )
                .until(Duration::EndOfTurn),
            )
            .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If a card would be put into a graveyard from anywhere, exile it instead."
static REST: CardDef = CardDef {
    name: "Test Rest",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND, &MOEBA, &TITAN, &WATCHER, &GHOST, &COLLECTOR, &REST, &HERALD,
]);

const DECK: &Decklist = &[
    (4, "Test Moeba"),
    (4, "Test Titan"),
    (2, "Test Watcher"),
    (2, "Test Ghost"),
    (2, "Test Collector"),
    (2, "Test Rest"),
    (2, "Test Herald"),
    (22, "Test Land"),
];

/// A game in the starting player's first main phase.
fn game() -> (GameTable, State, Seat, Scratch) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().starting_player();
    (t, s, p, Scratch::new())
}

/// Moves the object in `slot` to `to` with no event, as a test arranges a position.
fn place<L: Layout>(s: &mut State<L>, slot: L::Slot, to: Zone) {
    s.move_object(&mut Sink::off(), slot, to, Place::Top)
        .unwrap();
}

/// A copy of `name` of `player`'s, placed in `zone` with no event.
fn card_in(
    t: &GameTable,
    s: &mut State,
    player: Seat,
    name: &str,
    zone: Zone,
) -> crate::facade::ids::Slot {
    let slot = find(s, t, player, name);
    place(s, slot, zone);
    slot
}

/// Moves `slot` to `to` through the zone-change pipeline, for `reason`.
fn move_to(
    t: &GameTable,
    s: &mut State,
    x: &mut Scratch,
    slot: crate::facade::ids::Slot,
    to: Zone,
    reason: Reason,
) {
    event::move_one(s, t, &mut x.events, slot, to, reason).unwrap();
}

#[test]
fn a_milled_card_triggers_its_own_put_into_your_graveyard_from_your_library() {
    let (t, mut s, p, mut x) = game();
    let milled = card_in(&t, &mut s, p, "Test Moeba", Zone::Library);
    move_to(&t, &mut s, &mut x, milled, Zone::Graveyard, Reason::Mill);
    assert_eq!(s.triggers().len(), 1);
    let trigger = s.triggers()[0];
    assert_eq!(trigger.of.source, Some(s.object_ref(milled)));
    assert_eq!(trigger.of.controller.seat(), p);
    // Discarded, it is put into the graveyard from the hand, not the library.
    let discarded = card_in(&t, &mut s, p, "Test Moeba", Zone::Hand);
    move_to(
        &t,
        &mut s,
        &mut x,
        discarded,
        Zone::Graveyard,
        Reason::Discard,
    );
    assert_eq!(
        s.triggers().len(),
        1,
        "a discarded card is not put in from the library"
    );
}

#[test]
fn a_card_put_into_a_graveyard_from_any_zone_triggers_from_anywhere() {
    let (t, mut s, p, mut x) = game();
    let from_library = card_in(&t, &mut s, p, "Test Titan", Zone::Library);
    move_to(
        &t,
        &mut s,
        &mut x,
        from_library,
        Zone::Graveyard,
        Reason::Mill,
    );
    assert_eq!(s.triggers().len(), 1, "from the library");
    let from_hand = card_in(&t, &mut s, p, "Test Titan", Zone::Hand);
    move_to(
        &t,
        &mut s,
        &mut x,
        from_hand,
        Zone::Graveyard,
        Reason::Discard,
    );
    assert_eq!(s.triggers().len(), 2, "from the hand, as it is discarded");
    let from_stack = card_in(&t, &mut s, p, "Test Titan", Zone::Stack);
    move_to(
        &t,
        &mut s,
        &mut x,
        from_stack,
        Zone::Graveyard,
        Reason::Counter,
    );
    assert_eq!(s.triggers().len(), 3, "from the stack");
    let from_battlefield = put(&t, &mut s, &mut x, p, "Test Titan");
    move_to(
        &t,
        &mut s,
        &mut x,
        from_battlefield,
        Zone::Graveyard,
        Reason::Destroy,
    );
    assert_eq!(s.triggers().len(), 4, "from the battlefield");
    // A card put into exile is put into no graveyard.
    let exiled = card_in(&t, &mut s, p.opponent(), "Test Titan", Zone::Hand);
    move_to(&t, &mut s, &mut x, exiled, Zone::Exile, Reason::Exile);
    assert_eq!(s.triggers().len(), 4);
}

#[test]
fn a_move_into_a_graveyard_replaced_by_exile_triggers_nothing() {
    let (t, mut s, p, mut x) = game();
    put(&t, &mut s, &mut x, p, "Test Rest");
    let milled = card_in(&t, &mut s, p, "Test Moeba", Zone::Library);
    move_to(&t, &mut s, &mut x, milled, Zone::Graveyard, Reason::Mill);
    let titan = put(&t, &mut s, &mut x, p, "Test Titan");
    move_to(&t, &mut s, &mut x, titan, Zone::Graveyard, Reason::Destroy);
    assert_eq!(s.object(milled).zone(), Zone::Exile);
    assert_eq!(s.object(titan).zone(), Zone::Exile);
    assert!(s.triggers().is_empty());
}

#[test]
fn a_card_leaving_your_graveyard_by_exile_cast_or_return_to_hand_triggers() {
    let (t, mut s, p, mut x) = game();
    put(&t, &mut s, &mut x, p, "Test Watcher");
    let exiled = card_in(&t, &mut s, p, "Test Land", Zone::Graveyard);
    move_to(&t, &mut s, &mut x, exiled, Zone::Exile, Reason::Exile);
    assert_eq!(s.triggers().len(), 1, "exiled");
    let cast = card_in(&t, &mut s, p, "Test Titan", Zone::Graveyard);
    move_to(&t, &mut s, &mut x, cast, Zone::Stack, Reason::Cast);
    assert_eq!(s.triggers().len(), 2, "cast");
    let returned = card_in(&t, &mut s, p, "Test Land", Zone::Graveyard);
    move_to(&t, &mut s, &mut x, returned, Zone::Hand, Reason::Effect);
    assert_eq!(s.triggers().len(), 3, "returned to its owner's hand");
    // A card leaving an opponent's graveyard leaves none of its controller's.
    let theirs = card_in(&t, &mut s, p.opponent(), "Test Land", Zone::Graveyard);
    move_to(&t, &mut s, &mut x, theirs, Zone::Exile, Reason::Exile);
    assert_eq!(s.triggers().len(), 3);
    assert!(s.triggers().iter().all(|tr| tr.of.controller.seat() == p));
}

/// Matched before the card moves (CR 603.10a), a card that triggers as it leaves its
/// graveyard sees itself leave, though its ability works only in a graveyard.
#[test]
fn a_card_that_triggers_as_it_leaves_your_graveyard_looks_back_at_itself() {
    let (t, mut s, p, mut x) = game();
    let ghost = card_in(&t, &mut s, p, "Test Ghost", Zone::Graveyard);
    move_to(&t, &mut s, &mut x, ghost, Zone::Exile, Reason::Exile);
    assert_eq!(s.triggers().len(), 1);
    // In a library it is in no graveyard, and leaving the library triggers nothing.
    let unseen = card_in(&t, &mut s, p, "Test Ghost", Zone::Library);
    move_to(&t, &mut s, &mut x, unseen, Zone::Exile, Reason::Exile);
    assert_eq!(s.triggers().len(), 1);
}

const MANY: &Decklist = &[(1, "Test Collector"), (59, "Test Land")];

/// Mills sixty cards at once, thirty from each player's library, with a card in a graveyard
/// that sees each arrive: sixty triggers, or `Full` where the layout has no room for them
/// (E3).
fn mill_sixty<L: Layout>() -> (State<L>, Result<(), Full>) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [MANY, MANY]).unwrap();
    let mut s = State::<L>::deal(&t, 1, Profile::EXACT).unwrap();
    let collector = find(&s, &t, Seat::P0, "Test Collector");
    place(&mut s, collector, Zone::Graveyard);
    let mut milled = Bitboard::EMPTY;
    for p in [Seat::P0, Seat::P1] {
        // Lands only: another Collector milled would see the rest arrive too.
        let lands = s.library(p).iter().copied();
        let lands = lands.filter(|&slot| s.definition_name(&t, slot) == "Test Land");
        let top = lands.take(30);
        milled = top.fold(milled, |all, slot| all | Bitboard::single(slot));
    }
    assert_eq!(milled.count(), 60);
    let mut sink = Sink::off();
    let result = event::move_batch(
        &mut s,
        &t,
        &mut sink,
        milled,
        Zone::Graveyard,
        Reason::Mill,
        Entry::default(),
    );
    (s, result)
}

#[test]
fn sixty_cards_milled_at_once_trigger_a_card_in_the_graveyard_sixty_times() {
    let (small, result) = mill_sixty::<crate::facade::layout::Small>();
    assert!(
        result.is_err() || small.triggers().len() == 60,
        "sixty triggers in Small, or a clean Full"
    );
    let (large, result) = mill_sixty::<Large>();
    result.unwrap();
    assert_eq!(large.triggers().len(), 60);
}

/// In the shared-deck format a card in the shared graveyard has no owner, and "your
/// graveyard" is read for the player who put it there, so the ability triggers once.
#[test]
fn in_the_shared_deck_format_a_milled_card_with_no_owner_triggers_once() {
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [DECK, &[]]).unwrap();
    let mut s = State::<crate::facade::layout::Small>::deal(&t, 7, Profile::EXACT).unwrap();
    let moeba =
        crate::fixture_slots(s.zone(crate::facade::state::ZoneKey::Of(Seat::P0, Zone::Library)))
            .find(|&slot| s.definition_name(&t, slot) == "Test Moeba")
            .expect("a Moeba in the shared library");
    let mut sink = Sink::off();
    let milled = Bitboard::single(moeba);
    event::move_batch_by(
        &mut s,
        &t,
        &mut sink,
        Seat::P1,
        milled,
        Zone::Graveyard,
        Reason::Mill,
        Entry::default(),
    )
    .unwrap();
    assert!(
        !s.has_owner(moeba),
        "a card in the shared graveyard has no owner"
    );
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].of.controller.seat(), Seat::P1);
}

/// In the shared-deck format, destroying, sacrificing, state-based actions, and resolving from
/// the stack all move cards into the shared graveyard without naming a taker, and a
/// `PutIntoGraveyard` ability still triggers once for the player who controlled the object.
#[test]
fn in_the_shared_deck_format_non_taken_moves_into_graveyard_trigger_once() {
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [DECK, &[]]).unwrap();
    let mut s = State::<crate::facade::layout::Small>::deal(&t, 7, Profile::EXACT).unwrap();
    let titans: Vec<_> =
        crate::fixture_slots(s.zone(crate::facade::state::ZoneKey::Of(Seat::P0, Zone::Library)))
            .filter(|&slot| s.definition_name(&t, slot) == "Test Titan")
            .take(4)
            .collect();
    let mut sink = Sink::off();
    let enter = |s: &mut State, sink: &mut Sink, slot, owner, controller| {
        let entry = Entry {
            controller,
            ..Entry::default()
        };
        event::move_batch_by(
            s,
            &t,
            sink,
            owner,
            Bitboard::single(slot),
            Zone::Battlefield,
            Reason::Effect,
            entry,
        )
        .unwrap();
    };

    // Destroyed permanent whose owner (P0) differs from its controller (P1): triggers for P1.
    enter(&mut s, &mut sink, titans[0], Seat::P0, Some(Seat::P1));
    let destroyed = Bitboard::single(titans[0]);
    event::move_batch(
        &mut s,
        &t,
        &mut sink,
        destroyed,
        Zone::Graveyard,
        Reason::Destroy,
        Entry::default(),
    )
    .unwrap();
    assert!(!s.has_owner(titans[0]));
    assert_eq!(s.triggers().len(), 1, "destroyed permanent");
    assert_eq!(s.triggers()[0].of.controller.seat(), Seat::P1);

    // Sacrificed permanent controlled by P0: triggers for P0.
    enter(&mut s, &mut sink, titans[1], Seat::P0, None);
    event::move_one(
        &mut s,
        &t,
        &mut sink,
        titans[1],
        Zone::Graveyard,
        Reason::Sacrifice,
    )
    .unwrap();
    assert!(!s.has_owner(titans[1]));
    assert_eq!(s.triggers().len(), 2, "sacrificed permanent");
    assert_eq!(s.triggers()[1].of.controller.seat(), Seat::P0);

    // State-based action putting a permanent controlled by P1 into the shared graveyard.
    enter(&mut s, &mut sink, titans[2], Seat::P1, None);
    event::move_state_based(
        &mut s,
        &t,
        &mut sink,
        Bitboard::single(titans[2]),
        Bitboard::EMPTY,
    )
    .unwrap();
    assert!(!s.has_owner(titans[2]));
    assert_eq!(s.triggers().len(), 3, "state-based action");
    assert_eq!(s.triggers()[2].of.controller.seat(), Seat::P1);

    // Spell leaving the stack (e.g. resolving or countered) for the shared graveyard.
    event::move_one_by(
        &mut s,
        &t,
        &mut sink,
        Seat::P1,
        titans[3],
        Zone::Stack,
        Reason::Cast,
    )
    .unwrap();
    event::move_one(
        &mut s,
        &t,
        &mut sink,
        titans[3],
        Zone::Graveyard,
        Reason::Resolve,
    )
    .unwrap();
    assert!(!s.has_owner(titans[3]));
    assert_eq!(s.triggers().len(), 4, "resolved from the stack");
    assert_eq!(s.triggers()[3].of.controller.seat(), Seat::P1);
}

/// A delayed ability that waits for a creature to enter is offered every event, and a card
/// discarded or put into a graveyard is no creature entering: the matcher reads the zone the
/// event moves the object to, not only the kind it was offered as.
#[test]
fn a_delayed_enters_ability_ignores_a_creature_card_put_into_a_graveyard() {
    let (t, mut s, p, mut x) = game();
    put(&t, &mut s, &mut x, p, "Test Herald");
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.delayed().len(), 1);
    let discarded = card_in(&t, &mut s, p, "Test Moeba", Zone::Hand);
    move_to(
        &t,
        &mut s,
        &mut x,
        discarded,
        Zone::Graveyard,
        Reason::Discard,
    );
    let milled = card_in(&t, &mut s, p, "Test Watcher", Zone::Library);
    move_to(&t, &mut s, &mut x, milled, Zone::Graveyard, Reason::Mill);
    assert!(s.triggers().is_empty());
    put(&t, &mut s, &mut x, p, "Test Watcher");
    assert_eq!(s.triggers().len(), 1, "a creature entering");
}
