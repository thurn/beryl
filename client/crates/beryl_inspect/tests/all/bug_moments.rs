//! Bug reports whose fault no generic check can see, each replayed from the story written from
//! the report's own capture (`just client bug <report> --story <name>`), with the property the
//! player asked for asserted on the reported moment.
//!
//! These tests assert properties the generic checks cannot judge, such as how long script
//! steps wait for one another or how much of a reachable card is visible.

use beryl_inspect::scene::Scene;
use beryl_protocol::protocol::Side;
use kit_ui::input::Size;

/// The generic checks can locate the FPS monitor, but cannot tell whether its text
/// agrees with the tier used to draw the reported iPad game.
#[test]
fn the_tablet_fps_monitor_names_the_tier_being_drawn() {
    use app_client::Input;
    use kit_scene::SizeClass;
    use kit_ui::input::{Input as DeviceInput, Tier};

    let scene = Scene::open(
        "story/game_table/tablet-fps-monitor",
        Side::You,
        Some(SizeClass::Regular),
        Size {
            width: 1180.0,
            height: 820.0,
        },
        2.0,
    )
    .expect("open the captured iPad game");
    let Scene::Recording(mut page) = scene else {
        panic!("the iPad capture plays as a recording");
    };
    for (tier, shown, absent) in [
        (Tier::Baseline, "Baseline", "Enhanced"),
        (Tier::Enhanced, "Enhanced", "Baseline"),
        (Tier::Baseline, "Baseline", "Enhanced"),
    ] {
        page.give_input(Input::Device(DeviceInput::Tier(tier)));
        assert_eq!(page.frame().tier, tier);
        let label = |text| format!("region \"FPS monitor\" > text \"{text}\"");
        assert!(page.try_find(&label(shown)).is_ok(), "{}", page.tree());
        assert!(page.try_find(&label(absent)).is_err(), "{}", page.tree());
    }
}

/// Day's Undoing late in a game shuffled 58 cards from hands and graveyards into libraries in
/// one beat, one card every 0.33 s, about 19 s before its draws began. The capture's script
/// keeps the session's timings, so the test times its acts again as the session now does: the
/// graveyards' cards stagger no longer than a batch of draws, 1.5 s from first card to last.
#[test]
fn a_shuffle_of_many_cards_into_libraries_takes_a_moment() {
    use app_client::Input;
    use beryl_protocol::GameUpdate;
    use beryl_protocol::protocol::ZoneName;
    use beryl_protocol::script::{Act, Table, time_script};

    let window = Size {
        width: 1728.0,
        height: 1117.0,
    };
    let Ok(Scene::Recording(page)) = Scene::open(
        "story/game_table/days-undoing-batch",
        Side::You,
        None,
        window,
        1.0,
    ) else {
        panic!("the story plays as a recording");
    };
    let updates: Vec<&GameUpdate> = (page.inputs().iter())
        .filter_map(|input| match input {
            Input::Update(update) => Some(update.as_ref()),
            _ => None,
        })
        .collect();
    let flights = |update: &GameUpdate| {
        (update.view.script.iter())
            .flat_map(|script| script.beats.iter().flatten())
            .filter(|step| matches!(step.act, Act::Fly { .. }))
            .count()
    };
    let at = (1..updates.len())
        .max_by_key(|&index| flights(updates[index]))
        .expect("views");
    let script = updates[at]
        .view
        .script
        .as_ref()
        .expect("Day's Undoing's script");
    let timing = time_script(script, &Table::of(&updates[at - 1].view));
    let mut index = 0;
    let (mut piles, mut whole): (f64, f64) = (0.0, 0.0);
    for beat in &script.beats {
        let staggers = &timing[index..index + beat.len()];
        index += beat.len();
        if beat.len() > 50 {
            for (step, timing) in beat.iter().zip(staggers).take(beat.len() - 1) {
                whole += timing.stagger;
                if matches!(
                    step.act,
                    Act::Fly {
                        from: ZoneName::Graveyard,
                        ..
                    }
                ) {
                    piles += timing.stagger;
                }
            }
        }
    }
    assert!(
        piles > 0.0,
        "the capture holds a beat of more than 50 steps"
    );
    // The graveyards' cards go in 1.5 s at most; the hands' cards keep their own stagger, and
    // the whole beat staggers well under the 19 s it took.
    assert!(
        piles <= 1500.0 + 1e-6,
        "the graveyards' cards stagger {piles} ms"
    );
    assert!(whole <= 6000.0, "the beat staggers {whole} ms");
}

/// The generic reachability check passed even when the fan hid 74% of six cards. Leave
/// more of each face visible on the reported window, where all seven already took presses.
#[test]
fn the_landscape_tablet_hand_leaves_more_of_each_card_visible() {
    use kit_base::data::profiles::SizeClass;
    use kit_frame::frame::Role;
    use kit_scene::hit::covered;

    let window = Size {
        width: 1180.0,
        height: 820.0,
    };
    let mut scene = Scene::open(
        "story/game_table/landscape-tablet-hand",
        Side::You,
        Some(SizeClass::Regular),
        window,
        2.0,
    )
    .expect("the reported hand opens");
    scene
        .seek(&"end".parse().expect("the end moment"))
        .expect("the main-phase prompt rests");
    let frame = scene.frame();
    let cards: Vec<_> = frame
        .resolved
        .iter()
        .enumerate()
        .filter(|(_, card)| card.role == Role::Card && card.place.label() == "hand.yours")
        .collect();
    assert_eq!(cards.len(), 7);
    for (index, card) in cards {
        let hidden = covered(frame, u32::try_from(index).unwrap());
        assert!(
            hidden < 0.65,
            "{} is {:.0}% covered",
            frame.name(card.name),
            hidden * 100.0
        );
    }
}
