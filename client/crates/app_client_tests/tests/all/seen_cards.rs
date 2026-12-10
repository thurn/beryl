//! Seen Cards holds the script in place until its own button is pressed.

use app_client::Input;
use kit_base::atlas::Tier;
use kit_frame::frame::Role;
use kit_ui::input::{Input as DeviceInput, Insets, Size};
use vellum_messages::Msg;
use vellum_protocol::protocol::{SeenCard, Side, Why, ZoneName};
use vellum_protocol::script::{Act, Fact, SeenCards, Table};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

use super::flat_layer::{centre, edges, find};
use super::hud::has;
use super::touch::{client_in, tap};

const MS: u64 = 1_000_000;

#[test]
fn done_resumes_a_private_look_in_each_layout_and_tier() {
    for size in [
        Size {
            width: 1600.0,
            height: 900.0,
        },
        Size {
            width: 393.0,
            height: 852.0,
        },
    ] {
        for tier in [Tier::Baseline, Tier::Enhanced] {
            let mut builder = ViewBuilder::sample();
            builder.script(ScriptBuilder::reset().build());
            let start = builder.update();
            let seen = *start
                .view
                .players
                .at(Side::OPPONENT)
                .library
                .last()
                .unwrap();
            let later = builder
                .card(ZoneName::Graveyard, Side::OPPONENT, "Island")
                .clone();
            let mut script = ScriptBuilder::default();
            script.beat([Act::Set {
                fact: Fact::SeenCards {
                    look: SeenCards {
                        title: Msg::literal("Seen Cards"),
                        done: Msg::literal("Done"),
                        cards: vec![SeenCard {
                            slot: seen,
                            name: "Island".to_owned(),
                            other_face: None,
                        }],
                    },
                },
            }]);
            script.beat([Act::Appear {
                from: ZoneName::Nowhere,
                why: Why::Effect,
                object: later.clone(),
                at: None,
                item: None,
            }]);
            builder.script(script.build().timed(&Table::of(&start.view)));
            let mut client = client_in(start, size, Insets::default());
            client.record();
            client.handle(Input::Device(DeviceInput::Tier(tier)));
            client.handle(Input::Update(Box::new(builder.update())));
            client.frame(MS);
            client.frame(2 * MS);
            let target_points = client.table().profile().data().checks.target_points;
            let frame = client.frame(2_000 * MS);
            assert!(has(frame, Role::Text, "Seen Cards"));
            assert!(has(frame, Role::Region, &format!("Island #{}", seen.0)));
            let done = find(frame, Role::Button, "Done");
            let (_, top, _, bottom) = edges(frame, done);
            assert!(bottom - top >= target_points);
            let at = centre(frame, done);
            assert!(client.table().rest(usize::from(later.slot.0)).is_none());
            assert!(client.next_command().is_none());

            assert!(
                client
                    .layer_mut()
                    .pointer_target(at, true, None)
                    .and_then(|target| target.press)
                    .is_some(),
                "Done at {at:?} should be reachable in {size:?}, {tier:?}"
            );
            tap(&mut client, 0, at);
            assert_eq!(
                client.history().first().map(|r| r.pauses.len()),
                Some(1),
                "the tap should acknowledge in {size:?}, {tier:?}"
            );
            client.frame(2_001 * MS);
            let frame = client.frame(3_000 * MS);
            assert!(!has(frame, Role::Text, "Seen Cards"));
            assert!(client.table().rest(usize::from(later.slot.0)).is_some());
            assert!(
                client.next_command().is_none(),
                "Done is not a game command"
            );
        }
    }
}
