//! The glows on the life orbs that say whose turn it is, when combat is on and who must decide,
//! as the player sees them: in the Enhanced tier a turn glow in the seat's color on the active
//! player's orb, its rim heated during combat, and rays behind the orb of whoever must act; in the
//! Baseline tier only a burst of rays for the decision.

use app_client::{Client, Input};
use kit_frame::frame::{Draw, Frame, Material, Vfx, sprites};
use kit_ui::input::{Input as DeviceInput, Tier};
use vellum_protocol::protocol::{Side, Status, Step};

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
    client.handle(table(Side::YOU, Step::PrecombatMain, None));
    client.frame(100 * MS);
    let frame = client.frame(500 * MS);
    let turn = vfx(frame, Vfx::TurnFrame);
    assert_eq!(turn.len(), 1, "one turn glow, on the viewer's orb");
    assert_eq!(turn[0].tint, tints[0], "the viewer's turn glow is orange");
    assert_eq!(turn[0].uv[3], 0, "no combat heat outside combat");
    assert_eq!(
        vfx(frame, Vfx::DecisionGlow).len(),
        1,
        "the viewer must decide"
    );
    assert!(
        frame.ambient_motion,
        "the glows keep a live display turning"
    );

    // The opponent attacks and is thinking: their orb glows blue with its rim heated and wears the rays.
    client.handle(table(
        Side::OPPONENT,
        Step::DeclareAttackers,
        Some(Status::Thinking),
    ));
    client.frame(1000 * MS);
    let frame = client.frame(1500 * MS);
    let turn = vfx(frame, Vfx::TurnFrame);
    assert_eq!(turn.len(), 1, "the viewer's turn glow has faded: {turn:?}");
    assert_eq!(turn[0].tint, tints[1], "the opponent's turn glow is blue");
    assert_eq!(turn[0].uv[3], 1, "the rim is heated while combat lasts");
    assert!(
        (turn[0].params[2] - 1.0).abs() < 1e-6,
        "the heat is at full strength"
    );
    assert_eq!(
        vfx(frame, Vfx::DecisionGlow).len(),
        1,
        "the opponent must decide"
    );

    // Once the opponent has acted and no one decides, the rays go and the turn glow stays.
    client.handle(table(
        Side::OPPONENT,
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
    client.handle(table(Side::YOU, Step::PrecombatMain, None));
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
    client.handle(table(Side::YOU, Step::PrecombatMain, None));
    let frame = client.frame(500 * MS);
    assert!(frame.draws.iter().all(|draw| !draw.is_vfx()));
    assert_eq!(bursts(frame), 1, "a burst behind the deciding viewer's orb");
    client.handle(table(Side::YOU, Step::PrecombatMain, Some(Status::Playing)));
    assert_eq!(
        bursts(client.frame(600 * MS)),
        0,
        "gone at once when no one decides"
    );
}

/// The panels of `frame` drawn in `tint`.
fn panels(frame: &Frame, tint: [u8; 4]) -> usize {
    (frame.draws.iter())
        .filter(|draw| draw.material == Material::Panel as u8 && draw.tint == tint)
        .count()
}

/// The loser's orb is dark once the table shows the ended game, in both tiers, and wears no turn
/// glow; a draw darkens neither orb. Generic interface checks see no difference between a
/// darkened orb and another, since the darkening is a draw over the orb and not an element.
#[test]
fn the_losers_orb_goes_dark_and_a_draw_darkens_neither() {
    use vellum_protocol::protocol::{LossReason, OutcomeView};
    for tier in [Tier::Baseline, Tier::Enhanced] {
        let mut client = super::flat_layer::client();
        client.handle(Input::Device(DeviceInput::Tier(tier)));
        let tint = client.data().hud.avatar_glow.defeat_tint;
        let over = |outcome| Some(Status::Over { outcome });
        client.handle(table(
            Side::OPPONENT,
            Step::PrecombatMain,
            over(OutcomeView::Win {
                winner: Side::YOU,
                reason: LossReason::Effect,
                by: None,
            }),
        ));
        client.frame(100 * MS);
        let frame = client.frame(500 * MS);
        assert_eq!(
            panels(frame, tint),
            1,
            "the opponent's orb is dark in {tier:?}"
        );
        assert!(
            vfx(frame, Vfx::TurnFrame).is_empty(),
            "the loser, though active, wears no turn glow"
        );

        let mut drawn = super::flat_layer::client();
        drawn.handle(Input::Device(DeviceInput::Tier(tier)));
        drawn.handle(table(
            Side::YOU,
            Step::PrecombatMain,
            over(OutcomeView::Draw),
        ));
        drawn.frame(100 * MS);
        assert_eq!(
            panels(drawn.frame(500 * MS), tint),
            0,
            "a draw darkens no orb"
        );
    }
}

// Draw records reveal shader motion, which the interface checks cannot observe.
#[test]
fn reduced_motion_freezes_both_avatar_glows() {
    for reduced in [false, true] {
        let mut client = enhanced();
        client.handle(Input::Device(DeviceInput::ReduceMotion(reduced)));
        client.handle(table(Side::YOU, Step::DeclareAttackers, None));
        client.frame(100 * MS);
        let first = client.frame(1500 * MS);
        let turn = vfx(first, Vfx::TurnFrame);
        let decision = vfx(first, Vfx::DecisionGlow);
        assert_eq!(turn.len(), 1);
        assert_eq!(decision.len(), 1);
        let next = client.frame(2000 * MS);
        for (kind, before) in [(Vfx::TurnFrame, turn), (Vfx::DecisionGlow, decision)] {
            let after = vfx(next, kind);
            assert_eq!(after.len(), 1);
            if reduced {
                assert_eq!(
                    before[0].params.map(f32::to_bits),
                    after[0].params.map(f32::to_bits)
                );
                assert_eq!(after[0].params[0].to_bits(), 0.0_f32.to_bits());
            } else {
                assert_ne!(before[0].params[0].to_bits(), after[0].params[0].to_bits());
            }
        }
    }
}
