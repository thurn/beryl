//! Which cards counter the spell they target, as the engine knows it
//! ([`Ability::takes_target`]), against their Oracle text: the fact is read from effect
//! data or declared beside a Rust body, and a body nothing declares for would aim at the
//! viewer's own spell unasked (UI Conventions, exception 7).

use vellum_card_store::STORE;
use vellum_cards::{CARDS, names};
use vellum_engine::card::{Ability, Behavior, FaceIx, SpecIx, Takes};

/// Whether `ability` counters what is chosen for one of its targets.
fn counters(ability: &Ability) -> bool {
    if let Some(modal) = ability.modes() {
        return modal.modes.iter().any(|mode| counters(&mode.ability()));
    }
    (0..ability.targets().len()).any(|target| {
        let target = u8::try_from(target).expect("a few targets");
        ability.takes_target(SpecIx::new(target), Takes::Counter)
    })
}

#[test]
fn a_card_counters_its_target_exactly_where_its_text_says_so() {
    let (mut read, mut declared) = (Vec::new(), Vec::new());
    for card in CARDS.cards() {
        let record = STORE.card(card.name).expect("a record for every card");
        // The back of a double-faced token is the initiative's rules, which another definition has.
        let printed_faces = if record.layout == "double_faced_token" {
            &record.faces[..1]
        } else {
            &record.faces[..]
        };
        assert_eq!(
            card.printed_face_ixs().count(),
            printed_faces.len(),
            "{}",
            card.name
        );
        let mut printed_counters = false;
        for (index, printed) in card.printed_face_ixs().zip(printed_faces) {
            let text = printed.oracle_text.as_deref().unwrap_or_default();
            let says = text.to_lowercase().contains("counter target");
            printed_counters |= says;
            let face = card.face(index);
            let countering: Vec<&Ability> = face.abilities.iter().filter(|a| counters(a)).collect();
            assert_eq!(!countering.is_empty(), says, "{}: {text:?}", printed.name);
            for ability in countering {
                match ability.body() {
                    Behavior::Data(_) => read.push(card.name),
                    Behavior::Custom(_) => declared.push(card.name),
                }
            }
        }
        if card.shape.has_fuse() {
            // The combined spell has both halves' rules text and no separate Oracle record.
            assert_eq!(
                card.face(FaceIx::FUSED).abilities.iter().any(counters),
                printed_counters,
                "{} cast fused",
                card.name
            );
        }
    }
    // Every card of the pool that counters says so as data: none declares it beside a body.
    assert!(read.contains(&names::COUNTERSPELL), "{read:?}");
    assert!(read.contains(&names::MANA_DRAIN), "{read:?}");
    assert!(declared.is_empty(), "{declared:?}");
}
