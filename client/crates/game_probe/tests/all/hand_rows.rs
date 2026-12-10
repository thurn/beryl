//! A phone hand too large for one row keeps the viewer's piles and visible hand cards reachable.

use game_table::table::Place;
use kit_frame::frame::Role;
use kit_probe::agent::checks::reachable;
use kit_scene::hit::uncovered;
use vellum_protocol::protocol::{Side, ZoneName};
use vellum_protocol::testing::ViewBuilder;

use crate::table_compact::{
    card_faults, cards_at, compact_sizes, compact_window, frame_in, uneven,
};

#[test]
fn a_hand_of_several_rows_leaves_the_viewers_piles_in_view() {
    let mut windows: Vec<_> = compact_sizes()
        .into_iter()
        .map(|(width, height)| compact_window(width, height))
        .collect();
    windows.push(uneven(393.0, 759.0));
    for count in [6, 7, 8, 9, 14, 30] {
        let mut view = ViewBuilder::new();
        for index in 0..count {
            view.card(ZoneName::Hand, Side::YOU, &format!("Card {index}"));
        }
        for index in 0..3 {
            view.card(ZoneName::Library, Side::YOU, &format!("Library {index}"));
            view.card(
                ZoneName::Graveyard,
                Side::YOU,
                &format!("Graveyard {index}"),
            );
        }
        for &window in &windows {
            let size = window.size;
            let label = format!("{count} cards at {}x{}", size.width, size.height);
            let frame = frame_in(window, &view);
            assert_eq!(
                card_faults(&frame, window, reachable),
                Vec::<String>::new(),
                "{label}"
            );
            let hand = cards_at(
                &frame,
                Place::Card {
                    zone: ZoneName::Hand,
                    side: Side::YOU,
                    row: None,
                },
            );
            assert!(!hand.is_empty(), "{label}");
            for zone in [ZoneName::Library, ZoneName::Graveyard] {
                let place = Place::Card {
                    zone,
                    side: Side::YOU,
                    row: None,
                }
                .into();
                assert!(
                    frame.resolved.iter().enumerate().any(|(index, element)| {
                        element.role == Role::Pile
                            && element.place == place
                            && uncovered(&frame, u32::try_from(index).unwrap()).is_some()
                    }),
                    "{label}: {zone:?} has a visible target"
                );
            }
        }
    }
}
