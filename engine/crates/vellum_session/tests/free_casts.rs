//! A card cast without paying its mana cost under a rule, as Omniscience gives: the click on
//! the card casts it free where paying could change nothing, and opens the choice between
//! the ways where it could.

use crate::play::Play;

use vellum_cards::names::{
    ELITE_SPELLBINDER, OMNISCIENCE, PLAINS, PRISMATIC_ENDING, SNAPCASTER_MAGE,
};
use vellum_engine::TurnStep;
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::prompt::ShapeBody;
use vellum_session::protocol::{Candidate, CastingName, Side, ZoneName};

/// The human's main phase with Omniscience, three untapped Plains and an opponent's creature.
const BASE: Scenario = Scenario::new("free cast")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(
        P0,
        &[
            Permanent::new(OMNISCIENCE),
            Permanent::new(PLAINS),
            Permanent::new(PLAINS),
            Permanent::new(PLAINS),
        ],
    )
    .permanents(P1, &[Permanent::new(SNAPCASTER_MAGE)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A creature with no {X} reads nothing about the mana spent: one click casts it without
/// paying (the game then plays on until it resolves), and the three Plains stay untapped.
#[test]
fn a_spell_that_reads_no_mana_is_cast_free_by_one_click() {
    let mut play = Play::scenario(&BASE.hand(P0, &[ELITE_SPELLBINDER]));
    let card = play.named(ELITE_SPELLBINDER, ZoneName::Hand, Side::You)[0];
    let paid = (play.decision().candidates.iter())
        .filter(|c| matches!(&c.option, Candidate::Cast { slot, .. } if *slot == card));
    assert_eq!(paid.count(), 2, "the engine offers paying and not paying");
    assert_eq!(play.on(card), None, "the click answers with no choice");
    assert_eq!(
        play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::You)
            .len(),
        1
    );
    let untapped = (play.view.objects.iter())
        .filter(|o| o.name.as_deref() == Some(PLAINS) && o.zone == ZoneName::Battlefield)
        .all(|o| !o.tapped);
    assert!(untapped, "no mana was paid");
}

/// A spell with {X} in its cost and one that reads the colors spent are not settled by the
/// free cast: the choice opens with "Cast With" over "Alternate Cost" on the free way.
#[test]
fn a_spell_that_reads_mana_offers_both_ways() {
    let mut play = Play::scenario(&BASE.hand(P0, &[PRISMATIC_ENDING]));
    let card = play.named(PRISMATIC_ENDING, ZoneName::Hand, Side::You)[0];
    assert!(play.on(card).is_some(), "the choice among the ways opens");
    let ShapeBody::Mode { displays, .. } = &play.decision().prompt.body else {
        panic!("expected the ways");
    };
    let caption = displays
        .iter()
        .flat_map(|d| &d.captions)
        .find(|c| (c.casting.as_ref()).is_some_and(|c| c.kind == CastingName::WithoutPaying))
        .expect("a caption on the free way");
    assert_eq!(crate::common::english(&caption.heading), "Cast With");
    assert_eq!(crate::common::english(&caption.name), "Alternate Cost");
}
