//! Building each candidate answer of a decision, with its label.

use beryl_engine::card::{
    AbilityKind, CastingIx, CastingOption, Castings, ChosenKind, Colors, Cost, CostAction,
    CostPart, FaceAbility, FaceIx, ManaColor, ManaCost, Measure, ObjectAbility, Types,
};
use beryl_engine::chosen::ChosenValue;
use beryl_engine::filter::Filter;
use beryl_engine::layout::Queue;
use beryl_engine::state::{CastStep, FaceUpPayment, Pending, StackEntry};
use beryl_engine::two_player::TwoPlayerSeat as _;
use beryl_engine::{
    Candidates, Decision, GameTable, Layout, Observation, Opt, Seat, SlotId, Zone, ZoneKey,
};
use beryl_messages::Msg;

use crate::prompt::wording::text;
use crate::script::Subject;

use super::ObjectId;
use super::{
    Candidate, CandidateView, CastingCost, CastingName, Mana, Side, ability_order, face_name, name,
    side,
};

/// A division's remaining recipients in announcement order. The decision's object set alone
/// loses that order and cannot name players.
pub(crate) fn division_targets<L: Layout>(obs: Observation<'_, L>) -> Option<Vec<Subject>> {
    let Pending::Casting(casting) = obs.shown().pending() else {
        return None;
    };
    let CastStep::DivideDamage { place, .. } = casting.step else {
        return None;
    };
    let entry = obs.stack().last()?;
    let targets = entry.targets.as_slice().get(place.index()..)?;
    let spec = targets.first()?.spec();
    Some(
        targets
            .iter()
            .take_while(|target| target.spec() == spec)
            .filter_map(|target| {
                if let Some(object) = target.as_object() {
                    Some(Subject::Object {
                        slot: ObjectId::of(object.slot),
                    })
                } else {
                    target.as_player().map(|player| Subject::Player {
                        player: side(obs, player),
                    })
                }
            })
            .collect(),
    )
}

/// What each candidate of `d` is called, to the seat `obs` sees for: as the UI names the
/// human's, for the agent's decisions in a report ([`crate::ai`]).
pub(crate) fn candidate_labels<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) -> Vec<String> {
    match &d.candidates {
        Candidates::Objects(_) => (d.object_candidates())
            .map(|slot| name(t, obs, slot).unwrap_or("a hidden card").to_owned())
            .collect(),
        Candidates::Options(opts) => (opts.iter())
            .map(|&o| {
                catalog_label(t, obs, d, o)
                    .unwrap_or_else(|| text(&candidate(t, obs, o).label).to_owned())
            })
            .collect(),
    }
}

/// What candidate `o` of `d` is called where `d` asks for a value of a catalog: the value's
/// name ("Red", "Goblin", "Counterspell", "Another card") in place of its number.
pub(crate) fn catalog_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
    o: Opt<L>,
) -> Option<String> {
    if d.prompt.purpose == beryl_card::Purpose::Modes
        && let Opt::Number(index) = o
    {
        return super::rules_text::mode_label(t, obs, index);
    }
    if d.prompt.purpose == beryl_card::Purpose::Room
        && let Opt::Number(index) = o
    {
        return super::rules_text::room_label(t, obs, d.player, index);
    }
    if matches!(
        d.prompt.purpose,
        beryl_engine::card::Purpose::Wish | beryl_engine::card::Purpose::Companion
    ) && let Opt::Number(index) = o
    {
        return t
            .sideboard_card::<L::Card>(d.player, index)
            .map(|card| t.def(card).name.to_owned());
    }
    let (Some(kind), Opt::Number(n)) = (ChosenKind::of_purpose(d.prompt.purpose), o) else {
        return None;
    };
    ChosenValue::<L>::of_number(kind, n).map(|value| value.name(t))
}

pub(super) fn candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    o: Opt<L>,
) -> CandidateView {
    let id = |slot: L::Slot| ObjectId::of(slot);
    let named = |slot: L::Slot| name(t, obs, slot).unwrap_or("a hidden card");
    let player = |p: Seat| match side(obs, p) {
        Side::You => "you",
        Side::Opponent => "your opponent",
    };
    let mana = |color: ManaColor| (Mana::from(color), MANA_SYMBOLS[color.index()]);
    let (label, option) = match o {
        Opt::Pass => ("Pass".to_owned(), Candidate::Pass),
        Opt::PlayLand(slot) => (
            format!(
                "Play {}",
                land_face_name(t, obs, slot).unwrap_or("a hidden card")
            ),
            Candidate::PlayLand { slot: id(slot) },
        ),
        // Composed: the recordings' games begin with the choice made.
        Opt::Play => ("Play".to_owned(), Candidate::Play),
        Opt::Draw => ("Draw".to_owned(), Candidate::Draw),
        // Arena's "Keep 7" and "Mulligan" (`0VsYGs88NXA 16:58.0`, `UrGalw_f35w 16:04.5`): the
        // number is the cards the hand keeps
        // ([CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035)): a player who keeps
        // "puts a number of those cards equal to the number of times that player has taken a
        // mulligan on the bottom of their library".
        Opt::Keep => {
            let you = obs.viewer();
            let hand = obs.zone(ZoneKey::Of(you, Zone::Hand)).count();
            let kept = hand.saturating_sub(obs.player(you).mulligans().into());
            (format!("Keep {kept}"), Candidate::Keep)
        }
        Opt::Mulligan => ("Mulligan".to_owned(), Candidate::Mulligan),
        Opt::FreeMulligan => ("Free Mulligan".to_owned(), Candidate::FreeMulligan),
        Opt::Trigger(index) => trigger(t, obs, index),
        Opt::Yes => ("Yes".to_owned(), Candidate::Yes),
        Opt::No => ("No".to_owned(), Candidate::No),
        Opt::Done => ("Done".to_owned(), Candidate::Done),
        Opt::Attack { slot, band } => (
            attack_label(slot, band, named),
            Candidate::Attack { slot: id(slot) },
        ),
        Opt::AttackAll(slot) => (
            format!("Attack with every {}", named(slot)),
            Candidate::AttackAll { slot: id(slot) },
        ),
        Opt::Defender(None) => (
            format!("Attack {}", player(obs.turn().active().opponent())),
            Candidate::Defender { planeswalker: None },
        ),
        Opt::Defender(Some(slot)) => (
            format!("Attack {}", named(slot)),
            Candidate::Defender {
                planeswalker: Some(id(slot)),
            },
        ),
        Opt::Block(slot) => (
            format!("Block with {}", named(slot)),
            Candidate::Block { slot: id(slot) },
        ),
        Opt::Lethal(slot) => (
            format!("Assign lethal damage to {}", named(slot)),
            Candidate::Lethal { slot: id(slot) },
        ),
        Opt::Cast { slot, face, costs } => cast_candidate(t, obs, slot, face, costs),
        Opt::Activate { slot, ability } => (
            match activated_cost(t, obs, slot, ability) {
                Some(cost) => format!("{}: {cost}", named(slot)),
                None => format!("Activate {}", named(slot)),
            },
            activate(slot, ability),
        ),
        Opt::Mana { slot, color } => mana_candidate(t, obs, slot, color, named(slot)),
        Opt::Pool(color) => {
            let (color, symbol) = mana(color);
            (format!("Spend {symbol}"), Candidate::Pool { color })
        }
        Opt::Number(n) => (n.to_string(), Candidate::Number { n }),
        Opt::Plan(index) => payment_plan(obs, index.into()),
        Opt::Player(p) => (
            match side(obs, p) {
                Side::You => "You",
                Side::Opponent => "Your opponent",
            }
            .to_owned(),
            Candidate::Player {
                player: side(obs, p),
            },
        ),
        Opt::Object(slot) => (named(slot).to_owned(), Candidate::Object { slot: id(slot) }),
        Opt::Ability(place) => ability_candidate(t, obs, place.into()),
        Opt::TurnFaceUp(slot) => (
            format!("Turn {} face up", named(slot)),
            Candidate::TurnFaceUp { slot: id(slot) },
        ),
        Opt::Companion => companion(t, obs),
    };
    CandidateView {
        label: Msg::literal(label),
        option,
        payments: Vec::new(),
        blocks: Vec::new(),
        nth: ability_nth(t, obs, o),
        text: ability_text(t, obs, o),
        targets: Vec::new(),
    }
}

/// The special action that puts the active player's revealed companion into their hand.
fn companion<L: Layout>(t: &GameTable, obs: Observation<'_, L>) -> (String, Candidate) {
    let card = obs
        .shown()
        .companion(t, obs.turn().active())
        .map(|(_, card)| card);
    let named = card.map_or("companion", |card| t.def(card).name);
    (crate::prompt::companion_action(named), Candidate::Companion)
}

fn attack_label<S: SlotId>(slot: S, band: Option<S>, name: impl Fn(S) -> &'static str) -> String {
    match band {
        None => format!("Attack with {}", name(slot)),
        Some(first) if first == slot => format!("Start a band with {}", name(slot)),
        Some(first) => format!("Attack with {} in {}’s band", name(slot), name(first)),
    }
}

/// The player turning a manifested card with morph face up can choose which cost to pay.
fn payment_plan<L: Layout>(obs: Observation<'_, L>, index: u16) -> (String, Candidate) {
    let label = if matches!(
        obs.shown().pending(),
        Pending::TurningFaceUp {
            payment: FaceUpPayment::ChooseCost { .. },
            ..
        }
    ) {
        if index == 0 {
            "Pay mana cost"
        } else {
            "Pay morph cost"
        }
        .to_owned()
    } else {
        format!("Payment {}", index + 1)
    };
    (label, Candidate::Plan { index })
}

/// The ability at `place` on the stack as a target, named by its source, as a stack item is
/// shown.
fn ability_candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    place: u16,
) -> (String, Candidate) {
    let source = (obs.stack().get(usize::from(place))).and_then(StackEntry::source);
    let label = match source {
        Some(source) => {
            let name = name(t, obs, source.slot).unwrap_or("a hidden card");
            format!("{name}'s ability")
        }
        None => "Ability".to_owned(),
    };
    (label, Candidate::Ability { place })
}

fn mana_candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    color: ManaColor,
    name: &str,
) -> (String, Candidate) {
    let ability = obs.card(slot).and_then(|card| {
        t.def(card)
            .face(obs.object(slot).face())
            .abilities
            .iter()
            .filter(|a| a.kind() == AbilityKind::Mana && a.produces().includes(color))
            .find(|a| a.cost().does(CostAction::Tap) || a.cost().does(CostAction::Sacrifice))
    });
    let verb = if ability.is_some_and(|a| a.cost().does(CostAction::Sacrifice)) {
        "Sacrifice"
    } else {
        "Tap"
    };
    let symbol =
        MANA_SYMBOLS[color.index()].repeat(ability.map_or(1, |a| a.produces().amount).into());
    (
        format!("{verb} {name} for {symbol}"),
        Candidate::Mana {
            slot: ObjectId::of(slot),
            color: color.into(),
        },
    )
}

/// [`CandidateView::nth`].
fn ability_nth<L: Layout>(t: &GameTable, obs: Observation<'_, L>, o: Opt<L>) -> Option<u8> {
    let (face, i) = match o {
        Opt::Activate {
            slot,
            ability: ObjectAbility::Own(i),
        } => (t.def(obs.card(slot)?).face(obs.object(slot).face()), i),
        Opt::Trigger(index) => {
            let trigger = obs.triggers()[Into::<usize>::into(index)];
            let Some(FaceAbility::Own(i)) = trigger.of.ability.face_ability() else {
                return None;
            };
            (t.def(trigger.of.card).face(trigger.of.face), i)
        }
        _ => return None,
    };
    Some(ability_order(face.abilities, i.get()).1)
}

/// [`CandidateView::text`].
fn ability_text<L: Layout>(t: &GameTable, obs: Observation<'_, L>, o: Opt<L>) -> Option<String> {
    let (card, face, ability, words) = match o {
        Opt::TurnFaceUp(slot) => return super::rules_text::turn_face_up(t, obs.card(slot)?),
        Opt::Activate { slot, ability } => {
            let (card, face, printed) = face_ability(t, obs, slot, ability)?;
            (card, face, printed, obs.ability_words(slot, ability))
        }
        Opt::Trigger(index) => {
            let trigger = obs.triggers()[Into::<usize>::into(index)];
            let words = obs.trigger_words(&trigger);
            let Some(ability) = trigger.of.ability.face_ability() else {
                let face = t.def(trigger.of.card).face(trigger.of.face);
                return Some(beryl_card::render::render_ability_read(
                    trigger.of.ability.of_face(face),
                    &words,
                ));
            };
            (trigger.of.card, trigger.of.face, ability, words)
        }
        _ => return None,
    };
    super::rules_text::unprinted_read(t, card, face, ability, &words)
}

/// The card, face and ability of that face that ability `ability` of the object in `slot`
/// is, if the viewer knows the card: its own face's, the granting card's front face's
/// ([`ObjectAbility::Granted`]), or that of a card under a merged permanent
/// ([`ObjectAbility::Merged`]), whose cards are public as the permanent is.
pub(super) fn face_ability<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: ObjectAbility,
) -> Option<(L::Card, FaceIx, FaceAbility)> {
    Some(match ability {
        ObjectAbility::Own(i) => (
            obs.card(slot)?,
            obs.object(slot).face(),
            FaceAbility::Own(i),
        ),
        ObjectAbility::Granted(k) => {
            let grant = obs.granted_ability(slot, k)?;
            (grant.card, FaceIx::FRONT, FaceAbility::Grant(grant.grant))
        }
        ObjectAbility::Merged(place, i) => {
            let (card, face) = obs.copiable(slot)?.merged_face(place)?;
            (card, face, FaceAbility::Own(i))
        }
        ObjectAbility::Lent(..) => {
            let (card, face, i, _) = obs.lent_ability(t, slot, ability)?;
            (card, face, FaceAbility::Own(i))
        }
    })
}

/// An activated ability of an object's own face that is not a mana ability, as an activation
/// of it would be offered.
pub(crate) struct OwnActivated {
    /// Its index among the face's abilities, as [`Candidate::Activate`] names it.
    pub ability: u8,
    /// [`CandidateView::nth`].
    pub nth: u8,
    /// The Class level the ability grants, when it is a level bar.
    pub level: Option<u8>,
    /// What an activation of it is called.
    pub label: String,
}

/// Each activated ability of the face the object in `slot` has up that is not a mana
/// ability and works in the object's current zone, in the order the face lists them, whether
/// or not it may be activated now
/// ([CR 602.5](https://yawgatog.com/resources/magic-rules/#R6025): "A player can't begin to
/// activate an ability that's prohibited from being activated").
pub(crate) fn own_activated<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Vec<OwnActivated> {
    let Some(card) = obs.card(slot) else {
        return Vec::new();
    };
    let object = obs.object(slot);
    let zone = object.zone();
    let abilities = t.def(card).face(object.face()).abilities;
    (abilities.iter().enumerate())
        .filter(|(_, a)| a.kind() == AbilityKind::Activated && a.zones().contains(zone))
        .map(|(i, printed)| {
            let ability = u8::try_from(i).expect("a face has fewer than 256 abilities");
            let activate = Opt::Activate {
                slot,
                ability: ObjectAbility::own(ability),
            };
            OwnActivated {
                ability,
                nth: ability_order(abilities, ability).1,
                level: match printed.designation() {
                    beryl_card::Designation::LevelUp(level) => Some(level),
                    _ => None,
                },
                label: text(&candidate(t, obs, activate).label).to_owned(),
            }
        })
        .collect()
}

/// The front face of a card in hand as a way to cast or play it, whether or not priority
/// offers it now.
pub(crate) struct HandFace {
    /// Its face index, as [`Candidate::Cast`] names it.
    pub face: u8,
    /// What casting or playing it is called.
    pub label: String,
}

/// The card in `slot`'s front face as a way to cast or play it from hand, when the object is
/// in hand and the viewer knows what card it is.
pub(crate) fn hand_face<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<HandFace> {
    if obs.object(slot).zone() != Zone::Hand {
        return None;
    }
    let card = obs.card(slot)?;
    let def = t.def(card);
    let face = FaceIx::FRONT;
    let name = def.face_name(face);
    let label = if def.face(face).types.intersects(Types::LAND) {
        format!("Play {name}")
    } else {
        format!("Cast {name}")
    };
    Some(HandFace {
        face: face.get(),
        label,
    })
}

/// The name of the face of the card in `slot` it is played with as a land, if the viewer knows
/// it: its first land face ([CR 712.9](https://yawgatog.com/resources/magic-rules/#R7129):
/// "A player playing a modal double-faced card ... as a land chooses one of its faces that's a
/// land before putting it onto the battlefield"), as Sink into Stupor plays as Soporific
/// Springs.
fn land_face_name<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<&'static str> {
    let def = t.def(obs.card(slot)?);
    let face = def
        .face_ixs()
        .find(|&f| def.face(f).types.intersects(Types::LAND))?;
    Some(def.face_name(face))
}

/// A candidate that casts face `face` of the card in `slot` paying the options in `costs`.
fn cast_candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    face: FaceIx,
    costs: Castings,
) -> (String, Candidate) {
    let spell = face_name(
        t,
        obs,
        slot,
        if face == FaceIx::DOWN {
            FaceIx::FRONT
        } else {
            face
        },
    )
    .unwrap_or("a hidden card");
    let mut casting_costs = Vec::new();
    let options = if face == FaceIx::DOWN {
        casting_costs.push(CastingCost {
            kind: CastingName::Morph,
            mana: mana_text(ManaCost::generic(3)),
        });
        " face down".to_owned()
    } else if let Some(card) = obs.card(slot) {
        let face = t.def(card).face(face);
        let options = costs.paid(face);
        // A flashback permission refers to this incarnation of the card. Escape uses
        // its own cost instead even when a flashback permission also exists.
        let flashback = !costs.pays_escape(face)
            && obs.cast_permissions().any(|p| {
                p.card.slot == slot && p.terms.player == obs.viewer() && p.terms.is_flashback()
            });
        if flashback {
            casting_costs.push(CastingCost {
                kind: CastingName::Flashback,
                mana: mana_text(face.cost),
            });
        }
        let options = options.inspect(|&option| {
            let cost = option.cost();
            casting_costs.push(CastingCost {
                kind: option.into(),
                mana: if cost == ManaCost::NONE {
                    String::new()
                } else {
                    mana_text(cost)
                },
            });
        });
        if flashback {
            options.for_each(drop);
            " with flashback".to_owned()
        } else if costs.is_free() {
            let words = format!("{} without paying its mana cost", casting_options(options));
            casting_costs.push(CastingCost {
                kind: CastingName::WithoutPaying,
                mana: String::new(),
            });
            words
        } else {
            casting_options(options)
        }
    } else {
        String::new()
    };
    (
        format!("Cast {spell}{options}"),
        Candidate::Cast {
            slot: ObjectId::of(slot),
            face: face.get(),
            costs: costs.indices().map(CastingIx::get).collect(),
            casting_costs,
        },
    )
}

/// How a cast of face `face` of the card in `slot` paying the options in `costs` reads after
/// "Cast <name>", so that the casts of one card tell apart
/// ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b): "If the spell has
/// alternative or additional costs that will be paid as it's being cast ... the player
/// announces their intentions to pay any or all of those costs").
fn casting_options(options: impl Iterator<Item = CastingOption>) -> String {
    options
        .map(|option| match option {
            CastingOption::Kicker { cost, .. } => format!(" with kicker {}", mana_text(cost)),
            CastingOption::Offspring(cost) => format!(" with offspring {}", mana_text(cost)),
            CastingOption::Dash(cost) => format!(" with dash {}", mana_text(cost)),
            CastingOption::Warp(cost) => format!(" with warp {}", mana_text(cost)),
            CastingOption::Miracle(cost) => format!(" with miracle {}", mana_text(cost)),
            CastingOption::Impending { cost, counters } => {
                format!(" with impending {counters}, {}", mana_text(cost))
            }
            CastingOption::Overload { cost, .. } => format!(" with overload {}", mana_text(cost)),
            CastingOption::Evoke { cost, parts } => {
                let mut words = Vec::new();
                if cost != ManaCost::NONE {
                    words.push(mana_text(cost));
                }
                words.extend(parts.iter().filter_map(exile_text));
                format!(" with evoke, {}", words.join(", "))
            }
            CastingOption::Alternative { cost, parts } => {
                let mut words = Vec::new();
                if cost != ManaCost::NONE {
                    words.push(mana_text(cost));
                }
                words.extend(parts.iter().filter_map(|part| match part {
                    CostPart::Life(n) => Some(format!("{n} life")),
                    CostPart::PayCounters(kind, n) => {
                        Some(beryl_card::render::counter_payment(*kind, *n))
                    }
                    part => exile_text(part),
                }));
                format!(" for {}", words.join(", "))
            }
            // CR 702.138a: escape lets a player cast a card from their graveyard for its
            // escape cost, whether printed or granted.
            CastingOption::Escape { .. } => " with escape".to_owned(),
            // CR 702.34a: a printed flashback cost reads as granted flashback does.
            CastingOption::Flashback { .. } => " with flashback".to_owned(),
            CastingOption::Mutate { cost, .. } => format!(" with mutate {}", mana_text(cost)),
            CastingOption::Morph(_) => " face down".to_owned(),
            CastingOption::Fuse => String::new(),
            CastingOption::Prototype { .. } => " prototyped".to_owned(),
        })
        .collect()
}

/// A part of a cost that exiles a card, in a label: "exile a blue card".
fn exile_text(part: &CostPart) -> Option<String> {
    let CostPart::Chosen(CostAction::Exile, chosen) = part else {
        return None;
    };
    Some(match chosen.filter {
        // The label shows the card's text as printed, as its rendered rules text does.
        Filter::ColorWords(colors) => format!(
            "exile a {} card",
            color_words(colors.read(&beryl_card::Words::NONE))
        ),
        _ => "exile a card".to_owned(),
    })
}

/// A set of colors as card text names them: "blue", "white or blue".
fn color_words(colors: Colors) -> String {
    [
        (Colors::WHITE, "white"),
        (Colors::BLUE, "blue"),
        (Colors::BLACK, "black"),
        (Colors::RED, "red"),
        (Colors::GREEN, "green"),
    ]
    .into_iter()
    .filter(|&(c, _)| colors.contains(c))
    .map(|(_, word)| word)
    .collect::<Vec<_>>()
    .join(" or ")
}

/// The cost of activating ability `ability` of the object in `slot`, as its text reads
/// ([CR 602.1](https://yawgatog.com/resources/magic-rules/#R6021): "Activated abilities
/// have a cost and an effect. They are written as '[Cost]: [Effect.] [Activation
/// instructions (if any).]'"), if the viewer knows the card. A loyalty ability's cost is its
/// loyalty symbol ([CR 606.4](https://yawgatog.com/resources/magic-rules/#R6064)).
fn activated_cost<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: ObjectAbility,
) -> Option<String> {
    let (card, face, ability) = face_ability(t, obs, slot, ability)?;
    Some(cost_text(t.def(card).face(face).ability(ability).cost()))
}

/// An activation cost as Oracle text writes it: "{W}, {T}, Remove a story counter".
pub(super) fn cost_text(cost: &Cost) -> String {
    if let Some(loyalty) = cost.loyalty_change() {
        // A minus sign, as printed, rather than a hyphen.
        return match loyalty {
            0 => "0".to_owned(),
            l if l > 0 => format!("+{l}"),
            l => format!("\u{2212}{}", l.unsigned_abs()),
        };
    }
    let measure = cost.measure();
    if let Some(Measure::TotalPower(crew)) = measure {
        return format!("Crew {crew}");
    }
    let mut parts = Vec::new();
    if matches!(measure, Some(Measure::ForGeneric(_))) {
        parts.push(format!("Waterbend {}", mana_text(cost.mana)));
    } else if cost.mana != ManaCost::NONE {
        parts.push(mana_text(cost.mana));
    }
    for part in cost.parts() {
        match *part {
            CostPart::PayCounters(kind, n) => {
                parts.push(beryl_card::render::counter_payment(kind, n));
            }
            CostPart::This(CostAction::Tap) => parts.push("{T}".to_owned()),
            CostPart::This(CostAction::Sacrifice) => parts.push("Sacrifice this".to_owned()),
            CostPart::This(CostAction::Discard) => parts.push("Discard this card".to_owned()),
            CostPart::This(CostAction::RemoveCounter(kind)) => {
                parts.push(format!("Remove a {} counter", kind.name()));
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        "Activate".to_owned()
    } else {
        parts.join(", ")
    }
}

/// A mana cost in braces, X first, as Oracle text writes it: "{X}{2}{W}{W}", the card
/// renderer's form of it.
pub(crate) fn mana_text(cost: ManaCost) -> String {
    beryl_card::render::mana_text(cost)
}

/// Activating ability `ability` of the object in `slot`.
pub(super) fn activate<S: SlotId>(slot: S, ability: ObjectAbility) -> Candidate {
    let (ability, granted, merged) = match ability {
        ObjectAbility::Own(i) => (i.get(), false, None),
        ObjectAbility::Granted(k) => (k, true, None),
        ObjectAbility::Merged(place, i) => (i.get(), false, Some(place)),
        ObjectAbility::Lent(row, k) => (k, true, Some(row)),
    };
    Candidate::Activate {
        slot: ObjectId::of(slot),
        ability,
        granted,
        merged,
    }
}

/// Putting the waiting trigger at `index` on the stack.
pub(super) fn trigger<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    index: L::Index,
) -> (String, Candidate) {
    let trigger = obs.triggers()[Into::<usize>::into(index)];
    (
        format!(
            "Put {}'s trigger on the stack",
            t.def(trigger.of.card).face_name(trigger.of.face)
        ),
        Candidate::Trigger {
            index: index.into(),
            source: trigger.of.source.map(|r| ObjectId::of(r.slot)),
            ability: trigger.of.ability.number(),
        },
    )
}

/// Mana symbols by [`ManaColor`] index.
const MANA_SYMBOLS: [&str; 6] = ["{W}", "{U}", "{B}", "{R}", "{G}", "{C}"];
