//! End-to-end reduced motion verification on a recorded game with burst effects, looping
//! effects, and travels: asserts that Reduced Motion On skips one-shot effects, freezes looping
//! effects between consecutive frames, plays travels in a quarter of their recorded duration, and
//! opens sheets at full opacity on the next frame, while Reduced Motion Off shows those effects
//! and passes the standard per-tick motion checks.

use app_client::Input;
use app_client::driver::{Mode, Page, TICK};
use app_client::settings::{ReduceMotion, Settings};
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::{Draw, Frame, Material, Role, Vfx, sprites};
use kit_ui::input::{Size, Tier};
use vellum_inspect::pages;
use vellum_protocol::protocol::Side;

const RECORDING: &str = "verbs-zones";
const WINDOW: Size = Size {
    width: 1600.0,
    height: 900.0,
};

fn is_looping_vfx(kind: u16) -> bool {
    kind == Vfx::Chevron as u16
        || kind == Vfx::ChevronBlocked as u16
        || kind == Vfx::ShieldDome as u16
        || kind == Vfx::HighlightShimmer as u16
        || kind == Vfx::PrismaticAura as u16
        || kind == Vfx::PileGlow as u16
        || kind == Vfx::Ambient as u16
        || kind == Vfx::AmbientMote as u16
        || kind == Vfx::OrbitingMist as u16
        || kind == Vfx::VioletWisps as u16
        || kind == Vfx::CometOrbit as u16
        || kind == Vfx::DarkWisps as u16
        || kind == Vfx::StackCopy as u16
        || kind == Vfx::PlayerProtection as u16
        || kind == Vfx::Mill as u16
}

type LoopingDraw = ([u16; 4], [u8; 4], [u32; 12], [u32; 4]);

fn looping_draws(frame: &Frame) -> Vec<LoopingDraw> {
    let mut draws: Vec<LoopingDraw> = frame
        .draws
        .iter()
        .filter(|draw| draw.tint[3] > 0 && draw.is_vfx() && is_looping_vfx(draw.uv[0]))
        .map(|draw| {
            (
                draw.uv,
                draw.tint,
                draw.model.map(f32::to_bits),
                draw.params.map(f32::to_bits),
            )
        })
        .collect();
    draws.sort_unstable();
    draws
}

fn is_burst_sprite(draw: &Draw) -> bool {
    draw.material == Material::Glow as u8
        && draw.layer == sprites::BURST.page
        && draw.uv == sprites::BURST.rect
}

fn count_one_shot_draws(frame: &Frame) -> usize {
    frame
        .draws
        .iter()
        .filter(|draw| {
            draw.tint[3] > 0
                && (draw.material == Material::Particle as u8
                    || is_burst_sprite(draw)
                    || (draw.is_vfx() && draw.uv[0] == Vfx::HighlightPop as u16))
        })
        .count()
}

fn settings_panel_opacity(frame: &Frame) -> f32 {
    frame
        .resolved
        .iter()
        .find(|node| node.role == Role::Region && frame.name(node.name) == "settings panel")
        .expect("settings panel should be present after pressing Settings")
        .opacity
}

struct TravelRecord {
    rate: u64,
    recorded_ns: u64,
    real_ns: u64,
}

struct Observation {
    one_shot_draws: usize,
    looping_count: usize,
    loop_diff: Option<String>,
    travels: Vec<TravelRecord>,
    settings_panel_opacity: f32,
}

fn configured_page(reduce_motion: ReduceMotion) -> Page {
    let mut page = pages::page(RECORDING, Side::YOU, SizeClass::Regular, WINDOW)
        .unwrap_or_else(|why| panic!("{RECORDING}: {why}"))
        .with_tier(Tier::Enhanced)
        .with_catch_up(false);
    page.record();
    page.give_input(Input::Settings(Settings {
        reduce_motion,
        ..Settings::default()
    }));
    page
}

fn play_and_observe(reduce_motion: ReduceMotion) -> Observation {
    let mut page = configured_page(reduce_motion);
    let mut one_shot_draws = 0;

    while !page.ended() {
        page.step(TICK);
        one_shot_draws += count_one_shot_draws(page.frame());
    }

    // Step consecutive frames while the table is at rest to observe looping effects.
    let mut previous_loops = looping_draws(page.frame());
    let mut looping_count = previous_loops.len();
    let mut loop_diff = None;
    for step_index in 0..5 {
        page.step(TICK);
        let current_loops = looping_draws(page.frame());
        looping_count = looping_count.max(current_loops.len());
        if current_loops != previous_loops && loop_diff.is_none() {
            loop_diff = Some(format!(
                "step {step_index}: prev={previous_loops:?}, curr={current_loops:?}"
            ));
        }
        previous_loops = current_loops;
    }

    // Open the Settings sheet during the game and inspect the very next frame.
    page.press("button \"Settings\"");
    page.step(TICK);
    let settings_panel_opacity = settings_panel_opacity(page.frame());

    let mut travels = Vec::new();
    for script in page.history().iter().skip(1) {
        for step in &script.steps {
            if step.key.is_some()
                && let Some((real_from, real_to)) = script.span(step)
            {
                let recorded_ns = step.to.saturating_sub(step.from);
                let real_ns = real_to.saturating_sub(real_from);
                travels.push(TravelRecord {
                    rate: script.rate,
                    recorded_ns,
                    real_ns,
                });
            }
        }
    }

    Observation {
        one_shot_draws,
        looping_count,
        loop_diff,
        travels,
        settings_panel_opacity,
    }
}

#[test]
fn reduced_motion_hides_bursts_freezes_loops_speeds_travels_and_cuts_sheets() {
    let on = play_and_observe(ReduceMotion::On);
    let off = play_and_observe(ReduceMotion::Off);

    // 1. No one-shot effect is drawn when Reduced Motion is On; present when Off.
    assert_eq!(
        on.one_shot_draws, 0,
        "expected no one-shot particle/VFX draws with reduced motion on"
    );
    assert!(
        off.one_shot_draws > 0,
        "expected one-shot particle/VFX draws when reduced motion is off"
    );

    // 2. Looping effects are present, frozen between consecutive frames when On, and animate when Off.
    assert!(
        on.looping_count > 0,
        "expected at least one looping effect at rest in {RECORDING}"
    );
    assert!(
        on.loop_diff.is_none(),
        "expected looping effects to stay identical across consecutive frames with reduced motion on: {:?}",
        on.loop_diff
    );
    assert!(
        off.loop_diff.is_some(),
        "expected looping effects to animate across consecutive frames when reduced motion is off"
    );

    // 3. Every travel finishes in a quarter of its recorded duration (within the catch-up duration).
    assert!(
        on.travels.len() >= 3,
        "expected several travels in {RECORDING}, found {}",
        on.travels.len()
    );
    assert_eq!(on.travels.len(), off.travels.len());
    for (travel_on, travel_off) in on.travels.iter().zip(&off.travels) {
        assert_eq!(travel_on.rate, 4, "expected reduced-motion rate 4");
        assert_eq!(travel_off.rate, 1, "expected normal rate 1");
        assert_eq!(travel_on.recorded_ns, travel_off.recorded_ns);
        let expected_quarter = travel_on.recorded_ns.div_ceil(4);
        assert!(
            travel_on.real_ns <= expected_quarter + 1,
            "expected travel real duration {} ns to be within quarter duration {} ns",
            travel_on.real_ns,
            expected_quarter
        );
        assert_eq!(travel_off.real_ns, travel_off.recorded_ns);
    }

    // 4. A sheet opened during the game is fully shown on the frame after it opens.
    assert_eq!(
        on.settings_panel_opacity.to_bits(),
        1.0_f32.to_bits(),
        "expected settings panel at full opacity on the frame after opening with reduced motion on"
    );
    assert!(
        off.settings_panel_opacity < 1.0,
        "expected settings panel to still be fading in ({}) when reduced motion is off",
        off.settings_panel_opacity
    );
}

#[test]
fn motion_checks_pass_on_the_recording_with_reduced_motion_off() {
    let mut page = pages::page(RECORDING, Side::YOU, SizeClass::Regular, WINDOW)
        .unwrap_or_else(|why| panic!("{RECORDING}: {why}"))
        .with_tier(Tier::Enhanced);
    let checked = page.check_all(Mode::EveryTick);
    assert!(
        checked.faults.is_empty(),
        "expected no motion/interface faults on {RECORDING}, got: {:?}",
        checked.faults
    );
}
