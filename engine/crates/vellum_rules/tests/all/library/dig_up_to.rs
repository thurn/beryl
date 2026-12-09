//! A look at the top cards of a library that puts up to a number of them back on top
//! (`top_optional`) and puts the rest on the bottom or into exile (`LibraryRest::Exile`).

use vellum_card::effect::build::{dig_up_to_top, you};
use vellum_card::{
    Ability, Amount, Cost, Effect, Filter, LibraryOrder, LibraryRest, Objects, Part, Place, Prompt,
    Purpose, Taken, Types, Zone as CardZone,
};
use vellum_kernel::two_player::TwoPlayerSeat as _;

use super::pick;
use crate::effects::{game_with_source, resolve};
use crate::events::put;
use crate::facade::Opt;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;

static LANDS: Objects = Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::Types(Types::LAND),
};
static CREATURES: Objects = Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::Types(Types::CREATURE),
};
static FOUR_EXILE: Effect =
    dig_up_to_top(you(), Amount::Fixed(4), Taken::None, 1, LibraryRest::Exile);
static FOUR_EXILE_ABILITY: Ability = Ability::activated(Cost::NONE).effect(&FOUR_EXILE);
static LANDS_BOTTOM: Effect = dig_up_to_top(
    you(),
    Amount::Count(&LANDS),
    Taken::None,
    1,
    LibraryRest::Bottom(LibraryOrder::Random),
);
static LANDS_BOTTOM_ABILITY: Ability = Ability::activated(Cost::NONE).effect(&LANDS_BOTTOM);
static CREATURES_EXILE: Effect = dig_up_to_top(
    you(),
    Amount::Count(&CREATURES),
    Taken::None,
    1,
    LibraryRest::Exile,
);
static CREATURES_EXILE_ABILITY: Ability = Ability::activated(Cost::NONE).effect(&CREATURES_EXILE);

/// The first card the pick offers, and the answer that picks it.
fn first_card(decision: &crate::facade::Decision) -> (Slot, u8) {
    let slot = decision.object_candidates().next().expect("a card to pick");
    (slot, 0)
}

#[test]
fn a_look_at_four_puts_up_to_one_back_and_exiles_the_rest() {
    let (t, start, mut x, p, source) = game_with_source();
    let looked: Vec<Slot> = start.library_cards_from_top(p).take(4).collect();
    let library = start.library(p).len();

    let whether = resolve(
        &t,
        &mut { start },
        &mut x,
        source,
        &FOUR_EXILE_ABILITY,
        &[],
        &[],
    )
    .expect("the look asks whether to put a card back");
    assert_eq!(
        whether.prompt,
        Prompt::new(Purpose::Look)
            .count(4)
            .most(1)
            .places(Place::Top, Place::Exile)
            .part(Part::Whether)
    );
    let yes = pick(&whether, Opt::Yes);
    let no = pick(&whether, Opt::No);

    // Put one back, exile three.
    let which = resolve(
        &t,
        &mut { start },
        &mut x,
        source,
        &FOUR_EXILE_ABILITY,
        &[],
        &[yes],
    )
    .expect("then which card");
    assert_eq!(which.prompt.part, Part::Pick);
    let (kept, at) = first_card(&which);
    let mut s = start;
    assert!(
        resolve(
            &t,
            &mut s,
            &mut x,
            source,
            &FOUR_EXILE_ABILITY,
            &[],
            &[yes, at]
        )
        .is_none()
    );
    assert_eq!(s.library_cards_from_top(p).next(), Some(kept));
    assert_eq!(s.library(p).len(), library - 3);
    for &slot in looked.iter().filter(|&&slot| slot != kept) {
        assert_eq!(s.object(slot).zone(), Zone::Exile);
        assert!(
            s.knows(p.opponent(), slot),
            "the other seat sees an exiled card"
        );
    }
    assert!(
        !s.knows(p.opponent(), kept),
        "the other seat never sees the card put back"
    );

    // Put none back, exile four.
    let mut s = start;
    assert!(resolve(&t, &mut s, &mut x, source, &FOUR_EXILE_ABILITY, &[], &[no]).is_none());
    assert_eq!(s.library(p).len(), library - 4);
    for &slot in &looked {
        assert_eq!(s.object(slot).zone(), Zone::Exile);
        assert!(s.knows(p.opponent(), slot));
    }
}

#[test]
fn a_look_of_an_amount_puts_up_to_one_on_top_and_the_rest_on_the_bottom() {
    let (t, mut start, mut x, p, source) = game_with_source();
    for _ in 0..2 {
        put(&t, &mut start, &mut x, p, "Test Land");
    }
    x.events.drain();
    let n = (start.battlefield().iter())
        .filter(|&&slot| start.types(&t, slot).contains(Types::LAND))
        .count();
    assert!(n >= 3 && n != 4, "{n} lands");
    let looked: Vec<Slot> = start.library_cards_from_top(p).take(n).collect();
    let library = start.library(p).len();

    let whether = resolve(
        &t,
        &mut { start },
        &mut x,
        source,
        &LANDS_BOTTOM_ABILITY,
        &[],
        &[],
    )
    .expect("the look asks whether to put a card back");
    assert_eq!(usize::from(whether.prompt.count), n);
    assert_eq!(whether.prompt.places, [Place::Top, Place::Bottom]);
    let yes = pick(&whether, Opt::Yes);
    let which = resolve(
        &t,
        &mut { start },
        &mut x,
        source,
        &LANDS_BOTTOM_ABILITY,
        &[],
        &[yes],
    )
    .expect("then which card");
    let (kept, at) = first_card(&which);
    let mut s = start;
    assert!(
        resolve(
            &t,
            &mut s,
            &mut x,
            source,
            &LANDS_BOTTOM_ABILITY,
            &[],
            &[yes, at]
        )
        .is_none()
    );
    assert_eq!(s.library(p).len(), library);
    assert_eq!(s.library_cards_from_top(p).next(), Some(kept));
    let mut bottom: Vec<Slot> = s.library(p)[..n - 1].to_vec();
    let mut rest: Vec<Slot> = looked.into_iter().filter(|&slot| slot != kept).collect();
    bottom.sort_unstable();
    rest.sort_unstable();
    assert_eq!(bottom, rest, "the rest are the bottom cards of the library");
}

#[test]
fn a_look_at_zero_cards_asks_nothing() {
    let (t, start, mut x, p, source) = game_with_source();
    assert!(
        !(start.battlefield().iter()).any(|&slot| start.types(&t, slot).contains(Types::CREATURE))
    );
    let mut s = start;
    assert!(
        resolve(
            &t,
            &mut s,
            &mut x,
            source,
            &CREATURES_EXILE_ABILITY,
            &[],
            &[]
        )
        .is_none()
    );
    assert_eq!(s.library(p), start.library(p));
}
