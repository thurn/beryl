//! How a step is played: the records the session sends beside a script so that both clients
//! time it the same way, and the rules that fill them in. The records are the web interface's
//! `Timing` and `Effect` records (`ui/src/stage/tracks.ts`) with the same meanings. These
//! rules are the only place a step's case, waits and effects are chosen: both clients play
//! the timing they are sent. Times are in milliseconds.
//!
//! The rules read the design language's data (`data/ui-conventions.json`, `verbs` and
//! `effects`): a verb's duration, delay and stagger and its curve, a case's own where the
//! verb has several, and the effects each verb's steps begin.

mod acts;
mod batch;
mod bolt;
mod cases;
mod conventions;
mod mill;
mod own;
#[cfg(test)]
mod rules;
#[cfg(test)]
mod tests;

pub use cases::case_of;
pub use own::{OwnStep, OwnTiming, OwnTimings, own_timings};

use std::ptr;

use serde::{Deserialize, Serialize};

use self::acts::{
    draws, draws_to_read, hidden_arrival_showcase, meets, next_zone, same_hidden_arrival,
};
use self::batch::batched;
use self::conventions::{Band, Conventions, curve, snap};
use super::{Act, Arrow, Fact, Notice, Script, Span, Stream, Subject, Table, Tally, Verb, replay};
use crate::protocol::{CardHandling, ObjectId, ObjectView, ZoneName};

/// How one step is played. Times are in milliseconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // Each flag is one independent rule of the wire format.
pub struct StepTiming {
    /// The verb's case in `data/ui-conventions.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<String>,
    /// How long its motion takes.
    pub duration: f64,
    /// How long after its turn comes it begins.
    pub delay: f64,
    /// How long the next step waits for its turn.
    pub stagger: f64,
    /// The easing of its motion.
    pub curve: Curve,
    /// For a step that moves several cards one after another, how long each one moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<f64>,
    /// It takes the turn of the step before it.
    pub with: bool,
    /// It waits until the steps of its beat that move these have ended.
    pub after: Vec<Subject>,
    /// It ends a span, and waits until the span has stood whole this long.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<f64>,
    /// What follows it waits until it is over.
    pub leads: bool,
    /// Its beat does not wait for it.
    pub passes: bool,
    /// It waits until nothing passes over the table.
    pub alone: bool,
    /// Its act is applied as its delay begins.
    pub opens: bool,
    /// Its act is applied with the step before's.
    pub ahead: bool,
    /// How long what it left room for takes to close up after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closes: Option<f64>,
    /// How what it makes room among (the cards whose resting place its act changed but that
    /// it does not move itself) goes to its new place. Where `opens` or `closes` is set, it
    /// says when that room is made instead, except for the cards of a hand that regroup in the
    /// time [`Room::For`] gives.
    #[serde(default)]
    pub room: Room,
    /// For a verb whose motion has named phases (a strike's poise and hit), where each phase
    /// begins, as a share of the step, in the order the motion reaches them.
    #[serde(default)]
    pub phases: Vec<Phase>,
    /// Which of its verb's motion profiles it plays, by index in the data, for a verb with
    /// several: a strike's power band (`bands` in `data/ui-conventions.json`). 0 for a verb
    /// with one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub profile: u8,
    /// The effects it begins.
    pub effects: Vec<StepEffect>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero(profile: &u8) -> bool {
    *profile == 0
}

/// How what a step makes room among goes to its new place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Room {
    /// Over the step.
    #[default]
    Step,
    /// The cards that stay in a hand as a card joins or leaves it, or as a prompt holds some
    /// of them up, go to their new places in `ms`, easing out, from when the step's act is
    /// applied, whatever the step's own time (`regroup` in the data). Whatever else the step
    /// makes room among does so over the step.
    For { ms: f64 },
    /// From `share` of the way through the step to its end: a permanent that taps turns where
    /// it lies, and only then does its row make room (the `tap` verb's `room` in the data).
    From { share: f64 },
}

/// One named phase of a step's motion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Phase {
    /// The phase's name in the data (`poise`, `hit`).
    pub name: String,
    /// Where it begins, as a share of the step from 0 to 1.
    pub at: f64,
}

/// An effect a step begins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepEffect {
    /// The effect's name in the data.
    pub name: String,
    /// The edge of the step it begins at.
    pub when: Edge,
    /// What it is on, where that is not the step's own subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Subject>,
    /// Whose colors it is drawn in, where that is not what it is on: the flash of a bolt on
    /// the permanent it destroys is in the colors of the spell that fired it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<Subject>,
    /// How far through the step it begins, from 0 to 1, where that is not an edge of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<f64>,
    /// How long it lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// How long after it begins it starts to show.
    pub delay: f64,
    /// The easing of the effect.
    pub curve: Curve,
}

/// The easing of a motion or an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Curve {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// An end of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Start,
    End,
}

/// The data's timing of the step `act`, which finds the table `found`: its case's, or its
/// verb's, changed by the rules below, and the case it is of. `before` is the act of the step
/// before it in its beat, and `beside` the acts of the whole beat. Its effects are left empty:
/// [`effects_of`] gives them.
pub fn timing_of(act: &Act, found: &Table, before: Option<&Act>, beside: &[&Act]) -> StepTiming {
    let case = case_of(act, found, beside);
    let timing = StepTiming {
        case: case.map(str::to_owned),
        room: room_of(act, found),
        ..motion(act, found, case, before, beside)
    };
    if matches!(
        act,
        Act::Set {
            fact: Fact::SeenCards { .. }
        }
    ) {
        // Give the pause a clock tick of its own, before any following instant changes.
        return StepTiming {
            duration: 1.0,
            ..timing
        };
    }
    // A strike lasts as long as its power band says, whatever its case.
    match band_of(act, found, before) {
        Some(profile) => {
            let band = Conventions::get().strike(profile);
            StepTiming {
                duration: band.duration,
                profile,
                phases: phases_of(band),
                ..timing
            }
        }
        None => timing,
    }
}

/// The power band of the step `act`, if it is a strike, which finds the table `found`; `before`
/// is the act of the step before it in its beat. The band is the striking creature's power's,
/// as Arena picks its attack spline by `CardData_Power`, or the damage it deals where the table
/// shows it with no power. The blow a creature deals back plays in the band of the strike it
/// answers, so that the two meet half way at one time.
fn band_of(act: &Act, found: &Table, before: Option<&Act>) -> Option<u8> {
    let striking = if meets(act, before) { before? } else { act };
    let Act::Strike { source, amount, .. } = striking else {
        return None;
    };
    let power = found
        .objects
        .get(source)
        .and_then(|object| object.pt)
        .map_or(i32::from(*amount), |pt| pt.power);
    Some(Conventions::get().strike_band(power))
}

/// How what the step `act` makes room among goes to its new place. A permanent's row makes
/// room once it has turned, if it taps or untaps. The cards that stay in a hand go to their
/// new places in a sixth of a second if `act` takes a card into or out of a hand or the
/// opponent handles a hand: Arena's regroup in that time whatever the card's flight takes
/// (`SswBO8aOOgc 20:28.35` to `20:28.53` for a draw, `20:11.68` to `20:11.85` for a cast), and
/// moving them over the whole of a draw's flight read as a slow reshape of the hand. A card
/// that vanishes from a hand leaves its room to close once it has gone, as everything does
/// after a `vanish`.
fn room_of(act: &Act, found: &Table) -> Room {
    let data = Conventions::get();
    match act {
        Act::Vanish { .. } => Room::Step,
        Act::Tap { .. } => Room::From {
            share: data.turned(),
        },
        _ if touches_hand(act, found) => Room::For { ms: data.regroup() },
        _ => Room::Step,
    }
}

/// Whether `act` takes a card into or out of a hand, moves one within it, or has the opponent
/// handle a hand's cards: whether the other cards of a hand may move to new places.
fn touches_hand(act: &Act, found: &Table) -> bool {
    let in_hand = |slot: ObjectId| {
        found
            .objects
            .get(&slot)
            .is_some_and(|object| object.zone == ZoneName::Hand)
    };
    let record = |object: &ObjectView| object.zone == ZoneName::Hand || in_hand(object.slot);
    match act {
        Act::Fly { from, object, .. } | Act::Appear { from, object, .. } => {
            *from == ZoneName::Hand || record(object)
        }
        Act::Lift {
            handling: CardHandling::Hand { .. },
            ..
        } => true,
        Act::Set {
            fact: Fact::Object { object },
        } => record(object),
        Act::Set {
            fact: Fact::Forget { slots },
        } => slots.iter().copied().any(in_hand),
        _ => carried(act).is_some_and(record),
    }
}

/// Where each named phase of a strike of `band` begins: its poise and its hit.
fn phases_of(band: Band) -> Vec<Phase> {
    vec![
        Phase {
            name: "poise".to_owned(),
            at: band.poise,
        },
        Phase {
            name: "hit".to_owned(),
            at: band.hit,
        },
    ]
}

/// [`timing_of`] but for its case.
#[allow(clippy::too_many_lines)] // One rule after another.
fn motion(
    act: &Act,
    found: &Table,
    case: Option<&'static str>,
    before: Option<&Act>,
    beside: &[&Act],
) -> StepTiming {
    let data = Conventions::get();
    // An ability that has finished is no verb's median: it is removed at once (UI Conventions,
    // "A finished ability"; Arena's is gone between two frames), and what it left room for
    // then closes up.
    if let Act::Vanish {
        subject: Subject::Ability { .. },
        ..
    } = act
    {
        return StepTiming {
            closes: data.closes(Verb::Vanish, "ability finished"),
            ..snap()
        };
    }
    // So is a card's name learned where it lies in no one's sight (a look at your own library,
    // which its prompt shows): only a permanent turns over (UI Conventions, "A card turning
    // face up").
    if let Act::Flip { object } = act
        && object.zone != ZoneName::Battlefield
    {
        return snap();
    }
    let own = data.timing(act.verb(), case);
    // The badge changes after the energy has crossed the table. A resolving ability
    // that leaves in this beat also stays in place long enough to show the transfer.
    if matches!(
        act,
        Act::Streak {
            stream: Stream::Energy,
            ..
        }
    ) {
        return StepTiming { leads: true, ..own };
    }
    if case == Some("attachment returns to row")
        && let Some(host) = act
            .object()
            .and_then(|object| found.objects.get(&object.slot))
            .and_then(|object| object.attached_to)
    {
        return StepTiming {
            after: vec![Subject::Object { slot: host }],
            ..own
        };
    }
    // A permanent that taps and then leaves in one beat (a Treasure, tapped and sacrificed for
    // mana: its payment is one event of the rules) has done turning as it begins to go, and
    // leaves from where it lay turned (UI Conventions, "streak": "Mana leaves as its source
    // begins to turn").
    if matches!(act, Act::Vanish { .. } | Act::Fly { .. })
        && let Some(mover) = mover_of(act)
    {
        let at = beside
            .iter()
            .position(|other| ptr::eq(*other, act))
            .unwrap_or(0);
        let turned = beside[..at]
            .iter()
            .any(|other| matches!(other, Act::Tap { .. }) && mover_of(other) == Some(mover));
        if turned {
            return StepTiming {
                after: vec![mover],
                ..own
            };
        }
    }
    // An arrow or a line is no turn of its beat: it goes with the step that calls for it and
    // holds up none after it. Each is cut in a frame as it ends, as Arena's is
    // (data/arena-motion.json, point: "It is cut, not faded, when it ends"), and what follows
    // waits for that. An arrow or a line of combat is drawn between things at rest: it waits
    // for the spell or ability it leaves to land. The line from an ability to its source does
    // not: it stretches as the ability lifts. The marks of one beat come up together, their
    // delay after its turn comes.
    if let Act::Point { span, .. } | Act::Mark { span, .. } = act {
        // What says "this, at that" is read before it goes: its end waits until it has stood
        // whole for the end's delay, and then nothing waits between its going and what it
        // pointed at moving (UI Conventions, Verbs, point). The line to a source says only
        // where an ability came from, which its lift has shown: its end waits its own delay
        // from the beat's start, the ability staying that moment after what it did, and the
        // two then go together.
        let led = matches!(act, Act::Point { .. });
        let to_source = matches!(
            act,
            Act::Point {
                arrow: Arrow::Source,
                ..
            }
        );
        if *span == Span::End {
            let read = led && !to_source;
            return if read {
                StepTiming {
                    delay: 0.0,
                    hold: Some(own.delay),
                    with: true,
                    leads: true,
                    ..own
                }
            } else {
                StepTiming { with: led, ..own }
            };
        }
        let after = match act {
            Act::Point { from, to, .. } if !to_source => [*from, *to]
                .into_iter()
                .filter(|end| !matches!(end, Subject::Player { .. }))
                .collect(),
            _ => Vec::new(),
        };
        return StepTiming {
            with: led,
            after,
            ..own
        };
    }
    // An announcement passes over the table while play goes on under it (UI Conventions,
    // Verbs, announce; Arena's cards move under its turn banner, `IEXcjBn3BXk 19:35.7`): its
    // beat does not wait for it. A coin is waited for: what follows it is what it decided. And
    // it has the table to itself: it is thrown only once the turn's banner has gone, so that
    // its flight is all that moves mid-table (Arena's outlasts its banner,
    // `WCknTZNbraE 17:22.13`).
    if let Act::Announce { notice } = act {
        let coin = matches!(notice, Notice::Coin { .. });
        return StepTiming {
            passes: !coin,
            alone: coin,
            ..own
        };
    }
    // A row opens for the permanent that appears in it before that is seen: it has made room
    // by the end of the delay (Arena's token is whole in its own slot from its first frame,
    // `UrGalw_f35w 17:38.63`). A hand dealt has no neighbours to move.
    // The cards of one zone come together and the next zone's a set time after (UI
    // Conventions, "A whole table leaving"), so a permanent that is the last of its zone to
    // appear holds up the next.
    let zoned = next_zone(act, beside)
        .then(|| data.stagger(act.verb(), "next zone"))
        .flatten();
    if let Act::Appear { object, .. } = act
        && object.zone == ZoneName::Battlefield
    {
        return StepTiming {
            opens: true,
            stagger: zoned.map_or(own.stagger, |zoned| own.stagger.max(zoned)),
            ..own
        };
    }
    // The cards of one draw are all in the hand as the first leaves the library: the hand
    // opens their places once, and each card then flies to a place that stays where it is.
    // Compress multi-draw stagger so total stagger time never exceeds `batch::BATCH_STAGGER`.
    if draws(act) {
        let count = beside.iter().filter(|other| draws(other)).count();
        return StepTiming {
            ahead: true,
            stagger: batched(own.stagger, count),
            ..own
        };
    }
    // The blow a creature deals back is one with the strike at it, and cards put onto the
    // battlefield together from hidden choices leave their hands together.
    if meets(act, before) || same_hidden_arrival(act, before) {
        return StepTiming { with: true, ..own };
    }
    if let Some(card) = hidden_arrival_showcase(act, beside) {
        return StepTiming {
            after: vec![card],
            ..own
        };
    }
    // The mana count updates as the source flashes, while the streak is still in flight.
    if let Act::Count {
        tally: Tally::Pool { player, .. },
    } = act
        && matches!(before, Some(Act::Streak {
            stream: Stream::Mana { .. },
            to: Subject::Player { player: recipient },
            ..
        }) if player == recipient)
    {
        return StepTiming {
            delay: 0.0,
            with: true,
            ..own
        };
    }
    if let Act::Count {
        tally: Tally::Life { player, .. },
    } = act
    {
        // The life a streak of damage takes from a player goes as the streak lands on them.
        if let Some(
            streak @ Act::Streak {
                stream: Stream::Damage,
                to: Subject::Player { player: hit },
                ..
            },
        ) = before
            && hit == player
        {
            return StepTiming {
                delay: timing_of(streak, found, None, beside).duration,
                with: true,
                ..own
            };
        }
        // The life a strike takes from a player goes as its blow lands on them, not its own
        // delay after the strike's turn: the total flares on the frame the creature reaches
        // it.
        if let Some(
            strike @ Act::Strike {
                to: Subject::Player { player: hit },
                ..
            },
        ) = before
            && hit == player
        {
            let lands = band_of(strike, found, None).map_or(0.0, |band| {
                let band = data.strike(band);
                band.hit * band.duration
            });
            return StepTiming {
                delay: lands,
                with: true,
                ..own
            };
        }
    }
    // A look at several cards of a library takes them off it one after another, each as long
    // as one alone (Arena's leave about 0.5 s apart: the data's stagger).
    if let Act::Lift {
        span: Span::Begin,
        handling: CardHandling::Library { count, .. },
    } = act
    {
        let count = f64::from(count.unwrap_or(0));
        if count > 1.0 && own.duration > 0.0 {
            return StepTiming {
                duration: own.duration + (count - 1.0) * own.stagger,
                each: Some(own.duration),
                ..own
            };
        }
    }
    // What follows a countered spell in its beat, the spell that countered it, waits until it
    // is gone, which is as its step ends (UI Conventions, "A countered spell": "It leaves
    // before the spell that countered it").
    if case == Some("countered") {
        return StepTiming {
            stagger: own.duration,
            ..own
        };
    }
    // One card of a batch leaving for exile begins a set time after the one before (UI
    // Conventions, "A batch exile": one at a time, about 0.3 s apart). Arena's instances are
    // of single cards, so the case's own values have no stagger for it.
    if case == Some("exiled")
        && let Some(stagger) = data.stagger(Verb::Vanish, "exiled")
    {
        return StepTiming { stagger, ..own };
    }
    // Cards that leave or come to several zones in one beat do so zone by zone: those of one
    // zone go together, and the next zone's begin a set time after (UI Conventions, "A whole
    // table leaving"). A subgame's start or end takes every card of the game left behind at
    // once and puts the new game's there, and 16 cards breaking up in four zones at once
    // read as no move at all.
    // A batch of cards flying out of a graveyard or exile in one beat staggers no longer than a
    // batch of draws does: Day's Undoing late in a game shuffled 49 cards from graveyards into
    // libraries one every 0.33 s, about 16 s, before its seven-card draws began. Cards leaving
    // a hand keep their stagger, since the hand regroups after each, and so do cards dealt from
    // a library, which a phone's pile at the window's edge turns over as they leave. Cards
    // exiled from a library are the exception: Doomsday exiles all but five of a library,
    // forty cards late in a game, which at a draw's stagger took over six seconds where Arena
    // takes the rest away in about half a second (`XQi0k3X_Zu0 6:00.0`). A whole library milled
    // (a Balustrade Spy reveals cards until a land) is the same: Arena streams it in small groups
    // (`tovCPHl-gOM 26:20.0`), so a long mill is compressed to the same total.
    let from_pile = |act: &Act| {
        matches!(act, Act::Fly { from, object, .. }
            if matches!(from, ZoneName::Graveyard | ZoneName::Exile)
                || (*from == ZoneName::Library && object.zone == ZoneName::Exile))
    };
    // The first start to the last of a mill is capped, not the share of each card, so a few
    // milled cards keep Arena's 0.4 s stagger (`tovCPHl-gOM 14:55.15`).
    let milled = |act: &Act| {
        matches!(act, Act::Fly { from, object, .. }
            if *from == ZoneName::Library && object.zone == ZoneName::Graveyard)
    };
    let own = if milled(act) {
        let count = beside.iter().filter(|other| milled(other)).count();
        StepTiming {
            stagger: batch::milled(own.stagger, count),
            ..own
        }
    } else if from_pile(act) {
        let count = beside.iter().filter(|other| from_pile(other)).count();
        StepTiming {
            stagger: batched(own.stagger, count),
            ..own
        }
    } else {
        own
    };
    if let Some(stagger) = zoned {
        return StepTiming {
            stagger: own.stagger.max(stagger),
            ..own
        };
    }
    own
}

/// The effects the step `act` begins, which finds the table `found`: its verb's that fit it
/// and do not leave its case out (`except`: a land played lands with no flash, as Arena's
/// does), and only its case's own where the case has any (a card that leaves for exile is lost
/// in light, and does not break up besides).
pub fn effects_of(act: &Act, found: &Table, before: Option<&Act>) -> Vec<StepEffect> {
    effects_for(act, None, found, before)
}

fn effects_for(
    act: &Act,
    responsible: Option<Subject>,
    found: &Table,
    before: Option<&Act>,
) -> Vec<StepEffect> {
    let case = case_of(act, found, &[]);
    let data = Conventions::get();
    let band = band_of(act, found, before).map(|band| data.strike(band));
    let duration = band.map_or_else(|| data.timing(act.verb(), case).duration, |b| b.duration);
    let mut effects = effects_in(act, case, None, duration, band);
    if case == Some("crew resolves") {
        let vehicle = cases::crew_source(act, found);
        for effect in &mut effects {
            effect.on = vehicle;
        }
    } else if case == Some("spell copy") {
        let source = cases::spell_copy_source(act, responsible, found);
        for effect in &mut effects {
            effect.on = source;
        }
    }
    effects
}

/// [`effects_of`] for a step of `case` whose cause is `responsible`, which lasts `duration`. An
/// effect the data puts `on` the `cause` is on it, and one that takes its `tint` from it is drawn in its
/// colors. One that begins as a bolt lands (`lands`) and names no time of its own lasts the rest
/// of the step.
fn effects_in(
    act: &Act,
    case: Option<&str>,
    responsible: Option<Subject>,
    duration: f64,
    band: Option<Band>,
) -> Vec<StepEffect> {
    let data = Conventions::get();
    let into = carried(act).map(|object| object.zone);
    let fit: Vec<_> = data
        .uses(act.verb())
        .iter()
        .filter(|used| {
            used.case.as_deref().is_none_or(|own| Some(own) == case)
                && used.into.is_none_or(|zone| Some(zone) == into)
                && !case.is_some_and(|case| used.except.iter().any(|left| left == case))
        })
        .collect();
    let own: Vec<_> = fit
        .iter()
        .copied()
        .filter(|used| used.case.is_some())
        .collect();
    // A streak lands on a card, an ability, a life total or a mana pool. A player's pool
    // can also be the source of a mana streak.
    let struck = match act {
        Act::Strike { to, .. } | Act::Streak { to, .. } => Some(*to),
        _ => None,
    };
    // What a strike leaves is the creature that strikes.
    let source = match act {
        Act::Strike { source, .. } => Some(Subject::Object { slot: *source }),
        Act::Streak {
            from: Some(from),
            stream,
            ..
        } if matches!(stream, Stream::Mana { .. }) || !matches!(from, Subject::Player { .. }) => {
            Some(*from)
        }
        _ => None,
    };
    let chosen = if own.is_empty() { fit } else { own };
    chosen
        .into_iter()
        .filter_map(|used| {
            let look = data.look(&used.effect)?;
            let on = match used.on.as_deref() {
                None => None,
                Some("struck") => Some(struck?),
                Some("source") => Some(source?),
                Some("cause") => Some(responsible?),
                Some("library") => Some(Subject::Player {
                    player: match act {
                        Act::Set {
                            fact:
                                crate::script::Fact::Library { player, .. }
                                | crate::script::Fact::ShuffledLibrary { player, .. },
                        }
                        | Act::Affect {
                            subject: Subject::Player { player },
                            ..
                        } => *player,
                        _ => mill::library(act)?,
                    },
                }),
                Some(_) => return None,
            };
            let tint = match used.tint.as_deref() {
                None => None,
                Some("cause") => Some(responsible?),
                Some(_) => return None,
            };
            let into = match used.when.as_str() {
                "blow" => Some(band?.hit),
                "dash" => Some(band?.poise),
                "lands" => Some(data.lands()),
                _ => None,
            };
            let rest = (used.when == "lands").then(|| duration * (1.0 - data.lands()));
            Some(StepEffect {
                name: used.effect.clone(),
                when: if used.when == "end" {
                    Edge::End
                } else {
                    Edge::Start
                },
                on,
                tint,
                into,
                duration: look.duration.or(rest),
                delay: used.delay.or(look.delay).unwrap_or(0.0),
                curve: curve(look.curve.as_deref()),
            })
        })
        .collect()
}

/// Each step's timing and effects, in playing order, as `script` plays over `before`: the
/// table of the view before, or with a reset, the table of the view the script came with.
/// Each step is timed with the table as it finds it, as [`replay`] plays the script. A step
/// whose act cannot be applied leaves the table as it was; the replay check, which a debug
/// build runs on every script it builds, fails such a script.
pub fn time_script(script: &Script, before: &Table) -> Vec<StepTiming> {
    let mut table = before.clone();
    if let Some(reset) = &script.reset {
        let _ = replay::number(&mut table, reset);
    }
    let mut timings = Vec::with_capacity(script.beats.iter().map(Vec::len).sum());
    for beat in &script.beats {
        let beside: Vec<&Act> = beat.iter().map(|step| &step.act).collect();
        for (i, step) in beat.iter().enumerate() {
            let before = i.checked_sub(1).map(|j| beside[j]);
            let mut timing = timing_of(&step.act, &table, before, &beside);
            timing.effects = effects_for(&step.act, step.cause, &table, before);
            mill::group(&beside, i, &mut timing);
            if let Some(from) = bolt::bolt_from(step, &table) {
                timing = bolt::bolted(&step.act, from, timing);
            }
            timings.push(timing);
            let _ = table.apply(&step.act);
        }
    }
    timings
}

/// The record the act carries as its own `object` field, where it has one.
fn carried(act: &Act) -> Option<&ObjectView> {
    match act {
        Act::Fly { object, .. }
        | Act::Appear { object, .. }
        | Act::Flip { object }
        | Act::Tap { object }
        | Act::Showcase { object } => Some(object),
        Act::Vanish { object, .. } | Act::Strike { object, .. } | Act::Streak { object, .. } => {
            object.as_ref()
        }
        _ => None,
    }
}

/// What the step `act` moves: the creature that strikes, the ability that comes onto the
/// stack or leaves it, or the card its record is of. A port of `moverOf` and `subjectOf` in
/// `tracks.ts`.
#[must_use]
pub fn mover_of(act: &Act) -> Option<Subject> {
    match act {
        Act::Strike { source, .. } => Some(Subject::Object { slot: *source }),
        Act::Emerge { id, .. } => Some(Subject::Ability { id: *id }),
        Act::Vanish { subject, .. } if !matches!(subject, Subject::Player { .. }) => Some(*subject),
        _ => carried(act).map(|object| Subject::Object { slot: object.slot }),
    }
}
