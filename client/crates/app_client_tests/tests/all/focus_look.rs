//! Visible keyboard focus marks on table targets: hand cards, permanents, stack spells and
//! abilities, players (life orbs) and piles.

use app_client::driver::{Action, Duration, Moment, Page, Recording};
use app_client::stories;
use game_probe::story::{Body, Story};
use kit_base::palette::Palette;
use kit_frame::frame::{Frame, Place, Role, StateBits};
use kit_ui::input::{Nav, Window};

fn story(name: &str) -> Page {
    let source = (stories::embedded().iter())
        .find(|source| source.name == name)
        .unwrap_or_else(|| panic!("story {name} not found"))
        .clone();
    let parsed = Story::parse(&source.text).expect("embedded story parses");
    let Body::Capture { capture, .. } = parsed.body else {
        panic!("embedded table story {name} is a capture");
    };
    let mut page = Page::in_window(
        crate::test_data::data(),
        Recording(capture.messages).into(),
        capture.seat,
        Window {
            size: parsed.header.window,
            size_class: Some(parsed.header.size_class),
            ..Window::default()
        },
    )
    .expect("story opens")
    .named(name);
    if capture.at > 0 {
        page.seek(&Moment::At(Duration(capture.at)))
            .expect("story seeks to capture time");
    } else {
        page.still();
    }
    page.story_actions(&capture.actions)
        .expect("story actions succeed");
    page
}

fn focus_ring(frame: &Frame) -> Option<(&kit_frame::frame::Ring, &kit_frame::frame::Resolved)> {
    let ring = frame.rings.iter().find(|ring| ring.name == "focused")?;
    let element = &frame.resolved[ring.element as usize];
    Some((ring, element))
}

#[test]
fn focused_table_targets_show_focus_ring_and_state() {
    let cases = [
        ("story/game_hud/table-focus-hand", Role::Card, "hand card"),
        (
            "story/game_hud/table-focus-permanent",
            Role::Card,
            "permanent",
        ),
        ("story/game_hud/table-focus-stack", Role::Card, "stack item"),
        ("story/game_hud/table-focus-player", Role::Player, "player"),
        ("story/game_hud/table-focus-pile", Role::Card, "pile"),
    ];

    for (name, expected_role, label) in cases {
        for suffix in ["", "-phone"] {
            let full = format!("{name}{suffix}");
            let mut page = story(&full);
            let frame = page.frame();
            let target = (frame.resolved.iter())
                .find(|element| {
                    element.state.has(StateBits::FOCUSED)
                        && (element.role == expected_role
                            || (label == "pile" && element.role == Role::Pile))
                })
                .unwrap_or_else(|| {
                    panic!("{full} ({label}) has a focused {expected_role:?} element")
                });
            assert!(
                target.state.has(StateBits::FOCUSED),
                "{full} ({label}): focused target carries StateBits::FOCUSED"
            );
            let (ring, mark) = focus_ring(frame)
                .unwrap_or_else(|| panic!("{full} ({label}): frame has a focused ring"));
            assert_eq!(mark.role, Role::Mark, "{full} ({label}): ring is a mark");
            assert!(
                mark.state.has(StateBits::PASSES),
                "{full} ({label}): focus ring passes pointer"
            );
            assert_eq!(
                ring.tint,
                Palette::DEFAULT.mark_hover,
                "{full} ({label}): focus ring uses hover highlight color"
            );

            // Moving the mouse hides the focus highlight and removes the focus ring.
            page.act(&"move 5,5".parse::<Action>().unwrap());
            let after = page.frame();
            assert!(
                focus_ring(after).is_none(),
                "{full} ({label}): moving the mouse removes the focus ring"
            );
        }
    }
}

#[test]
fn focused_pile_element_and_stack_ability_show_focus_ring() {
    use super::flat_layer::{client, deciding, prompt};

    // Focusing a Role::Pile element directly (e.g. a library pile whose id is in PILE_IDS)
    // sets StateBits::FOCUSED on the pile and draws the focus ring around it.
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    client.prepare(0);
    client.frame(0);
    client.prepare(1_000_000);
    let pile = {
        let frame = client.frame(1_000_000);
        let element = (frame.resolved.iter())
            .find(|element| element.role == Role::Pile && element.place != Place::Layer)
            .expect("table draws a Role::Pile");
        (element.id, element.place)
    };
    client.set_focus(pile.0, pile.1);
    client.show_focus();
    client.prepare(2_000_000);
    let frame = client.frame(2_000_000);
    let drawn = (frame.resolved.iter())
        .find(|element| element.id == pile.0 && element.place == pile.1)
        .expect("pile stays drawn");
    assert!(
        drawn.state.has(StateBits::FOCUSED),
        "Role::Pile carries StateBits::FOCUSED when focused"
    );
    let (ring, mark) = focus_ring(frame).expect("focused Role::Pile draws a focus ring");
    assert_eq!(mark.role, Role::Mark);
    assert_eq!(ring.tint, Palette::DEFAULT.mark_hover);

    // Focusing a stack ability plate draws the focus ring on the ability.
    let mut ability_page = story("story/game_hud/trigger-and-target");
    ability_page.act(&Action::Nav(Nav::Group(3)));
    let frame = ability_page.frame();
    let ability = (frame.resolved.iter())
        .find(|element| {
            element.role == Role::Custom("ability")
                && element.place != Place::Layer
                && element.state.has(StateBits::FOCUSED)
        })
        .expect("stack group focuses the triggered ability");
    assert!(ability.id.0 >= kit_frame::frame::ABILITY_IDS);
    let (ring, mark) = focus_ring(frame).expect("focused stack ability draws a focus ring");
    assert_eq!(mark.role, Role::Mark);
    assert_eq!(ring.tint, Palette::DEFAULT.mark_hover);
}

fn write_looking(layer: &mut kit_ui::layout::Layer) -> Frame {
    let mut frame = Frame::with_capacity(64, 256, 1024);
    frame.looking = true;
    let mut builder = kit_frame::frame::FrameBuilder::new(
        &mut frame,
        kit_ui::input::Tier::Baseline,
        crate::test_data::data().card.size(),
    );
    let (layout_nodes, text_runs) = layer.take_work();
    builder.layout_work(layout_nodes, text_runs);
    layer.write(
        &mut builder,
        &game_table::table::Table::new(
            crate::test_data::data(),
            game_table::table::Window::default(),
        )
        .camera()
        .screen_plane(),
        true,
    );
    builder.finish().clone()
}

fn element_look(frame: &Frame, index: usize) -> &kit_frame::frame::ElementLook {
    frame
        .looks
        .elements
        .iter()
        .find(|look| look.element as usize == index)
        .expect("element look is recorded")
}

fn element_box_shadows(frame: &Frame, index: usize) -> Vec<kit_base::paint::Shadow> {
    frame
        .looks
        .shadows
        .iter()
        .filter(|shadow| shadow.element as usize == index && !shadow.drop)
        .map(|shadow| shadow.shadow)
        .collect()
}

#[test]
fn focused_icon_toggle_and_menu_row_gate_focus_look_on_focus_shown() {
    use super::flat_layer::find;
    use glam::Vec2;
    use kit_base::tokens::{color, shadow};
    use kit_ui::element::{Action, row};
    use kit_ui::layout::Layer;
    use kit_ui::widgets::{self, MenuGroup, MenuRow, icons};

    #[derive(Clone, Debug, PartialEq)]
    struct DummyAction;

    // 1. Focused icon toggle and icon button: neither highlights when focus_shown is false,
    // and both show ICON_BUTTON_HOVERED and bright TEXT ink when focus_shown is true.
    let mut layer = Layer::new();
    layer.show(Some(
        row()
            .name("controls")
            .child(
                widgets::toggle(icons::SPEAKER, "Mute", false).on_press(Action::new(DummyAction)),
            )
            .child(
                widgets::icon_button(icons::GEAR, "Settings").on_press(Action::new(DummyAction)),
            ),
    ));
    let frame = write_looking(&mut layer);
    let mute_id = frame.resolved[find(&frame, Role::Toggle, "Mute")].id;
    let settings_id = frame.resolved[find(&frame, Role::Button, "Settings")].id;

    for (role, name, id) in [
        (Role::Toggle, "Mute", mute_id),
        (Role::Button, "Settings", settings_id),
    ] {
        layer.focus(Some(id));
        layer.show_focus(false);
        let hidden = write_looking(&mut layer);
        let index = find(&hidden, role, name);
        assert!(hidden.resolved[index].state.has(StateBits::FOCUSED));
        assert_eq!(element_look(&hidden, index).color, color::TEXT_DIM);
        assert_eq!(
            element_box_shadows(&hidden, index),
            shadow::ICON_BUTTON.to_vec()
        );

        layer.show_focus(true);
        let shown = write_looking(&mut layer);
        let index = find(&shown, role, name);
        assert!(shown.resolved[index].state.has(StateBits::FOCUSED));
        assert_eq!(element_look(&shown, index).color, color::TEXT);
        assert_eq!(
            element_box_shadows(&shown, index),
            shadow::ICON_BUTTON_HOVERED.to_vec()
        );
    }

    // 2. Focused menu row: does not draw MENU_ACTIVE when focus_shown is false, and draws
    // MENU_ACTIVE when focus_shown is true.
    let mut menu_layer = Layer::new();
    let menu = widgets::menu(
        "Island",
        "",
        &[MenuGroup {
            rows: vec![MenuRow {
                label: "Tap".to_owned(),
                key: None,
                checked: false,
                enabled: true,
                action: Some(Action::new(DummyAction)),
                submenu: Vec::new(),
            }],
        }],
    );
    menu_layer.show(Some(
        row()
            .name("table")
            .child(widgets::context_menu(Vec2::new(400.0, 300.0), menu)),
    ));
    let hidden = write_looking(&mut menu_layer);
    let tap = find(&hidden, Role::MenuItem, "Tap");
    assert!(hidden.resolved[tap].state.has(StateBits::FOCUSED));
    assert_eq!(element_look(&hidden, tap).background, None);

    menu_layer.show_focus(true);
    let shown = write_looking(&mut menu_layer);
    let tap = find(&shown, Role::MenuItem, "Tap");
    assert_eq!(
        element_look(&shown, tap).background,
        Some(color::MENU_ACTIVE)
    );
}
