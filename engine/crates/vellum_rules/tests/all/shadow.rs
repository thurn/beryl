use vellum_card::{CardDef, Face, Keywords, Types, definition::Shape};
use vellum_kernel::format::Format;

use crate::facade::combat::can_block;
use crate::facade::ids::Seat;
use crate::facade::state::TurnStep;
use crate::facade::{CardTable, GameTable, Profile, Scratch, State};

use super::LAND;
use super::events::{BEAR, put};

const fn creature(name: &'static str) -> CardDef {
    // A test definition needs a static face so the table can retain it.
    CardDef {
        name,
        shape: Shape::Single,
        faces: &[],
        tokens: &[],
    }
}

const fn face(keywords: Keywords) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static SHADOW: CardDef = CardDef {
    faces: &[face(Keywords::SHADOW)],
    ..creature("Test Shadow")
};
static SHADOW_FLYER: CardDef = CardDef {
    faces: &[face(Keywords::SHADOW.union(Keywords::FLYING))],
    ..creature("Test Shadow Flyer")
};
static SHADOW_REACH: CardDef = CardDef {
    faces: &[face(Keywords::SHADOW.union(Keywords::REACH))],
    ..creature("Test Shadow Reach")
};
static FLYER: CardDef = CardDef {
    faces: &[face(Keywords::FLYING)],
    ..creature("Test Flyer")
};

static CARDS: CardTable =
    CardTable::new(&[&LAND, &BEAR, &SHADOW, &SHADOW_FLYER, &SHADOW_REACH, &FLYER]);

#[test]
fn shadow_blocks_in_both_directions_and_combines_with_flying() {
    let deck = [
        (1, "Test Bear"),
        (1, "Test Shadow"),
        (1, "Test Shadow Flyer"),
        (1, "Test Shadow Reach"),
        (1, "Test Flyer"),
        (9, "Test Land"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::DeclareBlockers);
    let mut x = Scratch::new();
    let bear = put(&t, &mut s, &mut x, Seat::P0, "Test Bear");
    let shadow = put(&t, &mut s, &mut x, Seat::P0, "Test Shadow");
    let shadow_flyer = put(&t, &mut s, &mut x, Seat::P0, "Test Shadow Flyer");
    let ground_blocker = put(&t, &mut s, &mut x, Seat::P1, "Test Bear");
    let shadow_blocker = put(&t, &mut s, &mut x, Seat::P1, "Test Shadow");
    let flyer = put(&t, &mut s, &mut x, Seat::P1, "Test Flyer");
    let reach = put(&t, &mut s, &mut x, Seat::P1, "Test Shadow Reach");
    for attacker in [bear, shadow, shadow_flyer] {
        s.declare_attacker(s.permanent_at(attacker).unwrap(), Seat::P1);
    }
    assert!(can_block(&s, &t, ground_blocker, bear));
    assert!(!can_block(&s, &t, shadow_blocker, bear));
    assert!(!can_block(&s, &t, ground_blocker, shadow));
    assert!(can_block(&s, &t, shadow_blocker, shadow));
    assert!(!can_block(&s, &t, flyer, shadow_flyer));
    assert!(!can_block(&s, &t, shadow_blocker, shadow_flyer));
    assert!(can_block(&s, &t, reach, shadow_flyer));
}
