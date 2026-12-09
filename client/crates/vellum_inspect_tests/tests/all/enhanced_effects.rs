//! Enhanced recordings must draw their declared effects while passing the per-frame audit.

use std::collections::{BTreeMap, BTreeSet};

use app_client::driver::{Duration, Mode, TICK};
use kit_base::pose::Pose;
use kit_frame::frame::{Frame, Material, Role, StateBits, Vfx, sprites};
use kit_ui::input::Tier;
use serde::Deserialize;
use vellum_inspect::cli::{Options, Spec, open};
use vellum_inspect::scene::Scene;
use vellum_protocol::protocol::{Side, ZoneName};
use vellum_protocol::script::Verb;

#[derive(Deserialize)]
struct MotionRecordings {
    enhanced: BTreeMap<String, Vec<Witness>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Witness {
    scene: String,
    vfx: Option<Vfx>,
    style: Option<u16>,
    motion: Option<Motion>,
    hover: Option<Hover>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Motion {
    Trail,
    Strike,
    HandJostle,
}

#[derive(Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
struct Hover {
    at: String,
    view: usize,
    card: String,
}

#[derive(Default)]
struct Drawn {
    vfx: BTreeSet<(u16, u16)>,
    trail_colors: usize,
    defeat_anchors: Option<DefeatAnchors>,
}

struct DefeatAnchors {
    positions: [[f32; 3]; 2],
    seen: [bool; 2],
}

impl Drawn {
    fn observe(&mut self, frame: &Frame) {
        assert_eq!(frame.tier, Tier::Enhanced);
        let mut colors = BTreeSet::new();
        for draw in frame.draws.iter().filter(|draw| draw.tint[3] > 0) {
            if draw.is_vfx() {
                self.vfx.insert((draw.uv[0], draw.uv[3]));
                if draw.uv[0] == Vfx::Defeat as u16
                    && draw.uv[3] == 1
                    && let Some(anchors) = &mut self.defeat_anchors
                {
                    let position = [draw.model[3], draw.model[7], draw.model[11]];
                    for (anchor, seen) in anchors.positions.iter().zip(&mut anchors.seen) {
                        let distance_squared: f32 = position
                            .iter()
                            .zip(anchor)
                            .map(|(a, b)| (a - b).powi(2))
                            .sum();
                        // The effect is lifted slightly above its target to avoid z-fighting.
                        *seen |= distance_squared < 100.0;
                    }
                }
            }
            if draw.material == Material::Streak as u8 && draw.uv == sprites::COMET.rect {
                let [r, g, b, _] = draw.tint;
                colors.insert([r, g, b]);
            }
        }
        self.trail_colors = self.trail_colors.max(colors.len());
    }

    fn shows(&self, vfx: Vfx, style: Option<u16>) -> bool {
        self.vfx
            .iter()
            .any(|&(kind, seen)| kind == vfx as u16 && style.is_none_or(|want| seen == want))
    }
}

/// Compare resting hand cards just as the picture begins shaking. Their poses exclude
/// the renderer's whole-picture shake, so a pose change witnesses the separate hand jolt.
#[derive(Default)]
struct HandJolt {
    shook: bool,
    previous: BTreeMap<u32, Pose>,
    seen: bool,
}

impl HandJolt {
    fn observe(&mut self, frame: &Frame) {
        let shakes = frame.shake.length_squared() > 0.0;
        let hands: BTreeMap<_, _> = frame
            .resolved
            .iter()
            .filter(|card| {
                card.role == Role::Card
                    && card.place.label().starts_with("hand.")
                    && !card.state.has(StateBits::MOVING)
            })
            .filter_map(|card| card.pose.map(|pose| (card.id.0, pose)))
            .collect();
        if shakes && !self.shook && hands.keys().eq(self.previous.keys()) {
            self.seen |= hands
                .iter()
                .any(|(id, pose)| pose.rotation.dot(self.previous[id].rotation).abs() < 0.999_999);
        }
        self.previous = hands;
        self.shook = shakes;
    }
}

fn check_options(scene: &str) -> Options {
    let args = [scene, "--tier", "enhanced"].map(str::to_owned);
    Options::parse(
        "check",
        &args,
        Spec {
            recording: true,
            ..Spec::default()
        },
    )
    .unwrap_or_else(|why| panic!("{scene}: {why}"))
}

fn check_hover(replay: &mut Scene, hover: &Hover, drawn: &mut Drawn) -> usize {
    let Scene::Recording(page) = replay else {
        panic!("a hover witness needs a recorded game");
    };
    page.set_reply_delay(hover.view, Duration::from_millis(60_000));
    page.seek(&hover.at.parse().expect("a replay moment"))
        .expect("the recording reaches the hover prompt");
    page.step(Duration::from_millis(300));
    page.try_act(
        &format!("hover {}", hover.card)
            .parse()
            .expect("a hover action"),
    )
    .expect("the pointer can reach the hover target");
    page.set_looking(true);
    let mut arrows = Vec::new();
    // Sample 600 ms, including both the 400 ms entrance and the continuing shimmer.
    let frames = 37;
    for _ in 0..frames {
        page.check_since(&mut arrows, |_| false);
        drawn.observe(page.frame());
        page.step(TICK);
    }
    frames
}

/// Replays each distinct fixture once, even when it demonstrates several effects. The same
/// frames that pass the interface audit must also draw the declared effect.
#[test]
fn enhanced_effect_fixtures_pass_every_tick() {
    let text = vellum_test_files::read_to_string("data/client/motion-recordings.json")
        .expect("the motion recording map is readable");
    let file: MotionRecordings = serde_json::from_str(&text).expect("the motion recording map");
    assert!(
        file.enhanced.len() >= 35,
        "the Enhanced effect inventory lost entries"
    );
    let mut runs: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (effect, witnesses) in &file.enhanced {
        assert!(!witnesses.is_empty(), "{effect} needs a witness");
        for witness in witnesses {
            runs.entry((&witness.scene, witness.hover.as_ref()))
                .or_default()
                .push((effect, witness));
        }
    }
    let mut frames = 0;
    let mut failures = Vec::new();
    let mut unverified = BTreeSet::new();
    for ((scene, hover), witnesses) in &runs {
        let options = check_options(scene);
        let mut replay = open(&options).unwrap_or_else(|why| panic!("{scene}: {why}"));
        let mut drawn = Drawn::default();
        if scene.as_str() == "game-over-library" {
            let Scene::Recording(page) = &replay else {
                panic!("game-over-library must be a recording");
            };
            let table = page.table();
            drawn.defeat_anchors = Some(DefeatAnchors {
                positions: [
                    table.player_pose(Side::You).position.to_array(),
                    table
                        .pile_top_pose(Some(Side::You), ZoneName::Library, 0)
                        .position
                        .to_array(),
                ],
                seen: [false; 2],
            });
        }
        let mut jolt = witnesses
            .iter()
            .any(|(_, witness)| matches!(witness.motion, Some(Motion::HandJostle)))
            .then(HandJolt::default);
        if let Some(hover) = hover {
            frames += check_hover(&mut replay, hover, &mut drawn);
        } else {
            let checked = replay.check_observing(Mode::EveryTick, |frame| {
                drawn.observe(frame);
                if let Some(jolt) = &mut jolt {
                    jolt.observe(frame);
                }
            });
            frames += checked.frames;
            if !checked.faults.is_empty() {
                let fault = &checked.faults[0];
                failures.push(format!(
                    "{scene}: {} faults, first at {} ms: {}",
                    checked.faults.len(),
                    fault.at / 1_000_000,
                    fault.message
                ));
                unverified.extend(witnesses.iter().map(|(effect, _)| *effect));
            }
        }
        for (effect, witness) in witnesses {
            let shown = match (witness.vfx, witness.motion) {
                (Some(vfx), None) => drawn.shows(vfx, witness.style),
                (None, Some(Motion::Trail)) => drawn.trail_colors >= 3,
                (None, Some(Motion::Strike)) => varied_strikes(&mut replay),
                (None, Some(Motion::HandJostle)) => jolt.as_ref().is_some_and(|jolt| jolt.seen),
                _ => panic!("{effect} must declare a VFX kind or motion"),
            };
            if !shown {
                failures.push(format!(
                    "{scene}: {effect} did not appear (VFX {:?})",
                    drawn.vfx
                ));
                unverified.insert(effect);
            }
        }
        if let Some(anchors) = &drawn.defeat_anchors
            && anchors.seen != [true, true]
        {
            failures.push(format!(
                "{scene}: style-1 defeat bursts at avatar and library: {:?}",
                anchors.seen
            ));
            unverified.extend(witnesses.iter().map(|(effect, _)| *effect));
        }
    }
    let total = file.enhanced.len();
    let summary = format!(
        "{}/{total} effects passed Enhanced in {} replays and {frames} frames",
        total - unverified.len(),
        runs.len()
    );
    assert!(failures.is_empty(), "{summary}\n{}", failures.join("\n"));
    println!("{summary}");
}

fn varied_strikes(replay: &mut Scene) -> bool {
    let Scene::Recording(page) = replay else {
        return false;
    };
    let durations: BTreeSet<_> = page
        .timeline()
        .into_iter()
        .filter(|step| step.verb == Verb::Strike)
        .map(|step| step.to - step.from)
        .collect();
    durations.len() >= 3
}
