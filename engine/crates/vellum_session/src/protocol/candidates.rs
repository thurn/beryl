//! Building each candidate answer of a decision, with its label.

use vellum_engine::card::{
    AbilityKind, CastingIx, Castings, ChosenKind, CostAction, FaceAbility, FaceIx, ManaColor,
    ManaCost, ObjectAbility, Types,
};
use vellum_engine::chosen::ChosenValue;
use vellum_engine::layout::Queue;
use vellum_engine::state::{CastStep, FaceUpPayment, Pending};
use vellum_engine::{
    Candidates, Decision, GameTable, Layout, Observation, Opt, SlotId, Zone, ZoneKey,
};
use vellum_messages::{Arg, Msg};

use crate::script::Subject;

use super::ObjectId;
use super::costs::{casting_options, cost_text};
use super::{
    Candidate, CandidateView, CastingCost, CastingName, Side, ability_order, face_name, name, side,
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
) -> Vec<Msg> {
    match &d.candidates {
        Candidates::Objects(_) => (d.object_candidates())
            .map(|slot| card_label(name(t, obs, slot)))
            .collect(),
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => d
            .candidates
            .options()
            .map(|o| {
                catalog_label(t, obs, d, o).map_or_else(|| candidate(t, obs, o).label, Msg::Literal)
            })
            .collect(),
    }
}

/// A card's name as an argument of a candidate's message: the name, which is data, or "a hidden
/// card" where the viewer cannot see it.
pub(crate) fn card_arg(name: Option<&str>) -> Arg {
    name.map_or_else(|| Msg::prompt_candidate_hidden_card().into(), Arg::from)
}

/// A card's name as a candidate's whole label: the name itself, or "a hidden card".
pub(crate) fn card_label(name: Option<&str>) -> Msg {
    name.map_or_else(Msg::prompt_candidate_hidden_card, Msg::literal)
}

/// The alternative at `index` of the choice of costs of the spell or ability being cast, as
/// its cost is written: "Blight 2", "{1}".
pub(crate) fn cost_choice_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    index: u8,
) -> Option<String> {
    vellum_engine::cost_alternatives(obs.shown(), t)
        .get(usize::from(index))
        .map(vellum_card::render::render_cost)
}

/// What candidate `o` of `d` is called where `d` asks for a value of a catalog: the value's
/// name ("Red", "Goblin", "Counterspell", "Another card") in place of its number.
pub(crate) fn catalog_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
    o: Opt<L>,
) -> Option<String> {
    if d.prompt.purpose == vellum_card::Purpose::Modes
        && let Opt::Number(index) = o
    {
        return super::rules_text::mode_label(
            t,
            obs,
            vellum_engine::UnsignedNumber::to_u8_saturating(index),
        );
    }
    if d.prompt.purpose == vellum_card::Purpose::Dungeon
        && let Opt::Number(number) = o
    {
        return t
            .dungeon::<L::Card>(vellum_engine::UnsignedNumber::to_u8_saturating(number))
            .map(|(_, def)| def.name.to_owned());
    }
    if d.prompt.purpose == vellum_card::Purpose::CostChoice
        && let Opt::Number(index) = o
    {
        return cost_choice_label(
            t,
            obs,
            vellum_engine::UnsignedNumber::to_u8_saturating(index),
        );
    }
    if d.prompt.purpose == vellum_card::Purpose::Learn
        && let Opt::Number(option) = o
    {
        let option = vellum_engine::UnsignedNumber::to_u8_saturating(option);
        return Some(crate::ai::english().format(&crate::prompt::wording::learn_option(option)));
    }
    if d.prompt.purpose == vellum_card::Purpose::Room
        && let Opt::Number(index) = o
    {
        return super::rules_text::room_label(
            t,
            obs,
            d.player,
            vellum_engine::UnsignedNumber::to_u8_saturating(index),
        );
    }
    if matches!(
        d.prompt.purpose,
        vellum_engine::card::Purpose::Wish | vellum_engine::card::Purpose::Companion
    ) && let Opt::Number(index) = o
    {
        return t
            .sideboard_card::<L::Card>(
                d.player,
                vellum_engine::UnsignedNumber::to_u8_saturating(index),
            )
            .map(|card| t.def(card).name.to_owned());
    }
    let (Some(kind), Opt::Number(n)) = (ChosenKind::of_purpose(d.prompt.purpose), o) else {
        return None;
    };
    ChosenValue::<L>::of_number(kind, vellum_engine::UnsignedNumber::to_u8_saturating(n))
        .map(|value| value.name(t))
}

pub(super) fn candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    o: Opt<L>,
) -> CandidateView {
    let id = |slot: L::Slot| ObjectId::of(slot);
    let named = |slot: L::Slot| card_arg(name(t, obs, slot));
    let (label, option) = match o {
        Opt::Pass => (Msg::prompt_pass(), Candidate::Pass),
        Opt::PlayLand(slot) => (
            Msg::prompt_candidate_play_card(card_arg(land_face_name(t, obs, slot))),
            Candidate::PlayLand { slot: id(slot) },
        ),
        Opt::Play => (Msg::prompt_candidate_play(), Candidate::Play),
        Opt::Draw => (Msg::prompt_candidate_draw(), Candidate::Draw),
        Opt::Keep => (keep(obs), Candidate::Keep),
        Opt::Mulligan => (Msg::prompt_candidate_mulligan(), Candidate::Mulligan),
        Opt::FreeMulligan => (
            Msg::prompt_candidate_free_mulligan(),
            Candidate::FreeMulligan,
        ),
        Opt::Trigger(index) => trigger(t, obs, index),
        Opt::Yes => (Msg::prompt_candidate_yes(), Candidate::Yes),
        Opt::No => (Msg::prompt_candidate_no(), Candidate::No),
        Opt::Done => (Msg::prompt_done(), Candidate::Done),
        Opt::Attack { slot, band } => (
            attack_label(slot, band, named),
            Candidate::Attack { slot: id(slot) },
        ),
        Opt::AttackAll(slot) => (
            Msg::prompt_candidate_attack_with_every(named(slot)),
            Candidate::AttackAll { slot: id(slot) },
        ),
        Opt::Defender(None) => attack_defender(obs),
        Opt::AttackPlayer(player) => attack_player(obs, player),
        Opt::Defender(Some(slot)) => (
            Msg::prompt_candidate_attack(named(slot)),
            Candidate::Defender {
                planeswalker: Some(id(slot)),
            },
        ),
        Opt::Block(slot) => (
            Msg::prompt_candidate_block_with(named(slot)),
            Candidate::Block { slot: id(slot) },
        ),
        Opt::Lethal(slot) => (
            Msg::prompt_candidate_lethal(named(slot)),
            Candidate::Lethal { slot: id(slot) },
        ),
        Opt::Cast { slot, face, costs } => cast_candidate(t, obs, slot, face, costs),
        Opt::Activate { slot, ability } => (
            activate_label(t, obs, slot, ability, named(slot)),
            activate(slot, ability),
        ),
        Opt::Mana { slot, color } => mana_candidate(t, obs, slot, color, named(slot)),
        Opt::ConvokeHybrid { slot, pair } => hybrid_convoke_candidate(id(slot), pair, named(slot)),
        Opt::Pool(color) => (
            Msg::prompt_candidate_spend(MANA_SYMBOLS[color.index()]),
            Candidate::Pool {
                color: color.into(),
            },
        ),
        Opt::Number(n) => (
            Msg::prompt_candidate_number(Arg::Number(vellum_engine::Number::to_i64(n))),
            Candidate::Number {
                n: vellum_engine::UnsignedNumber::to_u64(n),
            },
        ),
        Opt::Plan(index) => payment_plan(obs, index.into()),
        Opt::Player(p) => (
            if side(obs, p) == Side::YOU {
                Msg::prompt_candidate_you()
            } else {
                Msg::prompt_candidate_your_opponent()
            },
            Candidate::Player {
                player: side(obs, p),
            },
        ),
        Opt::Object(slot) => (
            card_label(name(t, obs, slot)),
            Candidate::Object { slot: id(slot) },
        ),
        Opt::Ability(place) => ability_candidate(t, obs, place.into()),
        Opt::TurnFaceUp(slot) => (
            Msg::prompt_candidate_turn_face_up(named(slot)),
            Candidate::TurnFaceUp { slot: id(slot) },
        ),
        Opt::Companion => companion(t, obs),
    };
    CandidateView {
        label,
        option,
        payments: Vec::new(),
        blocks: Vec::new(),
        nth: ability_nth(t, obs, o),
        text: ability_text(t, obs, o),
        targets: Vec::new(),
    }
}

/// Keeping the hand, named by how many cards it keeps
/// ([CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035)): a player who keeps "puts a
/// number of those cards equal to the number of times that player has taken a mulligan on the
/// bottom of their library", less the first mulligan in a multiplayer game (see CR 800.6).
/// The candidate to attack the defending player `player`, described by their side. The
/// protocol has no side for each of several opponents yet, so each of them is "the opponent".
/// The only defending player, whom the attackers attack: the viewer, if they are not the
/// attacking player (see [CR 802.2](https://yawgatog.com/resources/magic-rules/#R8022): "all the
/// attacking player’s opponents are defending players during the combat phase").
fn attack_defender<L: Layout>(obs: Observation<'_, L>) -> (Msg, Candidate) {
    let label = if obs.turn().active() == obs.viewer() {
        Msg::prompt_candidate_attack_opponent()
    } else {
        Msg::prompt_candidate_attack_you()
    };
    (label, Candidate::Defender { planeswalker: None })
}

fn attack_player<L: Layout>(
    obs: Observation<'_, L>,
    player: vellum_engine::ids::Seat,
) -> (Msg, Candidate) {
    let label = if side(obs, player) == Side::YOU {
        Msg::prompt_candidate_attack_you()
    } else {
        Msg::prompt_candidate_attack_opponent()
    };
    (label, Candidate::Defender { planeswalker: None })
}

fn keep<L: Layout>(obs: Observation<'_, L>) -> Msg {
    let you = obs.viewer();
    let hand = obs.zone(ZoneKey::Of(you, Zone::Hand)).count();
    let kept = hand.saturating_sub(obs.counted_mulligans(you).into());
    Msg::prompt_candidate_keep(Arg::Number(kept.into()))
}

/// The special action that puts the active player's revealed companion into their hand.
fn companion<L: Layout>(t: &GameTable, obs: Observation<'_, L>) -> (Msg, Candidate) {
    let card = obs
        .shown()
        .companion(t, obs.turn().active())
        .map(|(_, card)| card);
    let named = card.map_or_else(
        || Msg::prompt_candidate_companion_unnamed().into(),
        |card| Arg::from(t.def(card).name),
    );
    (Msg::prompt_candidate_companion(named), Candidate::Companion)
}

fn attack_label<S: SlotId>(slot: S, band: Option<S>, name: impl Fn(S) -> Arg) -> Msg {
    match band {
        None => Msg::prompt_candidate_attack_with(name(slot)),
        Some(first) if first == slot => Msg::prompt_candidate_start_band(name(slot)),
        Some(first) => Msg::prompt_candidate_attack_in_band(name(slot), name(first)),
    }
}

/// The player turning a manifested card with morph face up can choose which cost to pay.
fn payment_plan<L: Layout>(obs: Observation<'_, L>, index: u16) -> (Msg, Candidate) {
    let label = if matches!(
        obs.shown().pending(),
        Pending::TurningFaceUp {
            payment: FaceUpPayment::ChooseCost { .. },
            ..
        }
    ) {
        if index == 0 {
            Msg::prompt_candidate_pay_mana_cost()
        } else {
            Msg::prompt_candidate_pay_morph_cost()
        }
    } else {
        Msg::prompt_candidate_payment(Arg::Number(i64::from(index) + 1))
    };
    (label, Candidate::Plan { index })
}

/// The ability at `place` on the stack as a target, named by its source, as a stack item is
/// shown.
fn ability_candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    place: u16,
) -> (Msg, Candidate) {
    let entry = obs.stack().get(usize::from(place));
    let source = entry.and_then(|e| {
        super::stack::earthbent_land(e).or_else(|| e.source().map(|source| source.slot))
    });
    let label = match source {
        Some(source) => Msg::prompt_candidate_ability_of(card_arg(name(t, obs, source))),
        None => Msg::prompt_candidate_ability(),
    };
    (label, Candidate::Ability { place })
}

fn hybrid_convoke_candidate(slot: ObjectId, pair: u8, name: Arg) -> (Msg, Candidate) {
    use vellum_engine::card::Hybrid;
    let cost = ManaCost {
        hybrid: Hybrid::NONE.with_count(Hybrid::pair(pair).expect("a hybrid convoke symbol"), 1),
        ..ManaCost::NONE
    };
    (
        Msg::prompt_candidate_tap_for(name, mana_text(cost)),
        Candidate::Object { slot },
    )
}

fn mana_candidate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    color: ManaColor,
    name: Arg,
) -> (Msg, Candidate) {
    let ability = obs.card(slot).and_then(|card| {
        t.def(card)
            .face(obs.object(slot).face())
            .abilities
            .iter()
            .filter(|a| a.kind() == AbilityKind::Mana && a.produces().includes(color))
            .find(|a| a.cost().does(CostAction::Tap) || a.cost().does(CostAction::Sacrifice))
    });
    let symbol =
        MANA_SYMBOLS[color.index()].repeat(ability.map_or(1, |a| a.produces().amount).into());
    let label = if ability.is_some_and(|a| a.cost().does(CostAction::Sacrifice)) {
        Msg::prompt_candidate_sacrifice_for(name, symbol)
    } else {
        Msg::prompt_candidate_tap_for(name, symbol)
    };
    (
        label,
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
            let words = obs.ability_words(slot, ability);
            let def = t.def(card);
            let activated = def.face(face).ability(printed);
            // A reduction of its own, or one another permanent's static ability makes.
            if t.can(vellum_engine::table::Capability::AbilityCostReduction)
                && let Some(mana) = activation_mana(t, obs, slot, activated)
                && mana != activated.cost().mana
            {
                return Some(vellum_card::render::render_activation_of(
                    def, face, activated, &words, mana,
                ));
            }
            (card, face, printed, words)
        }
        Opt::Trigger(index) => {
            let trigger = obs.triggers()[Into::<usize>::into(index)];
            let words = obs.trigger_words(&trigger);
            let Some(ability) = trigger.of.ability.face_ability() else {
                let face = t.def(trigger.of.card).face(trigger.of.face);
                return Some(vellum_card::render::render_ability_read(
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

/// The keyword the way chooser captions a card's hand-activated ability with: channel, or one
/// of the special actions plot, foretell and suspend
/// ([CR 116.2](https://yawgatog.com/resources/magic-rules/#R1162): "There are twelve special
/// actions").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HandKeyword {
    Channel,
    Plot,
    Foretell,
    Suspend,
}

impl HandKeyword {
    /// The keyword of `ability`, where the chooser captions it with one.
    fn of(ability: &vellum_card::Ability) -> Option<HandKeyword> {
        if ability.is_channel() {
            Some(HandKeyword::Channel)
        } else if ability.is_plot() {
            Some(HandKeyword::Plot)
        } else if ability.is_foretell() {
            Some(HandKeyword::Foretell)
        } else if ability.suspend_time().is_some() {
            Some(HandKeyword::Suspend)
        } else {
            None
        }
    }

    /// Whether the ability is a special action rather than an ability that uses the stack.
    pub(crate) fn is_special_action(self) -> bool {
        self != HandKeyword::Channel
    }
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
    /// The keyword the chooser captions the ability with, where it has one.
    pub keyword: Option<HandKeyword>,
    /// What an activation of it is called.
    pub label: Msg,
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
                    vellum_card::Designation::LevelUp(level) => Some(level),
                    _ => None,
                },
                keyword: HandKeyword::of(printed),
                label: candidate(t, obs, activate).label,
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
    pub label: Msg,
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
        Msg::prompt_candidate_play_card(name)
    } else {
        Msg::prompt_candidate_cast(name)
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
) -> (Msg, Candidate) {
    let spell = card_arg(face_name(
        t,
        obs,
        slot,
        if face == FaceIx::DOWN {
            FaceIx::FRONT
        } else {
            face
        },
    ));
    let mut casting_costs = Vec::new();
    let mut pays_nothing_more = false;
    let options = if face == FaceIx::DOWN {
        casting_costs.push(CastingCost {
            kind: CastingName::Morph,
            mana: mana_text(ManaCost::generic(3)),
        });
        Some(Msg::prompt_candidate_face_down())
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
            let mana = match option {
                vellum_engine::card::CastingOption::Flashback { cost, parts }
                    if !parts.is_empty() =>
                {
                    vellum_card::render::render_cost(&vellum_engine::card::Cost::of(cost, parts))
                }
                _ => {
                    let cost = option.cost();
                    if cost == ManaCost::NONE {
                        String::new()
                    } else {
                        mana_text(cost)
                    }
                }
            };
            casting_costs.push(CastingCost {
                kind: option.into(),
                mana,
            });
        });
        if flashback {
            options.for_each(drop);
            Some(Msg::prompt_candidate_with_flashback())
        } else if costs.is_free() {
            pays_nothing_more = !face.reads_mana_spent();
            let others = casting_options(options).unwrap_or_default();
            casting_costs.push(CastingCost {
                kind: CastingName::WithoutPaying,
                mana: String::new(),
            });
            Some(Msg::prompt_candidate_without_paying(others))
        } else {
            casting_options(options)
        }
    } else {
        None
    };
    let label = match options {
        Some(options) => Msg::prompt_candidate_cast_with(spell, options),
        None => Msg::prompt_candidate_cast(spell),
    };
    (
        label,
        Candidate::Cast {
            slot: ObjectId::of(slot),
            face: face.get(),
            costs: costs.indices().map(CastingIx::get).collect(),
            casting_costs,
            pays_nothing_more,
        },
    )
}

/// The effective cost of activating the ability in the current position, if the viewer knows
/// the card.
fn activated_cost<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: ObjectAbility,
) -> Option<Msg> {
    let (card, face, ability) = face_ability(t, obs, slot, ability)?;
    let ability = t.def(card).face(face).ability(ability);
    let mut cost = *ability.cost();
    cost.mana = activation_mana(t, obs, slot, ability).unwrap_or(cost.mana);
    Some(cost_text(&cost))
}

fn activation_mana<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: &vellum_card::Ability,
) -> Option<ManaCost> {
    let player = obs.controller_or_owner(slot)?;
    vellum_engine::activation_mana(obs.shown(), t, player, slot, ability).ok()
}

/// Whether activating ability `ability` of the object in `slot` is ninjutsu
/// ([`vellum_card::Ability::is_ninjutsu`]), as far as the viewer of `obs` knows the card.
pub(crate) fn activates_ninjutsu<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    face_ability(t, obs, slot, ability)
        .is_some_and(|(c, face, a)| t.def(c).face(face).ability(a).is_ninjutsu())
}

/// The label of activating ability `ability` of the object in `slot`, which is named `card`:
/// the card and the cost as Oracle text writes them, or ninjutsu by its keyword, as Arena names
/// it over its frame in the card's "Choose One" (`0VsYGs88NXA 27:51.75`), where the frame
/// shows its cost.
fn activate_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    ability: ObjectAbility,
    card: Arg,
) -> Msg {
    if activates_ninjutsu(t, obs, slot, ability) {
        return Msg::prompt_candidate_ninjutsu();
    }
    match activated_cost(t, obs, slot, ability) {
        Some(cost) => Msg::prompt_candidate_activate_cost(card, cost),
        None => Msg::prompt_candidate_activate(card),
    }
}

/// A mana cost in braces, X first, as Oracle text writes it: "{X}{2}{W}{W}", the card
/// renderer's form of it.
pub(crate) fn mana_text(cost: ManaCost) -> String {
    vellum_card::render::mana_text(cost)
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
) -> (Msg, Candidate) {
    let trigger = obs.triggers()[Into::<usize>::into(index)];
    (
        Msg::prompt_candidate_trigger(t.def(trigger.of.card).face_name(trigger.of.face)),
        Candidate::Trigger {
            index: index.into(),
            source: trigger.of.source.map(|r| ObjectId::of(r.slot)),
            ability: trigger.of.ability.number(),
        },
    )
}

/// Mana symbols by [`ManaColor`] index.
const MANA_SYMBOLS: [&str; 6] = ["{W}", "{U}", "{B}", "{R}", "{G}", "{C}"];
