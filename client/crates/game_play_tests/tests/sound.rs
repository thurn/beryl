#[path = "../../../test_data.rs"]
mod test_data;

use game_play::play::Show;
use game_play::sound::{Cue, Found, cues, id};
use game_table::table::Table;
use kit_base::atlas::Tier;
use kit_frame::frame::{Frame, FrameBuilder, Material, Sprite, sprites};
use vellum_protocol::protocol::{ManaPool, SharedPiles, Side};
use vellum_protocol::script::{Act, Edge, Table as Played, Tally, time_script};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, timing};

#[test]
fn shared_table_tally_uses_player_life_and_mana() {
    let mut view = ViewBuilder::sample().build();
    view.shared = Some(SharedPiles::default());
    view.players.you_mut().life = 20;
    view.players.you_mut().mana = ManaPool {
        white: 2,
        ..Default::default()
    };

    let table = Played::of(&view);
    assert!(table.shared.is_some());
    let timing = timing(0.0);
    let found = Found {
        table: &table,
        earlier: &[],
        timing: &timing,
    };

    let life_loss: Vec<Cue> = cues(
        &Act::Count {
            tally: Tally::Life {
                player: Side::YOU,
                life: 18,
            },
        },
        &found,
    )
    .collect();
    assert_eq!(
        life_loss,
        vec![Cue {
            sound: id("drain"),
            edge: Edge::Start,
            into: None,
        }]
    );

    let mana_spend: Vec<Cue> = cues(
        &Act::Count {
            tally: Tally::Pool {
                player: Side::YOU,
                mana: ManaPool {
                    white: 1,
                    ..Default::default()
                },
            },
        },
        &found,
    )
    .collect();
    assert!(mana_spend.is_empty());
}

// Draw records and sound cues are outside the interface checks for layout and motion.
#[test]
fn reduced_motion_skips_the_life_loss_burst_and_keeps_its_sound() {
    let draw = |reduced| {
        let data = test_data::data();
        let card = data.card.size();
        let window = data.profiles.fallback().usual_window();
        let mut show = Show::new(Table::new(data, window));
        let mut frame = Frame::with_capacity(256, 256, 8192);
        frame.set_reduced_motion(reduced);

        let mut initial = ViewBuilder::sample();
        initial.script(ScriptBuilder::reset().build());
        let mut before = initial.update();
        before.view.players.you_mut().life = 20;
        let mut after = before.clone();
        after.view.players.you_mut().life = 18;
        let mut script = ScriptBuilder::default();
        script.beat([Act::Count {
            tally: Tally::Life {
                player: Side::YOU,
                life: 18,
            },
        }]);
        let script = script.build();
        let timings = time_script(&script, &Played::of(&before.view));
        after.view.script = Some(script);

        show.push(Box::new(before), Vec::new());
        show.push(Box::new(after), timings);
        for now in [0, 250_000_000] {
            let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, card);
            show.frame(now, &mut builder);
            builder.finish();
        }
        frame
    };
    let glow = |frame: &Frame, sprite: Sprite| {
        frame
            .draws
            .iter()
            .copied()
            .find(|draw| draw.material == Material::Glow as u8 && draw.uv == sprite.rect)
    };

    let full = draw(false);
    let reduced = draw(true);
    assert!(glow(&full, sprites::BURST).is_some());
    assert!(glow(&reduced, sprites::BURST).is_none());
    let ring = glow(&full, sprites::RING).expect("the life loss ring is drawn");
    assert_eq!(glow(&reduced, sprites::RING), Some(ring));
    let sounds: Vec<_> = full.sounds.iter().map(|sound| sound.id).collect();
    assert_eq!(sounds, [id("drain")]);
    assert_eq!(reduced.sounds, full.sounds);
}
