use vellum_card_records::{CardRecordsRequest, TokenMakers, card_records};
use vellum_protocol::prompt::MsgText;
// The table's deterministic action generator, compiled into this test as the table's own tests
// compile it. A Cargo feature that only this dev-dependency turned on made `cargo test` and the
// checks' `vellum_cli` build compile the table and everything above it twice.
#[allow(dead_code, reason = "each test uses part of the generator")]
#[path = "../../vellum_table/src/testing.rs"]
mod testing;
use testing::{CORE, Generator};
use vellum_protocol::protocol::{
    Counter, FaceName, PowerToughness, RowName, Side, StackItem, Status, Step, TablePhase,
    ZoneName, ZoneRef,
};
use vellum_protocol::script::{Arrow, Subject};
use vellum_table::action::{Destination, Portion, Position, Selection};
use vellum_table::state::{
    Arrow as TableArrow, ArrowKind, ArrowTarget, Assist, Card, Face, Object, ObjectId, Phase, Row,
    Zone,
};
use vellum_table::{Action, Chance, Change, Log, Refusal, Seat, Table};
use vellum_table_session::publication::{PublishedTable, SeatPublication};

const HOST: Seat = Seat(0);
const GUEST: Seat = Seat(1);

fn add(table: &mut Table, id: u32, name: &str, zone: Zone, known_to: &[Seat]) -> ObjectId {
    let id = ObjectId(id);
    let mut object = Object::new(id, Card::Named(name.into()), HOST, zone);
    object.known_to = known_to.to_vec();
    Change::Create { object, index: 0 }.perform(table);
    id
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one fixture verifies every zone from both seats"
)]
fn both_seats_get_ordered_piles_and_relative_table_state() {
    let mut table = Table::new(2);
    let bottom = add(&mut table, 1, "Island", Zone::Library(HOST), &[]);
    let top = add(&mut table, 2, "Plains", Zone::Library(HOST), &[HOST]);
    let hand = add(&mut table, 3, "Ponder", Zone::Hand(GUEST), &[GUEST]);
    let graveyard = add(&mut table, 4, "Opt", Zone::Graveyard(HOST), &[HOST, GUEST]);
    let exile = add(&mut table, 5, "Consider", Zone::Exile(HOST), &[HOST, GUEST]);
    let sideboard = add(&mut table, 6, "Negate", Zone::Sideboard(HOST), &[HOST]);
    let land = add(&mut table, 7, "Island", Zone::Battlefield, &[HOST, GUEST]);
    let creature = add(
        &mut table,
        8,
        "Savannah Lions",
        Zone::Battlefield,
        &[HOST, GUEST],
    );
    let spell = add(&mut table, 9, "Counterspell", Zone::Stack, &[HOST, GUEST]);
    let permanent = table.objects.get_mut(&creature).unwrap();
    permanent.tapped = true;
    permanent.token = true;
    permanent.damage = 1;
    permanent.note = Some("untap next turn".into());
    permanent.stats = Some((5, 3));
    permanent.attached_to = Some(land);
    permanent.row = Row::Others;
    permanent.counters = vec![
        ("+1/+1".into(), 300),
        ("charge".into(), 2),
        ("custom".into(), 1),
    ];
    table.active = GUEST;
    table.turn = 4;
    table.phase = Phase::SecondMain;
    table.players[0].life = 12;
    table.players[0].counters = ["W", "U", "B", "R", "G", "C", "energy"]
        .into_iter()
        .enumerate()
        .map(|(n, name)| (name.into(), n as i32 + 1))
        .collect();
    table.assists[0] = vec![Assist::Combat];
    table.always_reveal_top.push(GUEST);
    table.lent_zones.push((Zone::Hand(HOST), GUEST));
    table.lent_zones.push((Zone::Library(HOST), GUEST));
    table.arrows.push(TableArrow {
        from: creature,
        to: ArrowTarget::Player(GUEST),
        by: HOST,
        kind: ArrowKind::Attack,
    });
    let mut log = Log::new(&table);
    log.apply(
        &mut table,
        HOST,
        &Action::Marker {
            selection: Selection {
                objects: vec![creature],
                zone: Zone::Battlefield,
            },
            text: "An ability".into(),
        },
        &mut Chance::fresh(1),
    )
    .unwrap();

    for seat in [HOST, GUEST] {
        let publication = SeatPublication::new(&table, &log, seat).unwrap();
        let view = publication.view();
        let slot = |id| publication.slot(id).unwrap();
        let object = |id| {
            view.objects
                .iter()
                .find(|object| object.slot == slot(id))
                .unwrap()
        };
        let manual = view.table.as_ref().unwrap();
        let (host, host_piles, guest_piles, guest_side) = if seat == HOST {
            (
                view.players.you(),
                &manual.orders.you,
                &manual.orders.opponent,
                Side::OPPONENT,
            )
        } else {
            (
                view.players.at(Side::OPPONENT),
                &manual.orders.opponent,
                &manual.orders.you,
                Side::YOU,
            )
        };
        assert_eq!(view.status, Status::Free);
        assert_eq!(view.turn.active, guest_side);
        assert_eq!(
            (view.turn.number, view.turn.own_number, view.turn.step),
            (4, 2, Step::PostcombatMain)
        );
        assert_eq!(manual.phase, TablePhase::SecondMain);
        assert_eq!(manual.seats, 2);
        assert_eq!(manual.seat.unwrap_or_default(), seat.0);
        assert_eq!(manual.top_revealed, seat == GUEST);
        assert_eq!(manual.manual_stats, [slot(creature)]);
        assert_eq!(host.life, 12);
        assert_eq!(
            [
                host.mana.white,
                host.mana.blue,
                host.mana.black,
                host.mana.red,
                host.mana.green,
                host.mana.colorless
            ],
            [1, 2, 3, 4, 5, 6]
        );
        assert_eq!(host.named_counters[0].name, "energy");
        assert_eq!(host.library, [slot(bottom), slot(top)]);
        assert_eq!(host.graveyard, [slot(graveyard)]);
        assert_eq!(host_piles.exile, [slot(exile)]);
        assert_eq!(host_piles.sideboard, [slot(sideboard)]);
        assert_eq!(guest_piles.hand, [slot(hand)]);
        assert_eq!(object(hand).zone_side, Some(guest_side));
        assert_eq!(object(hand).name.is_some(), seat == GUEST);
        assert_eq!(object(top).name.is_some(), seat == HOST);
        assert_eq!(object(sideboard).name.is_some(), seat == HOST);
        assert!(object(bottom).name.is_none());
        assert_eq!(view.battlefield, [slot(creature), slot(land)]);
        assert_eq!(object(land).pinned, Some(RowName::Lands));
        let permanent = object(creature);
        assert_eq!(permanent.pinned, Some(RowName::Others));
        assert_eq!(permanent.attached_to, Some(slot(land)));
        assert!(permanent.token && permanent.tapped);
        assert_eq!(permanent.damage, 1);
        assert_eq!(permanent.pt.unwrap().power, 305);
        assert_eq!(permanent.counters[0].kind, Counter::PlusOne);
        assert_eq!(permanent.counters[1].kind, Counter::Charge);
        assert_eq!(permanent.named_counters[0].name, "custom");
        assert_eq!(permanent.note.as_deref(), Some("untap next turn"));
        assert_eq!(view.stack[0], StackItem::spell(slot(spell)));
        assert!(
            matches!(&view.stack[1], StackItem::Ability { source: Some(source), name, text: Some(text), .. }
            if *source == slot(creature) && name == "Savannah Lions" && text == "An ability")
        );
        assert_eq!(manual.arrows[0].to, Subject::Player { player: guest_side });
        assert_eq!(manual.arrows[0].arrow, Arrow::Attack);
        assert_eq!(manual.arrows[0].own, seat == HOST);
        assert_eq!(manual.assists.combat, seat == HOST);
        assert_eq!(
            manual.log[0].by,
            if seat == HOST { "You" } else { "Seat 1" }
        );
        assert_eq!(
            vellum_words::Words::english().format(&manual.log[0].text),
            "Put an ability on the stack."
        );
        if seat == GUEST {
            assert_eq!(
                manual.acting,
                [
                    ZoneRef {
                        side: Side::OPPONENT,
                        zone: ZoneName::Hand
                    },
                    ZoneRef {
                        side: Side::OPPONENT,
                        zone: ZoneName::Library
                    },
                ],
            );
        } else {
            assert!(manual.acting.is_empty());
        }
        let action = |id| {
            manual
                .object_actions
                .iter()
                .find(|entry| entry.subject == Subject::Object { slot: slot(id) })
        };
        assert!(
            action(bottom).is_some(),
            "the card back is usable in a lent library"
        );
        assert_eq!(action(sideboard).is_some(), seat == HOST);
        assert!(manual.object_actions.iter().any(|entry| entry.subject
            == Subject::Ability {
                id: view.stack[1].marker_id().unwrap()
            }));
    }
}

#[test]
fn manual_commands_follow_the_visible_face_and_keep_exact_base_stats() {
    let mut table = Table::new(2);
    let known = &[HOST, GUEST];
    let aura = add(&mut table, 1, "Skin Invasion", Zone::Battlefield, known);
    let facedown = add(&mut table, 2, "Skin Invasion", Zone::Battlefield, &[HOST]);
    table.objects.get_mut(&facedown).unwrap().face = Face::Down;
    let transformed = add(&mut table, 3, "Skin Invasion", Zone::Battlefield, known);
    let creature = table.objects.get_mut(&transformed).unwrap();
    creature.face = Face::Back;
    creature.stats = Some((i32::MAX, 3));
    creature.counters = vec![("+1/+1".into(), 1)];
    let saga = add(
        &mut table,
        4,
        "Kumano Faces Kakkazan",
        Zone::Battlefield,
        known,
    );
    let custom = ObjectId(5);
    Change::Create {
        object: Object::new(
            custom,
            Card::Custom {
                name: "Skin Invasion".into(),
                types: "Token Creature — Insect".into(),
                colors: vec![],
                stats: Some((2, 3)),
            },
            HOST,
            Zone::Battlefield,
        ),
        index: 0,
    }
    .perform(&mut table);
    table.objects.get_mut(&custom).unwrap().known_to = known.to_vec();
    let hand = add(&mut table, 6, "Skin Invasion", Zone::Hand(HOST), &[HOST]);
    let log = Log::new(&table);

    for seat in [HOST, GUEST] {
        let publication = SeatPublication::new(&table, &log, seat).unwrap();
        let view = publication.view();
        let slot = |id| publication.slot(id).unwrap();
        let object = |id| {
            view.objects
                .iter()
                .find(|item| item.slot == slot(id))
                .unwrap()
        };
        let card_commands = &view.table.as_ref().unwrap().card_commands;
        let commands = |id| &card_commands[&slot(id)];

        assert!(commands(aura).auto_attach);
        assert_eq!(card_commands.contains_key(&slot(hand)), seat == HOST);
        if seat == HOST {
            assert!(commands(hand).auto_attach);
        }
        assert_eq!(object(facedown).name.is_some(), seat == HOST);
        assert!(!commands(facedown).auto_attach);
        assert_eq!(commands(facedown).base_stats, None);
        assert_eq!(
            commands(facedown).counter_names,
            ["charge", "time", "counter"]
        );

        assert_eq!(object(transformed).name.as_deref(), Some("Skin Shedder"));
        assert!(!commands(transformed).auto_attach);
        assert_eq!(
            commands(transformed).counter_names,
            ["+1/+1", "-1/-1", "counter"]
        );
        assert_eq!(
            object(transformed).pt,
            Some(PowerToughness {
                power: i64::from(i32::MAX),
                toughness: 4
            })
        );
        assert_eq!(
            commands(transformed).base_stats,
            Some(PowerToughness {
                power: i64::from(i32::MAX),
                toughness: 3
            })
        );

        assert_eq!(commands(saga).counter_names, ["lore", "+1/+1", "counter"]);
        assert!(!commands(custom).auto_attach);
        assert_eq!(
            commands(custom).base_stats,
            Some(PowerToughness {
                power: 2,
                toughness: 3
            })
        );
    }
}

#[test]
fn both_seats_project_zone_grants_separately_from_revealed_cards() {
    let mut table = Table::new(2);
    let hidden = [HOST, GUEST].map(|seat| {
        let id = 1 + u32::from(seat.0) * 4;
        [
            add(&mut table, id, "Island", Zone::Hand(seat), &[seat]),
            add(&mut table, id + 1, "Island", Zone::Library(seat), &[]),
            add(&mut table, id + 2, "Plains", Zone::Library(seat), &[]),
            add(&mut table, id + 3, "Opt", Zone::Sideboard(seat), &[seat]),
        ]
    });
    let log = Log::new(&table);
    let mut table = PublishedTable::new(table, log, Chance::fresh(17)).unwrap();
    for (owner, other) in [(HOST, GUEST), (GUEST, HOST)] {
        table
            .apply_host(
                owner,
                &Action::Lend {
                    zone: Zone::Hand(owner),
                    to: other,
                },
            )
            .unwrap();
        table
            .apply_host(
                owner,
                &Action::Reveal {
                    zone: Zone::Library(owner),
                    objects: Some(vec![hidden[usize::from(owner.0)][1]]),
                    random: None,
                    to: vec![other],
                },
            )
            .unwrap();
    }

    for (seat, other) in [(HOST, GUEST), (GUEST, HOST)] {
        let publication = table.publication(seat).unwrap();
        let view = publication.view().table.as_ref().unwrap();
        assert_eq!(
            view.acting,
            [ZoneRef {
                side: Side::OPPONENT,
                zone: ZoneName::Hand
            }]
        );
        let action_zone = |id| {
            let subject = Subject::Object {
                slot: publication.slot(id).unwrap(),
            };
            view.object_actions
                .iter()
                .find(|action| action.subject == subject)
                .map(|action| action.zone)
        };
        let [hand, reveal, private, sideboard] = hidden[usize::from(seat.0)];
        assert_eq!(action_zone(hand), Some(Zone::Hand(seat)));
        assert_eq!(action_zone(reveal), Some(Zone::Library(seat)));
        assert_eq!(action_zone(private), Some(Zone::Library(seat)));
        assert_eq!(action_zone(sideboard), Some(Zone::Sideboard(seat)));

        let [lent, reveal, private, sideboard] = hidden[usize::from(other.0)];
        assert_eq!(action_zone(lent), Some(Zone::Hand(other)));
        assert_eq!(action_zone(reveal), Some(Zone::Library(other)));
        assert_eq!(action_zone(private), None);
        assert_eq!(action_zone(sideboard), None);
    }
}

#[test]
fn explicit_reveals_issue_only_card_references_in_hidden_piles() {
    for zone in [Zone::Library(HOST), Zone::Sideboard(HOST)] {
        let mut table = Table::new(2);
        let known = add(&mut table, 1, "Island", zone, &[HOST, GUEST]);
        let chosen = add(&mut table, 2, "Plains", zone, &[HOST]);
        let log = Log::new(&table);
        let mut table = PublishedTable::new(table, log, Chance::fresh(17)).unwrap();
        let host = table.publication(HOST).unwrap();
        let reference = host
            .view()
            .table
            .as_ref()
            .unwrap()
            .object_actions
            .iter()
            .find(|entry| {
                entry.subject
                    == Subject::Object {
                        slot: host.slot(chosen).unwrap(),
                    }
            })
            .unwrap()
            .reference
            .clone();
        table
            .apply_client(
                HOST,
                Action::Reveal {
                    zone,
                    objects: Some(vec![reference]),
                    random: None,
                    to: vec![GUEST],
                },
            )
            .unwrap();

        let guest = table.publication(GUEST).unwrap();
        let subject = |id| Subject::Object {
            slot: guest.slot(id).unwrap(),
        };
        let published = guest.view().table.as_ref().unwrap();
        assert!(published.acting.is_empty());
        assert!(
            !published
                .object_actions
                .iter()
                .any(|entry| entry.subject == subject(known))
        );
        let choice = published
            .object_actions
            .iter()
            .find(|entry| entry.subject == subject(chosen))
            .unwrap();
        assert_eq!(choice.zone, zone);
        let reference = choice.reference.clone();
        assert_eq!(
            table.apply_client(
                GUEST,
                Action::Reveal {
                    zone,
                    objects: None,
                    random: None,
                    to: vec![GUEST]
                },
            ),
            Err(Refusal::Permission)
        );
        table
            .apply_client(
                GUEST,
                Action::Move {
                    selection: Selection {
                        objects: vec![reference],
                        zone,
                    },
                    to: Destination::Zone(Zone::Graveyard(HOST)),
                    position: Position::Top,
                    face: None,
                    tapped: None,
                },
            )
            .unwrap();
        assert_eq!(table.table().zone(Zone::Graveyard(HOST)).unwrap(), [chosen]);
    }
}

#[test]
fn only_the_seat_that_knows_the_draw_can_follow_its_slot() {
    let mut table = Table::new(2);
    let before = add(
        &mut table,
        100,
        "Brainstorm",
        Zone::Library(HOST),
        &[HOST, GUEST],
    );
    let mut log = Log::new(&table);
    let mut owner = SeatPublication::new(&table, &log, HOST).unwrap();
    let mut guest = SeatPublication::new(&table, &log, GUEST).unwrap();
    let owner_before = owner.slot(before);
    let guest_before = guest.slot(before);
    let mut chance = Chance::fresh(10);
    log.apply(
        &mut table,
        HOST,
        &Action::Draw {
            seat: HOST,
            count: 1,
        },
        &mut chance,
    )
    .unwrap();

    let after = table.zones[0].hand[0];
    assert_ne!(before, after);
    owner.refresh(&table, &log).unwrap();
    guest.refresh(&table, &log).unwrap();
    assert_eq!(owner.slot(after), owner_before);
    assert_ne!(guest.slot(after), guest_before);
    assert_eq!(owner.view().objects[0].name.as_deref(), Some("Brainstorm"));
    assert!(guest.view().objects[0].name.is_none());
    assert!(
        !serde_json::to_string(guest.view())
            .unwrap()
            .contains("Brainstorm")
    );
    assert!(
        owner
            .view()
            .table
            .as_ref()
            .unwrap()
            .object_actions
            .iter()
            .any(|entry| entry.zone == Zone::Hand(HOST))
    );

    log.apply(
        &mut table,
        HOST,
        &Action::Undo { entry: Some(1) },
        &mut chance,
    )
    .unwrap();
    owner.refresh(&table, &log).unwrap();
    guest.refresh(&table, &log).unwrap();
    assert_eq!(owner.slot(before), owner_before);
    assert_ne!(guest.slot(before), guest_before);
    let unshuffled = owner.slot(before);
    log.apply(
        &mut table,
        HOST,
        &Action::Shuffle {
            seat: HOST,
            portion: Portion::All,
        },
        &mut chance,
    )
    .unwrap();
    owner.refresh(&table, &log).unwrap();
    let shuffled = owner.view();
    assert_ne!(Some(shuffled.objects[0].slot), unshuffled);
    assert!(shuffled.objects[0].name.is_none());
}

#[test]
fn a_solo_view_uses_the_card_record_of_the_face_up() {
    let mut table = Table::new(1);
    let id = add(
        &mut table,
        1,
        "Sink into Stupor",
        Zone::Battlefield,
        &[HOST],
    );
    table.objects.get_mut(&id).unwrap().face = Face::Back;
    let publication = SeatPublication::new(&table, &Log::new(&table), HOST).unwrap();
    let view = publication.view();
    let card = &view.objects[0];
    assert_eq!(card.face, FaceName::Back);
    assert_eq!(card.name.as_deref(), Some("Soporific Springs"));
    assert_eq!(card.pinned, Some(RowName::Lands));
    let records = card_records(
        &CardRecordsRequest {
            names: vec![card.name.clone().unwrap()],
        },
        TokenMakers::NONE,
    );
    let face = &records.cards["Soporific Springs"].faces[1];
    assert_eq!(face.type_line, "Land");
    assert!(face.oracle_text.as_ref().unwrap().contains("Add"));
    assert!(face.images.normal.contains("/back/"));
    assert!(view.players.at(Side::OPPONENT).library.is_empty());
    assert!(view.table.as_ref().unwrap().orders.opponent.hand.is_empty());
}

#[test]
fn manual_tokens_use_the_selected_printing_or_the_first_store_printing() {
    let name = "Insect Token";
    let selected_id = "9af00a97-9938-4ab2-938a-669cdfe4332a";
    let fallback = vellum_card_store::STORE.tokens(name).remove(0);
    for (card, id, power, toughness) in [
        (
            Card::Named(name.into()),
            fallback.scryfall_id.as_str(),
            3,
            3,
        ),
        (
            Card::Token {
                name: name.into(),
                scryfall_id: selected_id.into(),
            },
            selected_id,
            1,
            1,
        ),
    ] {
        let mut table = Table::new(2);
        let mut log = Log::new(&table);
        log.apply(
            &mut table,
            HOST,
            &Action::Token {
                card,
                count: 1,
                attached_to: None,
                note: None,
                face_down: false,
            },
            &mut Chance::fresh(1),
        )
        .unwrap();
        let publication = SeatPublication::new(&table, &log, GUEST).unwrap();
        let object = &publication.view().objects[0];
        assert_eq!(object.pt, Some(PowerToughness { power, toughness }));
        let key = object.token_printing.as_ref().unwrap();
        let records = card_records(
            &CardRecordsRequest {
                names: vec![key.to_string()],
            },
            TokenMakers::NONE,
        );
        assert_eq!(records.tokens[key.as_ref()].scryfall_id, id);
    }
}

#[test]
fn a_marker_keeps_its_redacted_preview_after_its_source_leaves() {
    let mut table = Table::new(2);
    let secret = add(&mut table, 1, "Brazen Borrower", Zone::Battlefield, &[HOST]);
    table.objects.get_mut(&secret).unwrap().face = Face::Down;
    let selection = Selection {
        objects: vec![secret],
        zone: Zone::Battlefield,
    };
    let mut log = Log::new(&table);
    let mut chance = Chance::fresh(10);
    for action in [
        Action::Marker {
            selection: selection.clone(),
            text: "Private text".into(),
        },
        Action::Move {
            selection,
            to: Destination::Zone(Zone::Hand(HOST)),
            position: Position::Top,
            face: None,
            tapped: None,
        },
    ] {
        log.apply(&mut table, HOST, &action, &mut chance).unwrap();
    }
    let owner = SeatPublication::new(&table, &log, HOST).unwrap();
    let owner = owner.view();
    let guest = SeatPublication::new(&table, &log, GUEST).unwrap();
    let guest = guest.view();
    assert!(
        matches!(&owner.stack[0], StackItem::Ability { source: None, name, text: Some(text), .. }
        if name == "Brazen Borrower" && text == "Private text")
    );
    assert!(
        matches!(&guest.stack[0], StackItem::Ability { source: None, name, text: Some(text), .. }
        if name.is_empty() && text.is_empty())
    );
}

#[test]
fn one_thousand_random_actions_keep_unknown_names_out_of_each_view() {
    let mut table = Table::new(2);
    let mut generator = Generator::new(227);
    let mut chance = Chance::fresh(481);
    let mut log = Log::new(&table);
    let mut publications =
        [HOST, GUEST].map(|seat| SeatPublication::new(&table, &log, seat).unwrap());
    for index in 0..1_000 {
        let (_, by, action) = generator.next(&table, CORE);
        log.apply(&mut table, by, &action, &mut chance).unwrap();
        for seat in table.seats() {
            let publication = &mut publications[usize::from(seat.0)];
            publication.refresh(&table, &log).unwrap();
            let view = publication.view();
            let json = serde_json::to_string(view).unwrap();
            for object in table.objects.values() {
                let name = object.card.name().expect("host is missing a card identity");
                let shown = view
                    .objects
                    .iter()
                    .find(|shown| Some(shown.slot) == publication.slot(object.id))
                    .unwrap();
                if object.known_to.contains(&seat) {
                    assert_eq!(shown.name.as_deref(), Some(name));
                } else {
                    assert!(shown.name.is_none());
                    assert!(
                        !json.contains(name),
                        "action {index} leaked {name} to {seat:?}: {action:?}, {:?}, {:?}",
                        view.stack,
                        view.table
                            .as_ref()
                            .unwrap()
                            .log
                            .iter()
                            .filter(|row| MsgText(&row.text).to_string().contains(name))
                            .collect::<Vec<_>>()
                    );
                }
            }
        }
    }
}

#[test]
fn deck_shortcuts_follow_only_the_viewers_deck() {
    let mut table = Table::new(2);
    table.game_match.seats[0].deck = vec![
        ("Thraben Inspector".into(), 1),
        ("Academy Manufactor".into(), 2),
    ];
    table.game_match.seats[1].deck = vec![("Urza's Saga".into(), 1)];
    let log = Log::new(&table);
    let for_seat = |seat| {
        let publication = SeatPublication::new(&table, &log, seat).unwrap();
        publication
            .view()
            .table
            .as_ref()
            .unwrap()
            .deck_tokens
            .clone()
    };
    let host = for_seat(HOST);
    assert_eq!(host[0].name, "Clue Token");
    assert_eq!(host[1].name, "Treasure Token");
    assert!(host.iter().all(|token| token.name != "Construct Token"));
    let guest = for_seat(GUEST);
    assert_eq!(guest.len(), 1);
    assert_eq!(guest[0].name, "Construct Token");
}

#[test]
fn a_face_down_custom_token_hides_its_printed_details_and_note() {
    let mut table = Table::new(2);
    let before = table.clone();
    let mut log = Log::new(&table);
    let entry = log
        .apply(
            &mut table,
            HOST,
            &Action::Token {
                card: Card::Custom {
                    name: "Private token".into(),
                    types: "Token Creature — Secret".into(),
                    colors: vec!["U".into()],
                    stats: Some((7, 8)),
                },
                count: 1,
                attached_to: None,
                note: Some("Private annotation".into()),
                face_down: true,
            },
            &mut Chance::fresh(1),
        )
        .unwrap();
    let redacted = vellum_table::redact::entry_seen_by(entry, &before, GUEST);
    let text = serde_json::to_string(&redacted.action).unwrap();
    assert!(!text.contains("Private"));
    assert!(!text.contains("Secret"));
    let guest = SeatPublication::new(&table, &log, GUEST).unwrap();
    let guest = guest.view();
    let hidden = &guest.objects[0];
    assert_eq!(hidden.face, FaceName::Down);
    assert!(hidden.token);
    assert!(hidden.name.is_none() && hidden.note.is_none());
    assert!(hidden.custom_colors.is_none() && hidden.type_line.is_none());

    let host = SeatPublication::new(&table, &log, HOST).unwrap();
    let host = host.view();
    let known = &host.objects[0];
    assert_eq!(known.face, FaceName::Down);
    assert_eq!(known.name.as_deref(), Some("Private token"));
    assert_eq!(known.note.as_deref(), Some("Private annotation"));
}
