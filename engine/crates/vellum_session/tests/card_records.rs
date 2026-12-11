use std::collections::BTreeSet;

use vellum_card::definition::Shape;
use vellum_card::{
    Castings, Colors, FaceIx, ManaCost, Subtype, Subtypes, Supertypes, Types, Words, mana,
};
use vellum_card_store::STORE;
use vellum_cards::{CARDS, names, tokens};
use vellum_engine::{Observation, Seat};
use vellum_scenario::prelude::ME;
use vellum_scenario::{Action, Live, P0, Scenario};
use vellum_session::card_records::{
    CARD_BACK_ID, CardRecords, CardRecordsRequest, NAMELESS_TOKEN_ID, card_records,
    card_records_among, fixture_message, token_printing_key, token_record_key,
};
use vellum_session::ipc::FixtureMessage;
use vellum_session::protocol::{Keyword, Moment, StopsSetting, player_view};
use vellum_session::{GameUpdate, SessionId};

/// Every name the engine gives a face, token or emblem: the names the UI asks for.
fn engine_names() -> Vec<&'static str> {
    let mut defs: Vec<_> = CARDS.cards().to_vec();
    let mut i = 0;
    while i < defs.len() {
        for &token in defs[i].tokens {
            if !defs.iter().any(|d| std::ptr::eq(*d, token)) {
                defs.push(token);
            }
        }
        i += 1;
    }
    let mut names: Vec<_> = defs
        .iter()
        .flat_map(|d| d.face_ixs().map(|f| d.face_name(f)))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The UI draws a card, token or emblem by the name the engine gives it, a face's name
/// (`ui/src/cards.ts`): the store must answer each.
#[test]
fn every_face_token_and_emblem_name_is_in_the_card_store() {
    let names = engine_names();
    let found = card_records(
        &CardRecordsRequest {
            names: names.iter().map(|&n| n.to_owned()).collect(),
        },
        &CARDS,
    );
    let missing: Vec<_> = names
        .into_iter()
        .filter(|n| !found.cards.contains_key(*n) && !found.tokens.contains_key(*n))
        .collect();
    assert!(
        missing.is_empty(),
        "not in data/card-store.tsv (run `just cards`): {missing:?}"
    );
}

/// The card back served is the one the store's cards have.
#[test]
fn the_card_back_is_the_one_cards_in_the_store_have() {
    assert_eq!(
        STORE.card("Island").unwrap().card_back_id.as_deref(),
        Some(CARD_BACK_ID)
    );
}

/// The art of a token with no name is a Copy token's.
#[test]
fn the_nameless_token_is_a_copy_token_in_the_store() {
    let copies = STORE.tokens("Copy");
    assert!(copies.iter().any(|t| t.scryfall_id == NAMELESS_TOKEN_ID));
    let found = card_records(&CardRecordsRequest { names: Vec::new() }, &CARDS);
    assert!(
        found
            .nameless_token
            .contains("/art_crop/front/6/8/6870a2af-")
    );
}

#[test]
fn compiled_faces_have_their_printed_characteristics() {
    let split = CARDS.get(names::FIRE_ICE).unwrap();
    assert_eq!(split.shape, Shape::Split { fuse: false });
    for (index, name, cost, colors) in [
        (FaceIx::FRONT, "Fire", mana("{1}{R}"), Colors::RED),
        (FaceIx::BACK, "Ice", mana("{1}{U}"), Colors::BLUE),
    ] {
        let face = split.face(index);
        assert_eq!(face.name, name);
        assert_eq!(face.cost, cost, "{name}");
        assert_eq!(face.types, Types::INSTANT, "{name}");
        assert_eq!(face.colors, colors, "{name}");
    }

    let adeline = CARDS.get(names::ADELINE_RESPLENDENT_CATHAR).unwrap();
    let face = adeline.front();
    assert_eq!(face.name, adeline.name);
    assert_eq!(face.cost, mana("{1}{W}{W}"));
    assert_eq!(face.supertypes, Supertypes::LEGENDARY);
    assert_eq!(face.types, Types::CREATURE);
    assert_eq!(
        face.subtypes.read(&Words::NONE),
        Subtypes::of(&[Subtype::Human, Subtype::Knight]),
    );
    assert_eq!(face.colors, Colors::WHITE);
    // The ability sets Adeline's power during play. The printed star starts at zero.
    assert_eq!((face.power, face.toughness), (Some(0), Some(4)));

    // The store also has a 0/1 Human with the same name. Adeline links to a 1/1.
    let [human] = adeline.tokens else {
        panic!("expected Adeline's Human token");
    };
    let face = human.front();
    assert_eq!(face.name, tokens::HUMAN_TOKEN);
    assert_eq!(face.cost, ManaCost::NONE);
    assert_eq!(face.types, Types::CREATURE);
    assert_eq!(
        face.subtypes.read(&Words::NONE),
        Subtypes::of(&[Subtype::Human])
    );
    assert_eq!(face.colors, Colors::WHITE);
    assert_eq!((face.power, face.toughness), (Some(1), Some(1)));
}

/// A view and its recording distinguish the 1/1 green Insect from the 2/1 white flying
/// Insects on the same battlefield.
#[test]
fn a_token_is_the_printing_its_card_makes() {
    const SWARM: &str = names::SCUTE_SWARM;
    const OVERLORD: &str = names::OVERLORD_OF_THE_MISTMOORS;
    const FOREST: &str = names::FOREST;
    let scenario = Scenario::new("two kinds of Insect token")
        .battlefield(
            P0,
            &[
                SWARM,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
            ],
        )
        .hand(P0, &[OVERLORD, FOREST]);
    let mut game = Live::new(&CARDS, &scenario).unwrap();
    for action in [
        Action::Cast {
            player: P0,
            card: OVERLORD,
            face: FaceIx::FRONT,
            costs: Castings::only(0),
        },
        Action::Resolve,
        Action::Resolve,
        ME.plays(FOREST),
        Action::Resolve,
    ] {
        game.act(action).unwrap();
    }

    let name = tokens::INSECT_TOKEN;
    for viewer in [Seat::P0, Seat::P1] {
        let view = player_view(
            game.table(),
            Observation::new(game.state(), viewer),
            Moment::Playing,
            StopsSetting::SMART,
            &[],
        );
        let insects: Vec<_> = view
            .objects
            .iter()
            .filter(|object| object.token && object.name.as_deref() == Some(name))
            .collect();
        assert_eq!(insects.len(), 3);
        let keys: Vec<_> = insects
            .iter()
            .map(|object| {
                object
                    .token_printing
                    .as_deref()
                    .expect("the Insect has a printing")
            })
            .collect();
        let message = FixtureMessage::game_update(&GameUpdate {
            session: SessionId(1),
            view: view.clone(),
        });
        let FixtureMessage::Response { value, .. } = fixture_message(&[message], &CARDS) else {
            panic!("the recording has no card records");
        };
        let recorded: CardRecords = serde_json::from_value(value).unwrap();
        let requested = card_records(
            &CardRecordsRequest {
                names: keys.iter().map(|key| (*key).to_owned()).collect(),
            },
            &CARDS,
        );

        for (insect, key) in insects.iter().zip(keys) {
            let flying = insect.keywords.contains(&Keyword::Flying);
            let (maker, power, color, rules) = if flying {
                (OVERLORD, "2", "W", "Flying")
            } else {
                (SWARM, "1", "G", "")
            };
            let link = STORE
                .card(maker)
                .unwrap()
                .tokens
                .into_iter()
                .find(|link| link.name == name)
                .unwrap();
            let entry = &requested.tokens[key];
            let face = &entry.faces[0];
            assert_eq!(entry.scryfall_id, link.scryfall_id);
            assert_eq!(face.power.as_deref(), Some(power));
            assert_eq!(face.toughness.as_deref(), Some("1"));
            assert_eq!(face.colors, [color]);
            assert_eq!(face.oracle_text.as_deref().unwrap_or_default(), rules);
            assert_eq!(recorded.tokens[key], *entry);
        }
        assert_eq!(requested.tokens.len(), 2);
    }
}

/// Every linked printing of an implemented token can be requested by its exact key.
#[test]
fn implemented_token_printings_are_in_the_card_store() {
    let mut keys = BTreeSet::new();
    for maker in CARDS.cards() {
        for &token in maker.tokens {
            let Some(record) = STORE.card(maker.face_name(FaceIx::FRONT)) else {
                continue;
            };
            if let Some(link) = record.tokens.iter().find(|link| link.name == token.name) {
                assert!(
                    token_record_key(&CARDS, token).is_some(),
                    "{} by {}",
                    token.name,
                    maker.name
                );
                keys.insert(token_printing_key(&link.name, &link.scryfall_id));
            }
        }
    }
    let found = card_records(
        &CardRecordsRequest {
            names: keys.iter().cloned().collect(),
        },
        &CARDS,
    );
    assert!(keys.len() > 5, "few linked token printings: {keys:?}");
    assert_eq!(found.tokens.into_keys().collect::<BTreeSet<_>>(), keys);
}

#[test]
fn a_fixture_s_strings_find_the_names_among_them() {
    let found = card_records_among(
        ["Island", "Main phase", "Island", "Samurai Token", ""],
        &CARDS,
    );
    assert_eq!(found.cards.keys().collect::<Vec<_>>(), ["Island"]);
    assert_eq!(found.tokens.keys().collect::<Vec<_>>(), ["Samurai Token"]);
}

#[test]
fn requests_keep_the_asked_name_for_case_insensitive_card_matches() {
    let records = card_records(
        &CardRecordsRequest {
            names: vec!["insectile aberration".to_owned(), "constructor".to_owned()],
        },
        &CARDS,
    );
    let card = &records.cards["insectile aberration"];
    assert_eq!(card.faces[1].name, "Insectile Aberration");
    assert!(!records.cards.contains_key("constructor"));
    assert!(!records.tokens.contains_key("constructor"));
}

/// A Goblin made by the Goblin Lair room of Lost Mine of Phandelver is shown with the Goblin
/// printing that dungeon links, not as a token with no art.
#[test]
fn a_dungeon_room_s_token_has_its_printing() {
    const ACERERAK: &str = names::ACERERAK_THE_ARCHLICH;
    let choose = |name| {
        ME.answers(
            vellum_engine::DecisionKind::Mode,
            vellum_scenario::Pick::Named { name },
        )
    };
    let scenario = Scenario::new("a Goblin from a dungeon room")
        .battlefield(P0, &[names::SWAMP; 12])
        .hand(P0, &[ACERERAK])
        .library(P0, &[names::ISLAND; 4])
        .interaction(&[ACERERAK]);
    let mut game = Live::new(&CARDS, &scenario).unwrap();
    let cast = ME.casts(ACERERAK);
    for action in [
        cast,
        Action::Resolve,
        Action::Resolve,
        choose(names::LOST_MINE_OF_PHANDELVER),
        Action::Resolve,
        ME.done_picking(),
        cast,
        Action::Resolve,
        Action::Resolve,
        choose("Goblin Lair"),
        Action::Resolve,
    ] {
        game.act(action).unwrap();
    }
    let view = player_view(
        game.table(),
        Observation::new(game.state(), Seat::P0),
        Moment::Playing,
        StopsSetting::SMART,
        &[],
    );
    let goblin = view
        .objects
        .iter()
        .find(|object| object.token && object.name.as_deref() == Some("Goblin Token"))
        .expect("the room made a Goblin");
    let link = STORE
        .card(names::LOST_MINE_OF_PHANDELVER)
        .unwrap()
        .tokens
        .into_iter()
        .find(|link| link.name == "Goblin Token")
        .unwrap();
    assert_eq!(
        goblin.token_printing.as_deref(),
        Some(token_printing_key(&link.name, &link.scryfall_id).as_str())
    );
}
