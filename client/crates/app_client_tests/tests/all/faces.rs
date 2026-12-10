//! Card faces: the client lists the match's faces from the card records it is given, and draws
//! each card from its face's layer once the face has arrived (docs/vellum-3d.md, "Card faces").

use app_client::Input;
use app_client::{Client, Config};
use game_probe::agent::blank_cards;
use game_table::faces::{CARD_BACK, FaceList};
use kit_frame::frame::{Frame, Material, Role, TextureArray};
use kit_probe::agent::{Context, Rule};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{AssetReady, FaceId, FaceSize, Insets, Lifecycle, Size, Tier};
use vellum_card_records::{CardRecords, TokenMakers, card_records_among};
use vellum_protocol::protocol::{Side, StackItem, ZoneName};
use vellum_protocol::script::Reset;
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, script};

const SIZE: Size = Size {
    width: 1440.0,
    height: 900.0,
};

/// The sample view, with both seats' cards, and the card records of every name it shows.
fn sample() -> (ViewBuilder, CardRecords) {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let view = builder.build();
    let names = view.objects.iter().filter_map(|o| o.name.as_deref());
    let records = card_records_among(names, TokenMakers::NONE);
    (builder, records)
}

/// A client given the sample's card records and view, and then `faces`.
fn client(faces: impl FnOnce(&FaceList) -> Vec<AssetReady>) -> Client {
    let (builder, records) = sample();
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: SIZE,
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Cards(Box::new(records)));
    for ready in faces(client.faces()) {
        client.handle(Input::Device(DeviceInput::Assets(ready)));
    }
    client.handle(Input::Update(Box::new(builder.update())));
    client
}

fn board(face: FaceId, layer: u16) -> AssetReady {
    AssetReady::Face {
        face,
        size: FaceSize::Board,
        layer,
    }
}

/// The face layer of each card named `name`, and how many card draw records sample `layer`.
fn layers(frame: &Frame, name: &str, layer: u16) -> (Vec<Option<u16>>, usize) {
    let faces: Vec<_> = frame
        .resolved
        .iter()
        .filter(|r| r.role == Role::Card && frame.name(r.name) == name)
        .map(|r| r.face)
        .collect();
    assert!(!faces.is_empty(), "the frame draws no {name}");
    let draws = frame
        .draws
        .iter()
        // An opaque card's soft edge is a second record of the card material; count the faces.
        .filter(|d| d.material == Material::Card as u8 && !d.is_edge_only() && d.layer == layer)
        .count();
    (faces, draws)
}

fn blank(frame: &Frame) -> Vec<String> {
    let context = Context {
        size_class: crate::REGULAR,
        audit: crate::test_data::data().audit,
        checks: crate::test_data::data()
            .profiles
            .for_size_class(crate::REGULAR)
            .checks,
        size: SIZE,
        safe_area: Insets::default(),
        at: 0,
    };
    blank_cards(frame, &context)
        .iter()
        .inspect(|fault| assert_eq!(fault.rule, Rule::BlankCard))
        .map(|fault| fault.elements[0].locator.clone())
        .collect()
}

#[test]
fn a_face_that_has_not_arrived_leaves_its_cards_on_layer_zero_and_blank() {
    let mut client = client(|_| Vec::new());
    let frame = client.frame(0);
    let (faces, _) = layers(frame, "Island", 0);
    assert!(faces.iter().all(Option::is_none));
    let cards = frame
        .resolved
        .iter()
        .filter(|r| r.role == Role::Card)
        .count();
    assert_eq!(
        layers(frame, "Island", 0).1,
        cards,
        "every card is drawn from layer 0"
    );
    assert!(
        blank(frame)
            .iter()
            .any(|locator| locator.contains("Island"))
    );
}

#[test]
fn a_face_arriving_gives_its_cards_that_layer() {
    let mut client = client(|list| vec![board(list.find("Island").unwrap(), 7)]);
    let frame = client.frame(0);
    let (faces, draws) = layers(frame, "Island", 7);
    assert!(faces.iter().all(|&face| face == Some(7)), "{faces:?}");
    assert_eq!(draws, faces.len(), "each Island is drawn from layer 7");
    let blank = blank(frame);
    assert!(!blank.iter().any(|locator| locator.contains("Island")));
    assert!(
        !blank.is_empty(),
        "the faces that have not arrived are still blank"
    );
}

#[test]
fn no_card_is_blank_once_every_face_has_arrived() {
    let mut client = client(|list| list.all_ready().collect());
    assert_eq!(blank(client.frame(0)), Vec::<String>::new());
}

/// The names of the cards `frame` draws face up, each once, in the order first drawn.
fn drawn_names(frame: &Frame) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for resolved in frame.resolved.iter().filter(|r| r.role == Role::Card) {
        let name = frame.name(resolved.name);
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

#[test]
fn low_memory_forgets_full_size_faces_and_keeps_the_tier_at_baseline() {
    let mut client = client(|_| Vec::new());
    let names = drawn_names(client.frame(0));
    assert!(names.len() >= 3, "the sample draws three cards: {names:?}");
    let faces: Vec<FaceId> = names[..3]
        .iter()
        .map(|name| client.faces().find(name).expect("a drawn card has a face"))
        .collect();
    for (layer, &face) in (10..).zip(&faces) {
        client.handle(Input::Device(DeviceInput::Assets(board(face, layer))));
    }
    for (layer, &face) in (0..).zip(&faces[..2]) {
        client.handle(Input::Device(DeviceInput::Assets(AssetReady::Face {
            face,
            size: FaceSize::Full,
            layer,
        })));
    }
    assert_eq!(client.face_layers().full_layer_of(faces[1]), Some(1));
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    assert_eq!(client.tier(), Tier::Enhanced);

    client.handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::LowMemory)));
    let layers_of = |client: &Client, face| {
        let layers = client.face_layers();
        (layers.board_layer_of(face), layers.full_layer_of(face))
    };
    for (layer, &face) in (10..).zip(&faces) {
        assert_eq!(layers_of(&client, face), (Some(layer), None));
    }
    assert_eq!(client.tier(), Tier::Baseline);
    let frame = client.frame(1);
    for (layer, name) in (10..).zip(&names[..2]) {
        let (drawn, records) = layers(frame, name, layer);
        assert!(
            drawn.iter().all(|&face| face == Some(layer)),
            "{name}: {drawn:?}"
        );
        assert!(
            records >= drawn.len(),
            "each {name} is drawn from layer {layer}"
        );
    }

    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    assert_eq!(
        client.tier(),
        Tier::Baseline,
        "the tier stays Baseline after low memory"
    );
}

#[test]
fn an_ability_on_the_stack_has_a_plate_face_of_its_own_beside_its_source_s() {
    let records = card_records_among(
        ["Snapcaster Mage", "Teferi, Time Raveler"],
        TokenMakers::NONE,
    );
    let list = FaceList::from_records(&records);
    let snapcaster = list.find("Snapcaster Mage").unwrap();
    let plate = list
        .plate("Snapcaster Mage", None, true, 0)
        .expect("its trigger has a plate");
    assert_ne!(plate, snapcaster);
    let listed = list.get(plate).unwrap();
    assert_eq!(listed.image, list.get(snapcaster).unwrap().image);
    assert!(listed.plate.as_ref().unwrap().rules.starts_with("When"));
    // A plate is found by its kind and its place among that kind's paragraphs.
    assert!(list.plate("Snapcaster Mage", None, false, 0).is_none());
    assert!(list.plate("Teferi, Time Raveler", None, false, 1).is_some());
    assert!(list.plate("Teferi, Time Raveler", None, false, 2).is_none());
}

/// Whether each card draw record of `frame` samples the full-size array, and its layer.
fn card_draws(frame: &Frame) -> Vec<(bool, u16)> {
    (frame.draws.iter())
        .filter(|d| d.material == Material::Card as u8)
        .map(|d| (d.flags & 0b11 == TextureArray::FullFaces as u8, d.layer))
        .collect()
}

#[test]
fn hand_and_stack_cards_draw_their_full_frame_and_permanents_their_battlefield_frame() {
    // The web interface draws the full frame, with the cost, type line and rules text, in the
    // hand and on the stack, and the battlefield frame on the battlefield (`Card.tsx`). A face's
    // board-size picture is the battlefield frame, so the hand and the stack ask for full size.
    let mut client = client(|list| list.all_ready().collect());
    client.frame(0);
    let wanted: Vec<FaceId> = client.wanted_faces().collect();
    let find = |client: &Client, name| client.faces().find(name).unwrap();
    assert_eq!(wanted.first(), Some(&CARD_BACK), "{wanted:?}");
    // The host's asset workers keep these faces' full-size layers while they are shown.
    assert_eq!(client.shown_full_faces(), wanted.as_slice());
    for name in ["Lightning Bolt", "Counterspell", "Memory Lapse", "Plains"] {
        assert!(wanted.contains(&find(&client, name)), "{name}: {wanted:?}");
    }
    for name in ["Serra Angel", "Pacifism", "Brainstorm"] {
        assert!(!wanted.contains(&find(&client, name)), "{name}: {wanted:?}");
    }
    assert_eq!(
        wanted[1],
        find(&client, "Lightning Bolt"),
        "the stack is asked for before the hand"
    );
    let full: Vec<(FaceId, u16)> = wanted.iter().copied().zip(100..).collect();
    for &(face, layer) in &full {
        client.handle(Input::Device(DeviceInput::Assets(AssetReady::Face {
            face,
            size: FaceSize::Full,
            layer,
        })));
    }
    let draws = card_draws(client.frame(1));
    let full_layer = |name| {
        full.iter()
            .find(|(f, _)| *f == find(&client, name))
            .unwrap()
            .1
    };
    for name in ["Lightning Bolt", "Counterspell"] {
        assert!(
            draws.contains(&(true, full_layer(name))),
            "{name} is drawn from its full-size layer: {draws:?}"
        );
    }
    let angel = find(&client, "Serra Angel");
    assert!(
        draws.contains(&(false, angel.0)),
        "Serra Angel is drawn from its board-size layer: {draws:?}"
    );
}

/// A trigger on the stack whose words are not a paragraph of its source's printed text of their
/// own, such as the delayed trigger that Teferi, Hero of Dominaria's +1 creates, has no plate
/// face, so the table draws it with its source's face. The client asked only for plate faces at
/// full size, so on the desktop that trigger stayed drawn from its source's board-size face,
/// enlarged to the stack's size, and looked blurry. The face it is drawn with must be the one
/// asked for at full size, and it must then be drawn from the full-size array.
#[test]
fn a_trigger_with_no_plate_face_is_drawn_from_its_source_s_full_size_face() {
    let name = "Teferi, Hero of Dominaria";
    let mut builder = ViewBuilder::new();
    let teferi = builder.card(ZoneName::Battlefield, Side::YOU, name).slot;
    let mut update = builder.update();
    update.view.stack.push(StackItem::Ability {
        source: Some(teferi),
        ability: 0,
        granted: false,
        name: name.to_owned(),
        triggered: true,
        taps_to_pay: None,
        chapter: None,
        crew: None,
        cycling: false,
        nth: 0,
        text: None,
        controller: Side::YOU,
        manual: None,
        targets: Vec::new(),
        x: 0,
        count: 1,
    });
    // A view's stack names no ability, so its number comes from the script.
    update.view.script = Some(script(
        Some(Reset { abilities: vec![1] }),
        Vec::new(),
        Vec::new(),
    ));
    let records = card_records_among([name], TokenMakers::NONE);
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: SIZE,
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Cards(Box::new(records)));
    let ready: Vec<AssetReady> = client.faces().all_ready().collect();
    for ready in ready {
        client.handle(Input::Device(DeviceInput::Assets(ready)));
    }
    client.handle(Input::Update(Box::new(update)));
    let face = client.faces().find(name).unwrap();
    assert!(
        client.faces().plate(name, None, true, 0).is_none(),
        "the trigger has no plate face"
    );
    client.frame(0);
    let wanted: Vec<FaceId> = client.wanted_faces().collect();
    assert_eq!(
        wanted,
        [CARD_BACK, face],
        "the faces asked for at full size"
    );
    for (face, layer) in wanted.into_iter().zip(100..) {
        client.handle(Input::Device(DeviceInput::Assets(AssetReady::Face {
            face,
            size: FaceSize::Full,
            layer,
        })));
    }
    let draws = card_draws(client.frame(1));
    assert!(
        draws.contains(&(true, 101)),
        "the trigger is drawn from its source's full-size layer: {draws:?}"
    );
}
