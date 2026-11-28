//! The glows on the life orbs that say whose turn it is, when combat is on and who must decide,
//! as the player sees them: in the Enhanced tier a turn glow in the seat's color on the active
//! player's orb, with spikes during combat, and rays behind the orb of whoever must act; in the
//! Baseline tier only a burst of rays for the decision.

use app_client::{Client, Input};
use beryl_protocol::protocol::{Side, Status, Step};
use kit_frame::frame::{Draw, Frame, Material, Vfx, sprites};
use kit_ui::input::{Input as DeviceInput, Tier};

use super::flat_layer::{client, deciding, prompt};

const MS: u64 = 1_000_000;

/// The sample table on `active`'s turn at `step`, with the viewer deciding when `status` is
/// `None` and in `status` otherwise.
fn table(active: Side, step: Step, status: Option<Status>) -> Input {
    let Input::Update(mut update) = deciding(prompt("Pay {1}{U}")) else {
        unreachable!("deciding gives an update");
    };
    // Turn 0 is the opening, where the orbs are dimmed and wear no glow.
    update.view.turn.number = 3;
    update.view.turn.active = active;
    update.view.turn.step = step;
    if let Some(status) = status {
        update.view.status = status;
    }
    Input::Update(update)
}

/// The VFX records of `frame` that draw `kind`.
fn vfx(frame: &Frame, kind: Vfx) -> Vec<Draw> {
    (frame.draws.iter())
        .filter(|draw| draw.is_vfx() && draw.uv[0] == kind as u16)
        .copied()
        .collect()
}

/// How many glow records of `frame` draw the burst sprite.
fn bursts(frame: &Frame) -> usize {
    (frame.draws.iter())
        .filter(|draw| draw.material == Material::Glow as u8 && draw.uv == sprites::BURST.rect)
        .count()
}

fn enhanced() -> Client {
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    client
}

#[test]
fn the_active_players_orb_glows_in_its_seats_color_and_the_decider_wears_rays() {
    let mut client = enhanced();
    let tints = client.data().hud.avatar_glow.turn_tints;

    // A glow fades in from the first frame that wants it, so each state is drawn once before
    // it is looked at.
    client.handle(table(Side::You, Step::PrecombatMain, None));
    client.frame(100 * MS);
    let frame = client.frame(500 * MS);
    let turn = vfx(frame, Vfx::TurnFrame);
    assert_eq!(turn.len(), 1, "one turn glow, on the viewer's orb");
    assert_eq!(turn[0].tint, tints[0], "the viewer's turn glow is orange");
    assert_eq!(turn[0].uv[3], 0, "no spikes outside combat");
    assert_eq!(
        vfx(frame, Vfx::DecisionGlow).len(),
        1,
        "the viewer must decide"
    );
    assert!(
        frame.ambient_motion,
        "the glows keep a live display turning"
    );

    // The opponent attacks and is thinking: their orb glows blue with spikes and wears the rays.
    client.handle(table(
        Side::Opponent,
        Step::DeclareAttackers,
        Some(Status::Thinking),
    ));
    client.frame(1000 * MS);
    let frame = client.frame(1500 * MS);
    let turn = vfx(frame, Vfx::TurnFrame);
    assert_eq!(turn.len(), 1, "the viewer's turn glow has faded: {turn:?}");
    assert_eq!(turn[0].tint, tints[1], "the opponent's turn glow is blue");
    assert_eq!(turn[0].uv[3], 1, "spikes while combat lasts");
    assert!(
        (turn[0].params[2] - 1.0).abs() < 1e-6,
        "the spikes have grown"
    );
    assert_eq!(
        vfx(frame, Vfx::DecisionGlow).len(),
        1,
        "the opponent must decide"
    );

    // Once the opponent has acted and no one decides, the rays go and the turn glow stays.
    client.handle(table(
        Side::Opponent,
        Step::DeclareAttackers,
        Some(Status::Playing),
    ));
    client.frame(2000 * MS);
    let frame = client.frame(2500 * MS);
    assert!(vfx(frame, Vfx::DecisionGlow).is_empty());
    assert_eq!(vfx(frame, Vfx::TurnFrame).len(), 1);
}

#[test]
fn a_glow_fades_in_rather_than_appearing_at_full_strength() {
    let mut client = enhanced();
    client.handle(table(Side::You, Step::PrecombatMain, None));
    // The first frame that wants the glow starts its fade, at nothing.
    assert!(vfx(client.frame(50 * MS), Vfx::TurnFrame).is_empty());
    let first = vfx(client.frame(100 * MS), Vfx::TurnFrame)[0].params[1];
    let later = vfx(client.frame(150 * MS), Vfx::TurnFrame)[0].params[1];
    let settled = vfx(client.frame(600 * MS), Vfx::TurnFrame)[0].params[1];
    assert!(
        first < later && later < settled,
        "{first} < {later} < {settled}"
    );
    assert!((settled - 1.0).abs() < 1e-6);
}

#[test]
fn the_baseline_tier_draws_a_burst_for_the_decision_and_no_procedural_glow() {
    let mut client = client();
    client.handle(table(Side::You, Step::PrecombatMain, None));
    let frame = client.frame(500 * MS);
    assert!(frame.draws.iter().all(|draw| !draw.is_vfx()));
    assert_eq!(bursts(frame), 1, "a burst behind the deciding viewer's orb");
    client.handle(table(Side::You, Step::PrecombatMain, Some(Status::Playing)));
    assert_eq!(
        bursts(client.frame(600 * MS)),
        0,
        "gone at once when no one decides"
    );
}
