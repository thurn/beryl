//! Pause one seat's presentation at a private look in a resolving effect.

use crate::prompt::wording::SEEN_CARDS;
use crate::protocol::{GameEvent, PlayerView, Status};
use crate::script::{Act, Fact, SeenCards, Step, Subject};
use beryl_messages::Msg;
use beryl_protocol::prompt::ShapeBody;

pub(super) fn step(
    view: &PlayerView,
    at: usize,
    cause: Option<Subject>,
    top: Option<Subject>,
) -> Option<Step> {
    let GameEvent::LookedAt { card, first: true } = view.events.get(at)? else {
        return None;
    };
    let cards: Vec<_> = std::iter::once(card)
        .chain(view.events[at + 1..].iter().map_while(|event| match event {
            GameEvent::LookedAt { card, first: false } => Some(card),
            _ => None,
        }))
        .cloned()
        .collect();
    // The pending question from this same resolution can already display the seen cards.
    if cause.is_some()
        && cause == top
        && let Status::Deciding { decision } = &view.status
        && decision.resolving.is_some()
    {
        let prompt = &decision.prompt;
        let displayed = |slot| {
            prompt.about.contains(&slot)
                || matches!(&prompt.body, ShapeBody::Pick { tray, .. } if tray.contains(&slot))
        };
        if cards.iter().any(|card| displayed(card.slot)) {
            return None;
        }
    }
    let (title, done) = SEEN_CARDS;
    Some(Step {
        act: Act::Set {
            fact: Fact::SeenCards {
                look: SeenCards {
                    title: Msg::literal(title.text),
                    done: Msg::literal(done.text),
                    cards,
                },
            },
        },
        cause,
    })
}
