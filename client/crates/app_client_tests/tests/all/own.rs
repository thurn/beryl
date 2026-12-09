//! The marks of a permanent's own record: summoning sickness, a token's coin, the attacker's
//! wedge and the blocker's crescent, and no mark on a stolen permanent.

use app_client::Input;
use app_client::driver::{Page, Recording};
use app_client::{Client, Config};
use game_probe::story::{Body, Story};
use glam::{Affine3A, Vec3};
use kit_base::palette::Palette;
use kit_base::tokens::{badge, color};
use kit_frame::frame::{
    Band, Draw, ElementId, Endpoint, Frame, Material, Role, ShapeAnchor, Sprite, StateBits, Vfx,
    sprites,
};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Size, Tier, Window};
use vellum_protocol::protocol::{CardType, Combat, ObjectId, Side, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

const MS: u64 = 1_000_000;

fn client() -> Client {
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 512,
            draws: 2048,
            name_bytes: 16_384,
        },
    );
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1440.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client
}

/// A table with one creature of `side`'s, changed by `change`.
fn creature(
    side: Side,
    change: impl FnOnce(&mut vellum_protocol::protocol::ObjectView),
) -> ViewBuilder {
    let mut view = ViewBuilder::new();
    let card = view.card(ZoneName::Battlefield, side, "Serra Angel");
    card.types = vec![CardType::Creature];
    change(card);
    view
}

/// Shows `view` on `client`, as a reset, and returns its frame at `now`.
fn show(client: &mut Client, view: &ViewBuilder, now: u64) -> Frame {
    let mut view = view.clone();
    view.script(ScriptBuilder::reset().build());
    client.handle(Input::Update(Box::new(view.update())));
    client.frame(now).clone()
}

/// The records of `frame` drawn with `sprite`, with their indexes.
fn marks(frame: &Frame, sprite: Sprite) -> Vec<(usize, Draw)> {
    frame
        .draws
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, draw)| draw.material != Material::Card as u8 && draw.uv == sprite.rect)
        .collect()
}

// Interface checks inspect poses and hit regions. Draw records also show whether reduced motion
// freezes the effect's shader clock and whether only the eligible card gets the mark.
#[test]
fn graveyard_wisps_mark_only_the_eligible_card_and_can_freeze() {
    let view = |eligible| {
        let mut view = ViewBuilder::new();
        view.card(ZoneName::Hand, Side::You, "Island");
        view.card(ZoneName::Graveyard, Side::You, "Counterspell");
        view.card(ZoneName::Graveyard, Side::Opponent, "Stock Up");
        view.card(ZoneName::Graveyard, Side::You, "Thirst for Discovery")
            .castable_from_graveyard = eligible;
        view
    };
    let phases = |frame: &Frame| {
        frame
            .draws
            .iter()
            .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::VioletWisps as u16)
            .map(|draw| draw.params[0].to_bits())
            .collect::<Vec<_>>()
    };
    let mut client = client();
    let baseline = show(&mut client, &view(true), 0);
    assert_eq!(marks(&baseline, sprites::HALO).len(), 2);
    assert!(phases(&baseline).is_empty());

    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    let first = phases(client.frame(250 * MS));
    let later = phases(client.frame(750 * MS));
    assert_eq!(first.len(), 1);
    assert_eq!(later.len(), 1);
    assert_ne!(first, later);

    client.handle(Input::Device(DeviceInput::ReduceMotion(true)));
    let still = phases(client.frame(1_000 * MS));
    assert_eq!(still.len(), 1);
    assert_eq!(still, phases(client.frame(1_500 * MS)));

    assert!(phases(&show(&mut client, &view(false), 2_000 * MS)).is_empty());
}

// Interface checks find overlaps and unreachable cards, but not which row a card is placed in,
// whether it shows its face or which shader marks it. MTG Arena shows an opponent's graveyard
// card that they may play face up at the end of their hand row with violet wisps
// (qF4GF-vfc8Y 32:13), and their other graveyard cards on the pile.
#[test]
fn an_opponents_playable_graveyard_card_lies_face_up_in_their_hand_row() {
    let mut view = ViewBuilder::new();
    view.card(ZoneName::Graveyard, Side::Opponent, "Stock Up");
    view.card(ZoneName::Graveyard, Side::Opponent, "Wasteland")
        .castable_from_graveyard = true;
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    let frame = show(&mut client, &view, 0);
    let place = |name: &str| {
        let node = frame
            .resolved
            .iter()
            .find(|node| node.role == Role::Card && frame.name(node.name) == name)
            .unwrap_or_else(|| panic!("{name} is drawn"));
        (node.place.label(), !node.state.has(StateBits::FACE_DOWN))
    };
    assert_eq!(place("Wasteland"), ("hand.theirs", true));
    assert_eq!(place("Stock Up").0, "graveyard.theirs");
    let wisps = frame
        .draws
        .iter()
        .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::VioletWisps as u16)
        .count();
    assert_eq!(wisps, 1, "only the playable card wears violet wisps");
}

// Interface checks cannot inspect the shader kind or its clock on an individual card.
#[test]
fn stack_copy_aura_follows_the_copy_and_freezes() {
    let view = |zone| {
        let mut view = ViewBuilder::new();
        view.card(ZoneName::Stack, Side::Opponent, "Lightning Bolt");
        view.card(zone, Side::You, "Lightning Bolt").token = true;
        view
    };
    let phases = |frame: &Frame| {
        frame
            .draws
            .iter()
            .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::StackCopy as u16)
            .map(|draw| draw.params[0].to_bits())
            .collect::<Vec<_>>()
    };
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    let first = phases(&show(&mut client, &view(ZoneName::Stack), 250 * MS));
    let later = phases(client.frame(750 * MS));
    assert_eq!(first.len(), 1);
    assert_eq!(later.len(), 1);
    assert_ne!(first, later);
    client.handle(Input::Device(DeviceInput::ReduceMotion(true)));
    let still = phases(client.frame(1_000 * MS));
    assert_eq!(still.len(), 1);
    assert_eq!(still, phases(client.frame(1_500 * MS)));
    assert!(phases(&show(&mut client, &view(ZoneName::Graveyard), 2_000 * MS)).is_empty());
}

// The generic interface checks cover placement, but cannot inspect shader kinds or permission changes.
#[test]
fn exile_cast_wisps_follow_visible_permission() {
    let view = |eligible, zone, known: bool| {
        let mut view = ViewBuilder::new();
        view.card(ZoneName::Exile, Side::You, "Counterspell");
        let card = view.card(zone, Side::You, "Teferi, Time Raveler");
        card.castable_from_exile = eligible;
        if !known {
            card.name = None;
        }
        view
    };
    let count = |frame: &Frame| {
        frame
            .draws
            .iter()
            .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::DarkWisps as u16)
            .count()
    };
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    assert_eq!(
        count(&show(&mut client, &view(true, ZoneName::Exile, true), 0)),
        1
    );
    assert_eq!(
        count(&show(
            &mut client,
            &view(false, ZoneName::Exile, true),
            100 * MS
        )),
        0
    );
    assert_eq!(
        count(&show(
            &mut client,
            &view(true, ZoneName::Exile, false),
            200 * MS
        )),
        0
    );
    assert_eq!(
        count(&show(
            &mut client,
            &view(true, ZoneName::Stack, true),
            300 * MS
        )),
        0
    );
}

fn transform(draw: &Draw) -> Affine3A {
    let m = draw.model;
    Affine3A::from_cols_array(&[
        m[0], m[4], m[8], m[1], m[5], m[9], m[2], m[6], m[10], m[3], m[7], m[11],
    ])
}

/// The card's record, which a table of one card holds once.
fn card(frame: &Frame) -> Draw {
    let cards: Vec<_> = frame
        .draws
        .iter()
        // An opaque card's soft edge is a second record of the card material.
        .filter(|draw| draw.material == Material::Card as u8 && !draw.is_edge_only())
        .collect();
    assert_eq!(cards.len(), 1, "one card is drawn");
    *cards[0]
}

/// The one card-space draw that shows summoning sickness in either tier.
fn is_sickness(draw: &Draw) -> bool {
    (draw.is_vfx() && draw.uv[0] == Vfx::OrbitingMist as u16)
        || (draw.material == Material::Icon as u8 && draw.uv == sprites::RING.rect)
}

#[test]
fn the_sickness_effect_orbits_over_the_art_and_clears_with_the_state() {
    for tier in [Tier::Baseline, Tier::Enhanced] {
        for (side, tapped) in [(Side::You, false), (Side::Opponent, true)] {
            let mut client = client();
            client.handle(Input::Device(DeviceInput::Tier(tier)));
            let sick = show(
                &mut client,
                &creature(side, |card| {
                    card.tapped = tapped;
                    card.summoning_sick = true;
                }),
                0,
            );
            let mut effects = sick
                .draws
                .iter()
                .enumerate()
                .filter(|(_, draw)| is_sickness(draw));
            let (index, effect) = effects.next().expect("a creature in play has the effect");
            assert!(effects.next().is_none(), "one draw per creature");
            assert_eq!(sick.band(index), Some(Band::TableMarks));
            assert!(sick.ambient_motion);
            assert_ne!(client.display_wake(), client.wake());

            let on_card = transform(&card(&sick)).inverse() * transform(effect);
            let card_size = crate::test_data::data().card;
            let center = on_card.translation;
            let width_share = on_card.matrix3.x_axis.length() / card_size.width;
            let from_top = 0.5 - center.y / card_size.height;
            let width = match tier {
                Tier::Baseline => 0.39..0.41,
                Tier::Enhanced => 0.57..0.59,
            };
            assert!(width.contains(&width_share), "{width_share}");
            assert!((0.33..0.34).contains(&from_top), "{from_top}");
            assert!(center.x.abs() < 0.01 && center.z > 0.0, "{center}");

            let moved = client
                .frame(600 * MS)
                .draws
                .iter()
                .find(|draw| is_sickness(draw))
                .unwrap();
            if tier == Tier::Enhanced {
                assert!(moved.params[0] > effect.params[0]);
                assert_eq!(moved.params[2].to_bits(), effect.params[2].to_bits());
            } else {
                let before = transform(effect).matrix3.x_axis.normalize();
                let after = transform(moved).matrix3.x_axis.normalize();
                assert!(before.dot(after) < 0.99, "the oval rotates");
            }

            let well = show(
                &mut client,
                &creature(side, |card| card.tapped = tapped),
                700 * MS,
            );
            assert!(!well.draws.iter().any(is_sickness));
            if tier == Tier::Baseline {
                assert!(!well.ambient_motion);
            }
        }
    }
}

#[test]
fn a_creature_spell_on_the_stack_has_no_sickness_effect() {
    for tier in [Tier::Baseline, Tier::Enhanced] {
        let mut client = client();
        client.handle(Input::Device(DeviceInput::Tier(tier)));
        let mut view = ViewBuilder::new();
        let spell = view.card(ZoneName::Stack, Side::You, "Serra Angel");
        spell.types = vec![CardType::Creature];
        spell.summoning_sick = true;
        let frame = show(&mut client, &view, 0);
        assert!(!frame.draws.iter().any(is_sickness));
    }
}

/// A creature spell that resolves has the battlefield zone from the first frame of its flight.
/// The effect begins when the card reaches its battlefield slot and follows it as it taps.
#[test]
fn a_resolving_creature_spell_has_no_sickness_effect_until_it_lands() {
    use app_client::driver::Duration;
    use vellum_protocol::GameUpdate;
    use vellum_protocol::ipc::FixtureMessage;
    use vellum_protocol::protocol::{StackItem, Why};
    use vellum_protocol::script::{Act, Subject};
    use vellum_protocol::testing::timing;

    let mut cast = ViewBuilder::new();
    let spell = cast.card(ZoneName::Stack, Side::You, "Serra Angel");
    spell.types = vec![CardType::Creature];
    spell.summoning_sick = true;
    let slot = spell.slot;
    cast.script(ScriptBuilder::reset().build());
    let before = cast.update();

    let mut view = before.view.clone();
    view.stack.retain(|item| *item != StackItem::spell(slot));
    view.battlefield.push(slot);
    let landed = view
        .objects
        .iter_mut()
        .find(|object| object.slot == slot)
        .expect("the spell is in the view");
    landed.zone = ZoneName::Battlefield;
    let object = landed.clone();
    landed.tapped = true;
    let tapped = landed.clone();
    view.script = Some(
        ScriptBuilder::default()
            .beat([Act::Fly {
                from: ZoneName::Stack,
                why: Why::Resolve,
                object,
                at: None,
                item: None,
                origin: None,
            }])
            .beat([Act::Dwell {
                subject: Subject::Object { slot },
                loss: None,
            }])
            .beat([Act::Tap { object: tapped }])
            .build(),
    );
    view.script.as_mut().expect("a script").timing =
        vec![timing(420.0), timing(200.0), timing(260.0)];
    let after = GameUpdate {
        session: before.session,
        view,
    };
    let messages = vec![
        FixtureMessage::game_update(&before),
        FixtureMessage::game_update(&after),
    ];
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::You,
        Size {
            width: 1440.0,
            height: 900.0,
        },
    )
    .expect("the views can be read");
    let mut flying = 0;
    let mut tapping = 0;
    let mut landed = false;
    for _ in 0..300 {
        page.step(Duration::from_millis(10));
        let frame = page.frame().clone();
        let resting = !frame
            .resolved
            .iter()
            .any(|element| element.state.has(kit_frame::frame::StateBits::MOVING));
        let has_effect = frame.draws.iter().any(is_sickness);
        if !resting {
            assert_eq!(has_effect, landed, "at {} ms", page.now() / MS);
            if landed {
                tapping += 1;
            } else {
                flying += 1;
            }
        }
        landed |= has_effect;
    }
    assert!(flying > 0, "the card flies");
    assert!(landed, "the effect appears once the card has landed");
    assert!(tapping > 0, "the effect follows the card through its tap");
}

#[test]
fn a_token_wears_a_coin_and_a_stolen_permanent_no_outline() {
    let frame = show(
        &mut client(),
        &creature(Side::You, |card| {
            card.token = true;
            card.owner = Side::Opponent;
        }),
        0,
    );
    assert_eq!(marks(&frame, sprites::COIN).len(), 1);
    // Arena marks no permanent for being controlled by a player who does not own it.
    assert!(marks(&frame, sprites::OUTLINE).is_empty());
    let plain = show(&mut client(), &creature(Side::You, |_| {}), 0);
    assert!(marks(&plain, sprites::COIN).is_empty());
    assert!(marks(&plain, sprites::OUTLINE).is_empty());
}

fn attacking(card: &mut vellum_protocol::protocol::ObjectView) {
    card.combat = Some(Combat::Attacking {
        planeswalker: None,
        target_departed: None,
        blocked: false,
    });
}

#[test]
fn an_attackers_wedge_lies_past_the_edge_toward_the_defender() {
    for (side, toward) in [(Side::You, 1.0), (Side::Opponent, -1.0)] {
        let frame = show(&mut client(), &creature(side, attacking), 0);
        let wedges = marks(&frame, sprites::WEDGE);
        assert_eq!(wedges.len(), 1, "one wedge for {side:?}'s attacker");
        let card = transform(&card(&frame)).translation;
        let wedge = transform(&wedges[0].1).translation;
        // The viewer sits at -y, so the opponent's side of the table is +y.
        let past = (wedge.y - card.y) * toward;
        assert!(
            past > crate::test_data::data().card.height / 2.0,
            "{side:?}'s wedge is {past} mm toward the defender from the card's middle"
        );
    }
}

#[test]
fn a_tapped_attackers_wedge_is_on_the_side_facing_the_defender() {
    let frame = show(
        &mut client(),
        &creature(Side::You, |card| {
            attacking(card);
            card.tapped = true;
        }),
        0,
    );
    let wedge = marks(&frame, sprites::WEDGE)[0].1;
    let card = transform(&card(&frame)).translation;
    let past = transform(&wedge).translation.y - card.y;
    assert!(past > crate::test_data::data().card.width / 2.0, "{past}");
}

#[test]
fn a_blockers_crescent_is_in_the_tables_band() {
    let frame = show(
        &mut client(),
        &creature(Side::Opponent, |card| {
            card.combat = Some(Combat::Blocking {
                attacker: Some(ObjectId(7)),
            });
        }),
        0,
    );
    let crescents = marks(&frame, sprites::CRESCENT);
    assert_eq!(crescents.len(), 1);
    assert_eq!(frame.band(crescents[0].0), Some(Band::TableMarks));
    let card = transform(&card(&frame)).translation;
    let past = card.y - transform(&crescents[0].1).translation.y;
    assert!(
        past > crate::test_data::data().card.height / 2.0,
        "toward the viewer's attacker: {past}"
    );
}

#[test]
fn the_wedge_fades_in_and_stays_then_goes_with_the_attack() {
    let mut client = client();
    let view = creature(Side::You, attacking);
    show(&mut client, &view, 0);
    let opacity = |frame: &Frame| marks(frame, sprites::WEDGE)[0].1.tint[3];
    let seen: Vec<u8> = [0, 10, 20, 40, 400, 4000]
        .iter()
        .map(|ms| opacity(client.frame(ms * MS)))
        .collect();
    assert!(
        seen.windows(2).all(|pair| pair[0] <= pair[1]),
        "rises: {seen:?}"
    );
    assert!(seen[0] < seen[2], "fades in: {seen:?}");
    assert_eq!(seen[3..], [255, 255, 255], "stays whole: {seen:?}");

    let calm = show(&mut client, &creature(Side::You, |_| {}), 5000 * MS);
    assert!(
        marks(&calm, sprites::WEDGE).is_empty(),
        "no wedge once the attack is over"
    );
}
#[test]
fn opposing_combat_marks_leave_room_for_the_block_connector() {
    const SIZE: Size = Size {
        width: 1728.0,
        height: 1117.0,
    };
    let catalog = app_client::stories::embedded();
    let source = catalog
        .iter()
        .find(|source| source.name == "story/game_play/facing-marks")
        .expect("the combat fixture");
    let Body::Capture { capture, .. } = Story::parse(&source.text).unwrap().body else {
        panic!("the embedded combat story is a capture");
    };
    let data = crate::test_data::data();
    let chevron = data.own.wedge.chevron;
    let mut page = Page::in_window(
        data,
        Recording(capture.messages).into(),
        Side::You,
        Window {
            size: SIZE,
            scale: 2.0,
            ..Window::default()
        },
    )
    .unwrap();
    let line = |frame: &Frame, name, slots: [u32; 2]| {
        let mut arrows = frame
            .resolved
            .iter()
            .enumerate()
            .filter(|(_, element)| element.role == Role::Arrow);
        let (index, arrow) = arrows.next().expect("one combat connector");
        assert!(arrows.next().is_none(), "one combat connector");
        assert_eq!(frame.name(arrow.name), name);
        let Some(ShapeAnchor::Line(ends)) = frame.decoration_of(u32::try_from(index).unwrap())
        else {
            panic!("the connector has two anchors");
        };
        assert_eq!(
            ends.map(|end| end.target),
            slots.map(|slot| Endpoint::Node(ElementId(slot)))
        );
    };

    page.seek(&"view:2+150ms".parse().unwrap()).unwrap();
    let declared = page.frame();
    assert_eq!(marks(declared, sprites::WEDGE)[0].1.tint, color::WEDGE);
    line(declared, "attack", [20, 293]);

    page.seek(&"view:3+150ms".parse().unwrap()).unwrap();
    let blocked = page.frame();
    let wedge = marks(blocked, sprites::WEDGE)[0].1;
    let crescent = marks(blocked, sprites::CRESCENT)[0].1;
    assert_eq!(wedge.tint, Palette::DEFAULT.block_line);
    line(blocked, "block", [294, 20]);

    let y = |draw: &Draw, local: Vec3| {
        let point = transform(draw).transform_point3(local);
        -blocked.view_projection.project_point3(point).y * SIZE.height / 2.0
    };
    // The wedge has transparent room beyond its tip and the crescent opens along +x.
    let tip = Vec3::Y * (0.5 * chevron / (chevron + 2.0 * sprites::WEDGE_ROOM));
    let crown = Vec3::NEG_X * 0.45;
    assert!(y(&crescent, crown) > y(&crescent, Vec3::ZERO) + 1.0);
    let gap = y(&wedge, tip) - y(&crescent, crown);
    assert!(
        gap > 2.0,
        "the opposing marks leave a visible gap: {gap} points"
    );

    page.seek(&"end".parse().unwrap()).unwrap();
    let done = page.frame();
    assert!(marks(done, sprites::WEDGE).is_empty());
    assert!(marks(done, sprites::CRESCENT).is_empty());
    assert!(
        done.resolved
            .iter()
            .all(|element| element.role != Role::Arrow)
    );
}

#[test]
fn enhanced_combat_emits_vfx_sparks_and_ambient_motion_and_steps_down_cleanly() {
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));

    // Unblocked attacker: Vfx::Chevron in Band::Glows + ember particles, no Baseline wedge.
    let unblocked = show(&mut client, &creature(Side::You, attacking), 100 * MS);
    assert!(unblocked.ambient_motion);
    assert!(marks(&unblocked, sprites::WEDGE).is_empty());
    let vfx_records: Vec<(usize, Draw)> = unblocked
        .draws
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, draw)| combat_vfx(draw))
        .collect();
    assert_eq!(vfx_records.len(), 1);
    assert_eq!(unblocked.band(vfx_records[0].0), Some(Band::Glows));
    assert_eq!(vfx_records[0].1.uv[0], Vfx::Chevron as u16);
    let unblocked_sparks = unblocked.load.particles;
    assert!(
        unblocked_sparks > 0,
        "unblocked attacker emits ember sparks"
    );

    // Blocked attacker: Vfx::ChevronBlocked with fewer sparks.
    let blocked = show(
        &mut client,
        &creature(Side::You, |card| {
            card.combat = Some(Combat::Attacking {
                planeswalker: None,
                target_departed: None,
                blocked: true,
            });
        }),
        200 * MS,
    );
    let blocked_vfx: Vec<Draw> = blocked.draws.iter().copied().filter(combat_vfx).collect();
    assert_eq!(
        blocked_vfx.len(),
        1,
        "blocked vfx uv[0]s: {:?}",
        blocked_vfx.iter().map(|d| d.uv[0]).collect::<Vec<_>>()
    );
    assert_eq!(blocked_vfx[0].uv[0], Vfx::ChevronBlocked as u16);
    assert!(blocked.load.particles > 0 && blocked.load.particles < unblocked_sparks);

    // Blocker: Vfx::ShieldDome in Band::Glows, no Baseline crescent.
    let defender = show(
        &mut client,
        &creature(Side::Opponent, |card| {
            card.combat = Some(Combat::Blocking {
                attacker: Some(ObjectId(7)),
            });
        }),
        300 * MS,
    );
    assert!(defender.ambient_motion);
    assert!(marks(&defender, sprites::CRESCENT).is_empty());
    let shield_vfx: Vec<Draw> = defender.draws.iter().copied().filter(combat_vfx).collect();
    assert_eq!(shield_vfx.len(), 1);
    assert_eq!(shield_vfx[0].uv[0], Vfx::ShieldDome as u16);

    // Stepping down to Baseline mid-combat restores Baseline marks and clears ambient motion.
    client.handle(Input::Device(DeviceInput::Tier(Tier::Baseline)));
    let stepped = client.frame(400 * MS).clone();
    assert!(!stepped.ambient_motion);
    assert!(stepped.draws.iter().all(|draw| !draw.is_vfx()));
    assert_eq!(marks(&stepped, sprites::CRESCENT).len(), 1);
}

/// A procedural Enhanced record other than the table's ambient light, motes and life-orb glows,
/// which Enhanced frames draw regardless of combat (`game_table::table::ambient`, `game_art`).
fn combat_vfx(draw: &Draw) -> bool {
    let background = [
        Vfx::Ambient as u16,
        Vfx::AmbientMote as u16,
        Vfx::TurnFrame as u16,
        Vfx::DecisionGlow as u16,
    ];
    draw.is_vfx() && !background.contains(&draw.uv[0])
}

fn relative_luminance([r, g, b, _]: [u8; 4]) -> f32 {
    let channel = |c: u8| {
        let s = f32::from(c) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

fn contrast_ratio(a: [u8; 4], b: [u8; 4]) -> f32 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn assert_count_badges(frame: &Frame, expected: usize, check_glyphs: bool, context: &str) {
    let card_width = frame
        .draws
        .iter()
        .find(|draw| draw.material == Material::Card as u8 && !draw.is_edge_only())
        .map(|draw| transform(draw).x_axis.length())
        .expect("a battlefield card");
    let count_panels: Vec<_> = frame
        .draws
        .iter()
        .enumerate()
        .filter(|(index, draw)| {
            frame.band(*index) == Some(Band::TableMarks)
                && draw.material == Material::Panel as u8
                && draw.tint == badge::COUNT
        })
        .collect();
    assert_eq!(count_panels.len(), expected, "{context}");
    for (index, panel) in count_panels {
        let panel_transform = transform(panel);
        let width = panel_transform.x_axis.length();
        let height = panel_transform.y_axis.length();
        assert!(
            height >= 0.24 * card_width,
            "count badge height {height} too small for card width {card_width}"
        );
        assert!(
            width >= 0.28 * card_width,
            "count badge width {width} too small for card width {card_width}"
        );
        if check_glyphs {
            let has_ink_glyph = frame.draws[index + 1..]
                .iter()
                .take_while(|draw| draw.material == Material::Glyph as u8)
                .any(|draw| draw.tint == badge::COUNT_INK);
            assert!(has_ink_glyph, "count badge glyphs use COUNT_INK");
        }
    }
}

#[test]
fn the_land_count_badge_is_large_and_high_contrast_in_the_report_capture() {
    assert!(
        contrast_ratio(badge::COUNT, badge::COUNT_INK) >= 7.0,
        "count badge ink must have AAA contrast against its fill"
    );
    assert!(
        contrast_ratio(badge::COUNT, badge::COUNT_BORDER) >= 4.5,
        "count badge border must contrast clearly with its fill"
    );

    let catalog = app_client::stories::embedded();
    let source = catalog
        .iter()
        .find(|source| source.name == "story/game_table/land-stack-count")
        .expect("the land-stack-count capture story");
    let Body::Capture { capture, .. } = Story::parse(&source.text).unwrap().body else {
        panic!("land-stack-count is a capture");
    };

    for (size, scale, expected_groups) in [
        (
            Size {
                width: 1728.0,
                height: 1117.0,
            },
            2.0,
            3,
        ),
        (
            Size {
                width: 393.0,
                height: 759.0,
            },
            3.0,
            3,
        ),
    ] {
        let mut page = Page::in_window(
            crate::test_data::data(),
            Recording(capture.messages.clone()).into(),
            Side::You,
            Window {
                size,
                scale,
                ..Window::default()
            },
        )
        .unwrap();
        page.seek(&"view:2+0ms".parse().unwrap()).unwrap();
        assert_count_badges(
            page.frame(),
            expected_groups,
            true,
            &format!("stacked land groups at {size:?}"),
        );
    }

    // Verify the opponent's land row also renders the enlarged, high-contrast count badge.
    let mut client = client();
    let mut view = ViewBuilder::new();
    for _ in 0..7 {
        let land = view.card(ZoneName::Battlefield, Side::Opponent, "Island");
        land.types = vec![CardType::Land];
    }
    let opponent_frame = show(&mut client, &view, 0);
    assert_count_badges(&opponent_frame, 1, false, "one stacked opponent land group");
}
