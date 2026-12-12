//! The library search fan of a captured Doomsday prompt, scrolled with a trackpad: the fan
//! follows each wheel event in the frame it arrives, and its end stacks draw no card that
//! nothing of shows.

use std::collections::HashMap;

use app_client::driver::Recording;
use app_client::{Client, Config, Input};
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_frame::frame::{Frame, Material, Role};
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Tier,
};

use super::flat_layer::fill_glyphs;

const TICK: u64 = 8_333_333;

/// The captured prompt with all 44 cards of the library in the fan, every one eligible, so
/// that each wears the Enhanced glow, settled.
fn captured_search() -> (Client, u64) {
    let story = Story::parse(include_str!(
        "../../../game_table/stories/doomsday-library-fan-scroll.story"
    ))
    .expect("the Doomsday capture parses");
    let Body::Capture { capture, .. } = story.body else {
        panic!("the Doomsday story is a capture");
    };
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.set_looking(true);
    client.handle(Input::Device(DeviceInput::Surface {
        size: story.header.window,
        scale: capture.scale,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    for update in Recording(capture.messages).views().unwrap() {
        client.handle(Input::Update(Box::new(update)));
    }
    client.frame(0);
    fill_glyphs(&mut client);
    let mut now = 0;
    for _ in 0..600 {
        now += TICK;
        client.frame(now);
    }
    (client, now)
}

fn wheel(at: Vec2, dx: f32) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase: PointerPhase::Wheel,
        position: at,
        button: Button::None,
        wheel: Vec2::new(dx, 0.0),
        modifiers: Modifiers::default(),
    }))
}

/// The most cards of the frame drawn at one place, and the card faces drawn in all.
fn stacking(frame: &Frame) -> (usize, usize) {
    let mut places: HashMap<[i32; 8], usize> = HashMap::new();
    for element in frame.resolved.iter().filter(|e| e.role == Role::Card) {
        #[expect(clippy::cast_possible_truncation, reason = "window points")]
        let key = element
            .corners
            .map(|c| [c.x.round() as i32, c.y.round() as i32]);
        *places.entry(key.concat().try_into().unwrap()).or_default() += 1;
    }
    let faces = (frame.draws.iter())
        .filter(|draw| draw.material == Material::Card as u8)
        .count();
    (places.into_values().max().unwrap_or(0), faces)
}

#[test]
fn library_fan_follows_the_trackpad_and_draws_no_buried_card() {
    let (mut client, mut now) = captured_search();
    let scroll = client.table().tray_scroll(0).expect("44 cards scroll");
    let region = scroll.region;
    let at = Vec2::new(
        region.x + region.width / 2.0,
        region.y + region.height / 2.0,
    );
    // Before the fix, the 13 or so cards pressed together at each end of the fan were all drawn,
    // each with its glow, 64 card faces in all, and a frame drew them again for every wheel
    // event. A stack now draws its top card and the one under it.
    let mut worst = (0, 0);
    // Across the fan and back, in trackpad-sized steps, as the report's capture scrolled.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few hundred steps"
    )]
    let steps = (scroll.limit / 40.0).ceil() as usize;
    for dx in [-40.0, 40.0] {
        for _ in 0..steps {
            let before = client.table().tray_scroll(0).unwrap().offset;
            client.handle(wheel(at, dx));
            now += TICK;
            client.prepare(now);
            let after = client.table().tray_scroll(0).unwrap().offset;
            let frame = client.frame(now);
            assert!(
                (after - (before - dx).clamp(0.0, scroll.limit)).abs() < 0.01,
                "the fan takes the whole wheel event in its frame: {before} then {after}"
            );
            let (most, faces) = stacking(frame);
            worst = (worst.0.max(most), worst.1.max(faces));
        }
    }
    println!("Most cards at one place, and card faces in a frame: {worst:?}");
    assert!(
        worst.0 <= 2,
        "a stack draws only its top and the card under it: {worst:?}"
    );
    assert!(
        worst.1 <= 40,
        "the fan draws only cards that show: {worst:?}"
    );
}
