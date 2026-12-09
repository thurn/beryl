//! Neighbouring values of instructions that put objects onto the battlefield.

use vellum_card::{Effect, Players, PutOnto};

use super::{Kind, LINKED, leak, objects, players};

pub(super) fn put_onto(onto: &'static PutOnto, add: &mut impl FnMut(Kind, String, Effect)) {
    let mut put = |kind, name: String, changed: PutOnto| {
        add(kind, name, Effect::PutOntoBattlefield(leak(changed)));
    };
    for (name, objects) in objects(onto.objects) {
        put(Kind::EffectObjects, name, PutOnto { objects, ..*onto });
    }
    match onto.under {
        Some(player) => {
            put(
                Kind::PutController,
                "under owners".to_owned(),
                PutOnto {
                    under: None,
                    ..*onto
                },
            );
            for (name, player) in players(player) {
                put(
                    Kind::PutController,
                    name,
                    PutOnto {
                        under: Some(player),
                        ..*onto
                    },
                );
            }
        }
        None => put(
            Kind::PutController,
            "under Players::You".to_owned(),
            PutOnto {
                under: Some(Players::You),
                ..*onto
            },
        ),
    }
    put(
        Kind::PutTapped,
        format!("tapped {}", !onto.tapped),
        PutOnto {
            tapped: !onto.tapped,
            ..*onto
        },
    );
    put(
        Kind::PutLink,
        format!("{LINKED}{}", !onto.linked),
        PutOnto {
            linked: !onto.linked,
            ..*onto
        },
    );
}
