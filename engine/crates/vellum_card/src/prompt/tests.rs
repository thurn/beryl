use super::*;

#[test]
fn every_shape_has_a_purpose_and_names_are_distinct() {
    for &shape in Shape::ALL {
        assert!(
            Purpose::ALL.iter().any(|p| p.shape() == shape),
            "{shape:?} has no purpose"
        );
    }
    for (i, a) in Purpose::ALL.iter().enumerate() {
        assert!(Shape::ALL.contains(&a.shape()));
        let name = a.name();
        assert!(
            name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
            "{name} is not a lowercase name"
        );
        assert!(
            Purpose::ALL[i + 1..].iter().all(|b| b.name() != name),
            "{name} names two purposes"
        );
    }
}

#[test]
fn a_scry_is_one_record_through_its_run() {
    // The bottom's picks, then the top's: the same purpose, places and count throughout.
    let bottom = Prompt::new(Purpose::Scry)
        .count(3)
        .most(3)
        .places(Place::Bottom, Place::Top)
        .part(Part::First);
    let top = bottom.most(0).part(Part::Second);
    assert_eq!(bottom.shape(), Shape::Split);
    assert_eq!(
        (top.purpose, top.count, top.places),
        (bottom.purpose, 3, bottom.places)
    );
    assert!(bottom.places.iter().all(|p| p.ordered()));
    assert!(!Place::Hand.ordered());
}
