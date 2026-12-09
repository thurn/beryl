//! Face IDs and ability plates at the boundary between the table and the asset workers.

use game_table::faces::{CARD_BACK, FaceList, PrintedText};
use vellum_card_records::{CardRecordsRequest, TokenMakers, card_records};
use vellum_host::match_faces;
use vellum_protocol::card_records::{CARD_BACK_ID, CardRecords};

#[test]
fn each_triggered_and_activated_paragraph_of_a_card_has_a_plate_face() {
    let records = card_records(
        &CardRecordsRequest {
            names: [
                "Island",
                "Snapcaster Mage",
                "Teferi, Time Raveler",
                "Remote Isle",
            ]
            .map(str::to_owned)
            .to_vec(),
        },
        TokenMakers::NONE,
    );
    let list = FaceList::from_records(&records);
    let faces = match_faces(&list);
    let plates = |name: &str| -> Vec<(bool, String)> {
        let source = list.find(name).unwrap();
        faces
            .faces
            .iter()
            .filter_map(|f| f.plate.as_ref())
            .filter(|plate| plate.source == source && !plate.choice)
            .map(|plate| (plate.triggered, plate.rules.clone()))
            .collect()
    };
    // Island's "({T}: Add {U}.)" is reminder text, which says no ability of its own.
    assert_eq!(plates("Island"), []);
    let snapcaster = plates("Snapcaster Mage");
    assert_eq!(snapcaster.len(), 1, "{snapcaster:?}");
    assert!(snapcaster[0].0 && snapcaster[0].1.starts_with("When"));
    // Teferi's static ability has no plate; its two loyalty abilities do.
    let teferi = plates("Teferi, Time Raveler");
    assert_eq!(teferi.len(), 2, "{teferi:?}");
    assert!(teferi.iter().all(|(triggered, _)| !triggered));
    assert!(teferi[0].1.starts_with("+1:"));
    let choice = list.choice_plate("Teferi, Time Raveler", None, 0).unwrap();
    let choice = faces.get(choice).unwrap();
    let plate = choice.plate.as_ref().unwrap();
    assert_eq!(plate.rules, teferi[0].1);
    assert!(plate.choice);
    // Cycling says its cost and colon only in its reminder text. It is the land's second
    // activated ability, after "{T}: Add {U}.", as the session numbers the choice to cycle.
    let isle = plates("Remote Isle");
    assert_eq!(isle.len(), 2, "{isle:?}");
    assert!(isle[1].1.starts_with("Cycling"));
    let cycle = list.choice_plate("Remote Isle", None, 1).unwrap();
    assert_eq!(
        faces.get(cycle).unwrap().plate.as_ref().unwrap().rules,
        isle[1].1
    );
    // Each plate face is a picture of its own in the compressed cache.
    let mut keys: Vec<&str> = faces.faces.iter().map(|f| f.key.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), faces.faces.len());
}

#[test]
fn the_host_keeps_face_indices_and_cache_keys_when_preparing_a_gallery() {
    let rules = "When this enters, draw a card.";
    let mut list = FaceList::from_records(&CardRecords::none());
    list.add_preview(
        "Preview",
        "U",
        PrintedText {
            rules: Some(rules.to_owned()),
            ..PrintedText::default()
        },
    );
    list.add_plates();
    let faces = match_faces(&list);

    let back = faces.get(CARD_BACK).unwrap();
    assert_eq!(back.scan, format!("/backs/large/0/a/{CARD_BACK_ID}.jpg"));
    assert_eq!(back.key, format!("back-{CARD_BACK_ID}"));
    let source = list.find("Preview").unwrap();
    let preview = faces.get(source).unwrap();
    assert_eq!(preview.scan, "gallery/Preview");
    assert_eq!(preview.key, "Preview-front");
    let plate = faces
        .get(list.plate("Preview", None, true, 0).unwrap())
        .unwrap();
    assert_eq!(plate.name, "Preview");
    assert_eq!(plate.scan, preview.scan);
    assert_eq!(plate.key, "Preview-front-plate-tu-a75b0d1b");
    assert_eq!(plate.plate.as_ref().unwrap().source, source);
}

/// A level bar's plate, which the level chooser and the bar's ability on the stack show, says
/// the bar and what the level gives, up to the next bar, once a view says which paragraphs are
/// the Class's bars (`ObjectView::class_bars`). The client reads no rules text to find them.
#[test]
fn a_level_bars_plate_says_its_whole_level_once_a_view_names_the_bars() {
    use vellum_protocol::protocol::{LevelBar, Side, ZoneName};
    use vellum_protocol::testing::ViewBuilder;

    const CLASS: &str = "Stormchaser's Talent";
    let records = card_records(
        &CardRecordsRequest {
            names: vec![CLASS.to_owned()],
        },
        TokenMakers::NONE,
    );
    let mut list = FaceList::from_records(&records);
    let rules = |list: &FaceList, nth: u8| {
        let face = list.plate(CLASS, None, false, nth).unwrap();
        let plate = list.faces()[usize::from(face.0)].plate.clone().unwrap();
        let choice = list.choice_plate(CLASS, None, nth).unwrap();
        let choice = list.faces()[usize::from(choice.0)].plate.clone().unwrap();
        assert_eq!(choice.rules, plate.rules);
        plate.rules
    };
    assert_eq!(rules(&list, 0), "{3}{U}: Level 2");
    let mut view = ViewBuilder::new();
    view.card(ZoneName::Battlefield, Side::You, CLASS)
        .class_bars = vec![LevelBar { level: 2, nth: 0 }, LevelBar { level: 3, nth: 1 }];
    let view = view.build();
    assert!(list.sync_view(&view));
    assert_eq!(
        rules(&list, 0),
        "{3}{U}: Level 2\nWhen this Class becomes level 2, return target instant or sorcery \
         card from your graveyard to your hand."
    );
    assert_eq!(
        rules(&list, 1),
        "{5}{U}: Level 3\nWhenever you cast an instant or sorcery spell, create a 1/1 blue and \
         red Otter creature token with prowess."
    );
    // A second view of the same Class adds no faces.
    assert!(!list.sync_view(&view));
}
