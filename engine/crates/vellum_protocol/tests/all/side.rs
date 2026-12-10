use vellum_protocol::protocol::{CardHandling, Side};

#[test]
fn side_round_trips_through_serde() {
    for (index, text) in [(0, "\"you\""), (1, "\"opponent\""), (3, "\"opponent-3\"")] {
        let side = Side::new(index);
        assert_eq!(serde_json::to_string(&side).unwrap(), text);
        assert_eq!(serde_json::from_str::<Side>(text).unwrap(), side);
    }
    assert_eq!(Side::YOU.index(), 0);
    assert_eq!(Side::OPPONENT.index(), 1);
    assert!(serde_json::from_str::<Side>("\"opponent-1\"").is_err());
    assert!(serde_json::from_str::<Side>("\"opponent-x\"").is_err());
}

#[test]
fn a_recording_written_with_two_sides_still_loads() {
    // The shape a view recorded before `Side` became a position has: a bare `"opponent"`.
    let handling: CardHandling =
        serde_json::from_str(r#"{"zone":"hand","side":"opponent"}"#).unwrap();
    assert_eq!(
        handling,
        CardHandling::Hand {
            side: Side::OPPONENT
        }
    );
}
