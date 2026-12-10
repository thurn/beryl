//! Auto Tap uses the authenticated seat's exact published preview and records one cast.

use std::io::Cursor;
use std::sync::mpsc::channel;

use vellum_protocol::protocol::{
    Mana, ObjectId as Slot, Side, TableAction, TableView, Why, ZoneName,
};
use vellum_protocol::script::{Act, Stream, Subject};
use vellum_protocol::{GameUpdate, SessionIds};
use vellum_table::action::{Adjustment, Destination, Position, Selection};
use vellum_table::apply::Entry;
use vellum_table::state::{Assist, Card, Object, ObjectId, Zone};
use vellum_table::{Action, Chance, Change, Log, Refusal, Seat, Table, deck, save};
use vellum_table_session::TableSessions;
use vellum_table_session::publication::PublishedTable;

#[allow(dead_code, reason = "this fixture supplies both decks")]
mod prompt_common;
use prompt_common::{GUEST, HOST, Linked};

fn named(name: &str) -> Card {
    Card::Named(name.into())
}

fn enable<Id>() -> Action<Id> {
    Action::SetAssist {
        assist: Assist::AutoTap,
        on: true,
    }
}

fn manual(update: &GameUpdate) -> &TableView {
    update.view.table.as_ref().unwrap()
}

fn slot(update: &GameUpdate, name: &str, zone: ZoneName, side: Side) -> Slot {
    update
        .view
        .objects
        .iter()
        .find(|card| {
            card.name.as_deref() == Some(name) && card.zone == zone && card.controller == side
        })
        .unwrap_or_else(|| panic!("{name} missing from {side:?} {zone:?}"))
        .slot
}

fn put_on_battlefield(update: &GameUpdate, by: Seat, names: &[&str]) -> TableAction {
    let objects = names
        .iter()
        .map(|name| reference(update, slot(update, name, ZoneName::Hand, Side::YOU)))
        .collect();
    Action::Move {
        selection: Selection {
            objects,
            zone: Zone::Hand(by),
        },
        to: Destination::Zone(Zone::Battlefield),
        position: Position::Top,
        face: None,
        tapped: None,
    }
}

fn reference(update: &GameUpdate, slot: Slot) -> vellum_protocol::protocol::TableObjectRef {
    manual(update)
        .object_actions
        .iter()
        .find(|action| action.subject == Subject::Object { slot })
        .unwrap()
        .reference
        .clone()
}

fn request(update: &GameUpdate, name: &str) -> TableAction {
    let slot = slot(update, name, ZoneName::Hand, Side::YOU);
    Action::AutoTap {
        spell: reference(update, slot),
    }
}

fn payment_script(update: &GameUpdate, side: Side) {
    let spell = slot(update, "Memory Lapse", ZoneName::Stack, side);
    let ring = slot(update, "Sol Ring", ZoneName::Battlefield, side);
    let island = slot(update, "Island", ZoneName::Battlefield, side);
    let player = if side == Side::YOU {
        update.view.players.you()
    } else {
        update.view.players.at(Side::OPPONENT)
    };
    assert_eq!(player.mana.colorless, 1);
    let script = update.view.script.as_ref().unwrap();
    let cast = script
        .beats
        .iter()
        .position(|beat| {
            beat.iter().any(|step| {
        matches!(&step.act, Act::Fly { why: Why::Cast, object, .. } if object.slot == spell)
    })
        })
        .expect("the spell flies to the stack");
    let payment = script
        .beats
        .iter()
        .position(|beat| {
            beat.iter()
                .any(|step| matches!(&step.act, Act::Tap { object } if object.slot == ring))
        })
        .expect("the mana sources tap");
    assert!(payment > cast);
    let sources = [(island, Mana::Blue), (ring, Mana::Colorless)];
    for (slot, color) in sources {
        assert!(
            script.beats[payment]
                .iter()
                .any(|step| { matches!(&step.act, Act::Tap { object } if object.slot == slot) })
        );
        assert!(script.beats[payment].iter().any(|step| {
            matches!(step.act, Act::Streak { from: Some(Subject::Object { slot: source }),
                to: Subject::Object { slot: target }, stream: Stream::Mana { color: mana },
                amount: 1, .. } if source == slot && target == spell && mana == color)
        }));
    }
}

#[test]
fn solo_cast_spends_floating_mana_and_refuses_an_older_preview() {
    let (emit, views) = channel();
    let sessions = TableSessions::new(SessionIds::default(), move |update| {
        emit.send(update).unwrap();
    });
    sessions
        .solo_seeded(deck::parse_text("6 Memory Lapse\n1 Island"), 1)
        .unwrap();
    let off = views.recv().unwrap();
    assert!(!manual(&off).assists.auto_tap);
    assert!(manual(&off).auto_tap.is_empty());
    let original = sessions.current_report().unwrap().save.unwrap();
    let (old, _) = save::open(Cursor::new(original)).unwrap();
    assert!(!vellum_table::assist::enabled(&old, HOST, Assist::AutoTap));
    sessions
        .act(put_on_battlefield(&off, HOST, &["Island"]))
        .unwrap();
    sessions.act(enable()).unwrap();
    sessions
        .act(Action::PlayerCounter {
            seat: HOST,
            name: "W".into(),
            adjustment: Adjustment::Set(1),
        })
        .unwrap();
    let fresh = views.try_iter().last().unwrap();
    let stale = request(&fresh, "Memory Lapse");
    sessions.act(Action::Roll { count: 1, sides: 6 }).unwrap();
    let fresh = views.recv().unwrap();
    assert_eq!(sessions.act(stale), Err(Refusal::Stale));
    let action = request(&fresh, "Memory Lapse");
    sessions.act(action.clone()).unwrap();
    let paid = views.recv().unwrap();
    assert_eq!(sessions.act(action), Err(Refusal::Stale));
    assert_eq!(paid.view.players.you().mana.white, 0);
    assert!(
        paid.view
            .script
            .as_ref()
            .unwrap()
            .beats
            .iter()
            .flatten()
            .any(|step| {
                matches!(
                    step.act,
                    Act::Streak {
                        from: Some(Subject::Player { player: Side::YOU }),
                        stream: Stream::Mana { color: Mana::White },
                        amount: 1,
                        ..
                    }
                )
            })
    );
}

#[test]
fn host_and_guest_preview_privately_and_cast_with_one_step_undo_and_exact_save_replay() {
    let dir = tempfile::tempdir().unwrap();
    let decks = std::array::from_fn(|_| {
        vec![
            ("Memory Lapse".into(), 5),
            ("Island".into(), 1),
            ("Sol Ring".into(), 1),
        ]
    });
    let game = Linked::with_decks(dir.path(), decks);
    for by in [HOST, GUEST] {
        let session = if by == HOST { &game.host } else { &game.guest };
        let current = session.current_report().unwrap().update.unwrap();
        session
            .act(put_on_battlefield(&current, by, &["Island", "Sol Ring"]))
            .unwrap();
        game.updates();
        session.act(enable()).unwrap();
        let (host, guest) = game.updates();
        let other = if by == HOST { &guest } else { &host };
        assert!(manual(other).auto_tap.is_empty());
        assert!(!manual(other).assists.auto_tap);
        let current = session.current_report().unwrap().update.unwrap();
        let hand = slot(&current, "Memory Lapse", ZoneName::Hand, Side::YOU);
        assert_eq!(manual(&current).auto_tap[&hand].len(), 2);
        let action = request(&current, "Memory Lapse");
        let other = if by == HOST { &game.guest } else { &game.host };
        assert_eq!(other.act(action.clone()), Err(Refusal::Stale));
        session.act(action.clone()).unwrap();
        let (host, guest) = game.updates();
        let (actor, observer) = if by == HOST {
            (&host, &guest)
        } else {
            (&guest, &host)
        };
        payment_script(actor, Side::YOU);
        payment_script(observer, Side::OPPONENT);
        assert!(manual(actor).log.last().unwrap().undoable);
        assert_eq!(session.act(action), Err(Refusal::Stale));

        let save = game.host.current_report().unwrap().save.unwrap();
        let (replayed, log) = save::open(Cursor::new(save)).unwrap();
        let entry = log.entries().last().unwrap();
        assert!(matches!(&entry.action, Action::PaidCast { payment, .. }
            if payment.taps.len() == 2 && payment.taps.iter().any(|tap| tap.produced == 2 && tap.spent == 1)));
        assert_eq!(replayed.stack.len(), 1);
        assert_eq!(
            vellum_table::payment::pool(&replayed.players[usize::from(by.0)])[5],
            1
        );

        session
            .act(Action::Undo {
                entry: Some(entry.n),
            })
            .unwrap();
        let (host, guest) = game.updates();
        let actor = if by == HOST { host } else { guest };
        assert!(actor.view.stack.is_empty());
        assert_eq!(actor.view.players.you().mana.colorless, 0);
        let restored = slot(&actor, "Memory Lapse", ZoneName::Hand, Side::YOU);
        assert_eq!(manual(&actor).auto_tap[&restored].len(), 2);
        session
            .act(Action::SetAssist {
                assist: Assist::AutoTap,
                on: false,
            })
            .unwrap();
        game.updates();
    }
}

fn board(cards: &[(Seat, Zone, &str, bool, u32)]) -> PublishedTable {
    let mut table = Table::new(2);
    table.turn = 3;
    for (index, &(owner, zone, name, tapped, since)) in cards.iter().enumerate() {
        let mut object = Object::new(
            ObjectId(u32::try_from(index + 1).unwrap()),
            named(name),
            owner,
            zone,
        );
        object.tapped = tapped;
        object.controlled_since = since;
        if zone == Zone::Battlefield {
            object.known_to = vec![HOST, GUEST];
        } else {
            object.known_to = vec![owner];
        }
        let index = table.zone(zone).unwrap().len();
        Change::Create { object, index }.perform(&mut table);
    }
    let log = Log::new(&table);
    let mut table = PublishedTable::new(table, log, Chance::fresh(3)).unwrap();
    table.apply_client(HOST, enable()).unwrap();
    table
}

fn cast(table: &mut PublishedTable, name: &str) -> Result<Entry, Refusal> {
    let view = table.publication(HOST).unwrap().view().clone();
    let update = GameUpdate {
        session: vellum_protocol::SessionId(1),
        view,
    };
    table.apply_client(HOST, request(&update, name)).cloned()
}

#[test]
fn preview_leaves_conditional_sacrificial_paid_and_sick_sources_for_manual_play() {
    let mut table = board(&[
        (HOST, Zone::Hand(HOST), "Brainstorm", false, 0),
        (
            HOST,
            Zone::Hand(HOST),
            "March of Otherworldly Light",
            false,
            0,
        ),
        (HOST, Zone::Hand(HOST), "Force of Will", false, 0),
        (HOST, Zone::Battlefield, "Island", true, 0),
        (GUEST, Zone::Battlefield, "Island", false, 0),
        (HOST, Zone::Battlefield, "Birds of Paradise", false, 3),
        (HOST, Zone::Battlefield, "Mana Confluence", false, 0),
        (HOST, Zone::Battlefield, "Treasure", false, 0),
        (HOST, Zone::Battlefield, "Izzet Boilerworks", false, 0),
        (HOST, Zone::Battlefield, "Otawara, Soaring City", true, 0),
        (HOST, Zone::Battlefield, "Castle Vantress", true, 0),
        (HOST, Zone::Battlefield, "Exotic Orchard", false, 0),
        (HOST, Zone::Battlefield, "River of Tears", false, 0),
    ]);
    assert!(
        table
            .publication(HOST)
            .unwrap()
            .view()
            .table
            .as_ref()
            .unwrap()
            .auto_tap
            .is_empty()
    );
    assert_eq!(cast(&mut table, "Brainstorm"), Err(Refusal::Stale));
    // The turn must come back to the controller before the creature can pay.
    table.apply_host(HOST, &Action::NextTurn {}).unwrap();
    assert_eq!(cast(&mut table, "Brainstorm"), Err(Refusal::Stale));
    table.apply_host(GUEST, &Action::NextTurn {}).unwrap();
    let paid = cast(&mut table, "Brainstorm").unwrap();
    assert!(matches!(paid.action, Action::PaidCast { payment, .. }
        if payment.taps[0].source == ObjectId(6) && payment.taps[0].color == 1));
}

#[test]
fn hybrid_and_colorless_are_paid_while_a_dual_is_left_for_the_other_spell() {
    let mut table = board(&[
        (HOST, Zone::Hand(HOST), "Figure of Destiny", false, 0),
        (HOST, Zone::Hand(HOST), "Brainstorm", false, 0),
        (HOST, Zone::Hand(HOST), "Spatial Contortion", false, 0),
        (HOST, Zone::Battlefield, "Volcanic Island", false, 0),
        (HOST, Zone::Battlefield, "Mountain", false, 0),
        (HOST, Zone::Battlefield, "Sol Ring", false, 0),
    ]);
    let paid = cast(&mut table, "Figure of Destiny").unwrap();
    assert!(matches!(paid.action, Action::PaidCast { payment, .. }
        if payment.taps[0].source == ObjectId(5) && payment.taps[0].color == 3));
    let paid = cast(&mut table, "Spatial Contortion").unwrap();
    assert!(matches!(paid.action, Action::PaidCast { payment, .. }
        if payment.taps[0].source == ObjectId(6) && payment.taps[0].spent == 2));
    let paid = cast(&mut table, "Brainstorm").unwrap();
    assert!(matches!(paid.action, Action::PaidCast { payment, .. }
        if payment.taps[0].source == ObjectId(4) && payment.taps[0].color == 1));
}

#[test]
fn lookahead_preserves_a_color_between_equally_flexible_lands() {
    let mut table = board(&[
        (HOST, Zone::Hand(HOST), "Lightning Bolt", false, 0),
        (HOST, Zone::Hand(HOST), "Brainstorm", false, 0),
        (HOST, Zone::Battlefield, "Volcanic Island", false, 0),
        (HOST, Zone::Battlefield, "Taiga", false, 0),
    ]);
    let paid = cast(&mut table, "Lightning Bolt").unwrap();
    assert!(matches!(paid.action, Action::PaidCast { payment, .. }
        if payment.taps[0].source == ObjectId(4) && payment.taps[0].color == 3));
}

#[test]
fn a_control_change_restarts_sickness_and_undo_restores_the_history() {
    let mut table = board(&[
        (HOST, Zone::Hand(HOST), "Brainstorm", false, 0),
        (HOST, Zone::Battlefield, "Birds of Paradise", false, 1),
    ]);
    let birds = ObjectId(2);
    let selection = Selection {
        objects: vec![birds],
        zone: Zone::Battlefield,
    };
    let give = |to| Action::Give {
        selection: selection.clone(),
        to,
    };
    table.apply_host(HOST, &give(GUEST)).unwrap();
    table.apply_host(GUEST, &give(HOST)).unwrap();
    assert_eq!(table.table().objects[&birds].controlled_since, 3);
    assert_eq!(cast(&mut table, "Brainstorm"), Err(Refusal::Stale));
    table
        .apply_host(GUEST, &Action::Undo { entry: None })
        .unwrap();
    let object = &table.table().objects[&birds];
    assert_eq!(object.controller, GUEST);
    assert_eq!(object.controlled_since, 3);
    table
        .apply_host(HOST, &Action::Undo { entry: None })
        .unwrap();
    assert_eq!(table.table().objects[&birds].controlled_since, 1);
    assert!(cast(&mut table, "Brainstorm").is_ok());
}

#[test]
fn a_visible_casting_tax_leaves_the_payment_manual() {
    let mut table = board(&[
        (HOST, Zone::Hand(HOST), "Brainstorm", false, 0),
        (HOST, Zone::Battlefield, "Island", false, 0),
        (GUEST, Zone::Battlefield, "Trinisphere", false, 0),
    ]);
    assert_eq!(cast(&mut table, "Brainstorm"), Err(Refusal::Stale));
}
