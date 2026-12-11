//! Building a [`PlayerView`] from one player's [`Observation`].

use vellum_card::definition::Shape;
use vellum_engine::card::{
    Ability, AbilityKind, CastingKind, Designation, FaceIx, Keywords, Part, Purpose, Types,
};
use vellum_engine::event::{Event, LossCause};
use vellum_engine::layout::Queue;
use vellum_engine::state::{
    CounterKind, Duration, Memo, ObjectMarks, ObjectRef, Pending, StackEntry,
};
use vellum_engine::table::Capability;
use vellum_engine::{
    Decision, GameTable, Layout, Observation, Outcome, Seat, SlotId, Small, State, Zone, ZoneKey,
};

use super::{
    CardType, CastDuration, DecisionId, DesignationView, Facing, Keyword, LevelBar, ObjectId,
    ObjectView, PlayerView, Players, SHARED_PILE_SIDE, SharedPiles, Side, StackItem, Status,
    StopsSetting, TurnView, decision_view, game_events, halt_view, outcome_view, own_number,
    stack_item,
};

mod objects;
pub(super) mod players;

use objects::{combat_view, cost_in_hand, counter_views};
use players::{companion_payer, player_state};
pub(crate) use players::{side, side_in};

/// Where the game stands, as the session knows it: what [`player_view`] turns into a [`Status`].
#[derive(Clone, Copy, Debug)]
pub enum Moment<'a, L: Layout = Small> {
    /// The viewer's decision `id` is open, asked by the resolution of the stack entry given,
    /// if one asks it.
    Deciding(DecisionId, &'a Decision<L>, Option<&'a StackEntry<L>>),
    /// The viewer is halted ([`DecisionView::halt`](super::DecisionView::halt)) with decision `id`.
    Halted(DecisionId),
    /// The other player is deciding, in the resolution of the stack entry given if one asks
    /// it.
    Thinking {
        resolving: Option<&'a StackEntry<L>>,
        decision: Option<&'a Decision<L>>,
    },
    Playing,
    Stopped,
    /// The game is over; `cause`, why the loser lost, when the session saw it
    /// ([`Event::Lose`]), and `hurt_by`, the source of the damage that last lowered their
    /// life, if damage rather than a loss of life did.
    Over {
        outcome: Outcome,
        cause: Option<LossCause<L>>,
        hurt_by: Option<ObjectRef<L>>,
    },
}

/// The status of the view: the viewer's decision, or what the game is doing instead.
fn status_view<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    moment: Moment<'_, L>,
    stops: StopsSetting,
) -> Status {
    match moment {
        Moment::Deciding(id, d, resolving) => {
            debug_assert_eq!(
                d.decider,
                obs.viewer(),
                "a view shows only its viewer's decision"
            );
            Status::Deciding {
                decision: decision_view(t, obs, id, d, resolving, stops),
            }
        }
        Moment::Halted(id) => Status::Deciding {
            decision: halt_view(t, obs, id, stops),
        },
        Moment::Thinking { .. } => Status::Thinking,
        Moment::Playing => Status::Playing,
        Moment::Stopped => Status::Stopped,
        Moment::Over { .. } => Status::Over {
            outcome: outcome_view(t, obs, moment),
        },
    }
}

/// Builds the viewer's view of `obs`'s position (the position the open decision is made in,
/// `vellum_engine::view`) at `moment`, with `events`, the engine's events since the previous view.
/// Everything in it, events included, comes through `obs`.
pub fn player_view<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    moment: Moment<'_, L>,
    stops: StopsSetting,
    events: &[Event<L>],
) -> PlayerView {
    let turn = obs.turn();
    let mut objects = Vec::new();
    let piles = |objects: &mut Vec<ObjectView>, library: &[ObjectId], graveyard: &[ObjectId]| {
        for slots in [library, graveyard] {
            objects.extend(slots.iter().map(|&slot| {
                object_view(
                    t,
                    obs,
                    L::Slot::from_num(slot.0).expect("a slot of the game"),
                )
            }));
        }
    };
    // A shared library and graveyard are sent once, as no player's
    // ([`PlayerView::shared`]).
    let shared = obs.shown().shares_zones().then(|| SharedPiles {
        library: slots(obs.library(obs.viewer()).iter().copied()),
        graveyard: slots(obs.graveyard(obs.viewer()).iter().copied()),
    });
    if let Some(shared) = &shared {
        piles(&mut objects, &shared.library, &shared.graveyard);
    }
    let payer = companion_payer(moment);
    let mut player_state = |p: Seat| {
        let state = player_state(t, obs, p, payer == Some(p));
        piles(&mut objects, &state.library, &state.graveyard);
        // Unordered zones: their objects say where they are.
        for slots in [Zone::Hand, Zone::Exile].map(|zone| obs.zone(ZoneKey::Of(p, zone))) {
            let slots = slots_by_id(slots);
            objects.extend(slots.map(|slot| object_view(t, obs, slot)));
        }
        state
    };
    // Every seated player, those who left included, by side: the viewer, then each other
    // player in turn order after them.
    let viewer = obs.viewer();
    let shown = obs.shown();
    let players = Players {
        seats: shown
            .players_in_turn_order_from(viewer, shown.seated())
            .map(&mut player_state)
            .collect(),
    };
    let phased_out = add_battlefield_objects(t, obs, &mut objects);
    let mut stack: Vec<_> = obs.stack().iter().map(|e| stack_item(t, obs, e)).collect();
    objects.extend(
        obs.stack()
            .iter()
            .filter_map(StackEntry::spell)
            .map(|r| object_view(t, obs, r.slot)),
    );
    // A resolving spell's card stays on the stack until its resolution ends
    // ([CR 608.2n](https://yawgatog.com/resources/magic-rules/#R6082n): "As the final part of
    // an instant or sorcery spell's resolution, the spell is put into its owner's
    // graveyard").
    let resolving = match moment {
        Moment::Deciding(_, _, entry)
        | Moment::Thinking {
            resolving: entry, ..
        } => entry,
        _ => None,
    };
    if let Some(entry) = resolving
        && let Some(r) = entry.spell()
        && obs.object(r.slot).zone() == Zone::Stack
    {
        objects.push(object_view(t, obs, r.slot));
    }
    // While the other player answers a question of its resolution, the entry stays on top of
    // the viewer's stack: the viewer's own questions name it apart ([`DecisionView::resolving`]).
    if let Moment::Thinking {
        resolving: Some(entry),
        ..
    } = moment
    {
        stack.push(stack_item(t, obs, entry));
    }
    finish_objects(t, obs, &mut objects);
    let status = status_view(t, obs, moment, stops);
    let handling = match moment {
        Moment::Thinking {
            decision: Some(d), ..
        } if d.decider != viewer => super::handling::card_handling(obs, d),
        _ => None,
    };
    PlayerView {
        status,
        handling,
        shared,
        pending_attackers: pending_attackers(moment),
        turn: TurnView {
            number: turn.number(),
            own_number: own_number(turn.number()),
            active: side(obs, turn.active()),
            step: turn.step().into(),
            priority: Some(side(obs, turn.priority())),
            starting: obs.starting_player().map(|p| side(obs, p)),
            flip_winner: None,
            controlled_by: turn.controller().map(|p| side(obs, p)),
            next_active: Some(side(obs, obs.shown().next_turn_player())),
        },
        players,
        battlefield: slots(obs.battlefield().iter().chain(&phased_out).copied()),
        objects,
        stack,
        stops,
        events: game_events(t, obs, events),
        undone: false,
        script: None,
        table: None,
    }
}

/// Puts `objects` in slot order and marks cards their owner has permission to play from their
/// graveyard, and cards the viewer has permission to play from exile. An exiled card's mark
/// requires the viewer to know its face.
///
/// MTG Arena shows an opponent's graveyard cards that they may play (lands under Icetill
/// Explorer, `qF4GF-vfc8Y` 32:13 and `IHPV6yRaFlk` 24:25) face up in that opponent's hand row, so
/// the opponent's own graveyard is marked too. A permission to play from a graveyard is public:
/// `castable_from_graveyard` reads only permissions, the graveyard and the battlefield. A shared
/// graveyard is marked for the viewer alone, since the table shows its cards in one hand.
fn finish_objects<L: Layout>(t: &GameTable, obs: Observation<'_, L>, objects: &mut [ObjectView]) {
    objects.sort_by_key(|o| o.slot);
    let state = obs.shown();
    let mut graveyard = vellum_engine::castable_from_graveyard(state, t, obs.viewer());
    if !state.shares_zones() {
        for opponent in state.opponents_of(obs.viewer()).in_seat_order() {
            graveyard |= vellum_engine::castable_from_graveyard(state, t, opponent);
        }
    }
    let mut exile = vellum_engine::Bitboard::EMPTY;
    let mut exile_later = vellum_engine::Bitboard::EMPTY;
    let mut exile_eot = vellum_engine::Bitboard::EMPTY;
    let mut exile_adventure = vellum_engine::Bitboard::EMPTY;
    let mut exile_warp = vellum_engine::Bitboard::EMPTY;
    for permission in obs.cast_permissions() {
        let (slot, terms) = (permission.card.slot, permission.terms);
        if obs.shown().object(slot).zone() == Zone::Exile
            && obs.knows(slot)
            && let Some(def) = obs.shown().card_def(t, slot)
            && def.face_ixs().any(|ix| {
                let face = def.face(ix);
                terms.allows_face(ix) && face.playable() && !face.types.intersects(Types::LAND)
            })
        {
            if permission.duration == Duration::EndOfTurn {
                exile_eot.insert(slot);
            }
            if terms.player == obs.viewer() {
                if terms.available_on(obs.turn().number()) {
                    exile.insert(slot);
                } else {
                    exile_later.insert(slot);
                }
                if terms.on_adventure {
                    exile_adventure.insert(slot);
                } else if terms.unavailable_on_turn.is_some() {
                    exile_warp.insert(slot);
                }
            }
        }
    }
    exile_later &= !exile;
    for object in objects {
        let (marked, castable) = match object.zone {
            super::ZoneName::Graveyard => (&mut object.castable_from_graveyard, graveyard),
            super::ZoneName::Exile => (&mut object.castable_from_exile, exile),
            _ => continue,
        };
        if let Some(slot) = L::Slot::from_num(object.slot.0) {
            *marked = castable.contains(slot);
            if object.zone == super::ZoneName::Exile {
                object.castable_from_exile_later = exile_later.contains(slot);
                if exile_eot.contains(slot) {
                    object.exile_permission = Some(CastDuration::EndOfTurn);
                }
                if exile_adventure.contains(slot) {
                    object.exile_cast_kind = Some(super::ExileCastKind::Adventure);
                } else if exile_warp.contains(slot) {
                    object.exile_cast_kind = Some(super::ExileCastKind::Warp);
                }
            }
        }
    }
}

fn add_battlefield_objects<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    objects: &mut Vec<ObjectView>,
) -> Vec<L::Slot> {
    objects.extend(obs.battlefield().iter().map(|&s| object_view(t, obs, s)));
    // The other cards of each merged permanent, which the UI draws under it ([CR 731.2b]: "As
    // an object merges with a permanent, that object leaves its previous zone and becomes part
    // of an object on the battlefield").
    //
    // [CR 731.2b]: https://yawgatog.com/resources/magic-rules/#R7312b
    // A merged permanent with a mutating card over it keeps its own card in its slot, under a
    // copy effect: the card in the merged zone that it shows is the one over it, so the view
    // names the card under it by the permanent's own.
    // A card under it that was face down when the mutating card went over it stays face down,
    // and the view of a player who never saw it draws it so, with no name ([CR 731.2e]): "If
    // a merged permanent contains face-up and face-down components, the permanent's status is
    // determined by its topmost component."
    //
    // [CR 731.2e]: https://yawgatog.com/resources/magic-rules/#R7312e
    for &host in obs.battlefield() {
        let mut own = really(t, obs, host);
        let mut hidden = obs.shown().really(host).is_some() && obs.really(host).is_none();
        let top = name(t, obs, host);
        for s in obs.shown().pile(host) {
            let mut view = object_view(t, obs, s);
            if own.is_some() && view.name.as_deref() == top {
                view.name = own.take().map(str::to_owned);
                view.other_face = obs
                    .really(host)
                    .and_then(|card| t.def(card).other_face_name(FaceIx::FRONT))
                    .map(str::to_owned);
            } else if hidden && view.name.as_deref() == top {
                hidden = false;
                view.name = None;
                view.other_face = None;
                view.facing = Facing::Down;
            }
            objects.push(view);
        }
    }
    // Phased-out permanents are on the battlefield by their zone, but in no battlefield list:
    // the view still sends them, marked, after the rest ([CR 702.26b]): "a phased-out
    // permanent is treated as though it does not exist".
    //
    // [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
    let phased_out = slots_by_id(obs.phased_out());
    let phased_out: Vec<L::Slot> = phased_out.collect();
    objects.extend(phased_out.iter().map(|&s| object_view(t, obs, s)));
    phased_out
}

pub(super) fn pending_attackers<L: Layout>(moment: Moment<'_, L>) -> Option<Vec<ObjectId>> {
    let decision = match moment {
        Moment::Deciding(_, d, _)
        | Moment::Thinking {
            decision: Some(d), ..
        } => Some(d),
        _ => None,
    };
    // The aim of an attack names the creatures being aimed.
    decision
        .filter(|d| d.prompt.purpose == Purpose::Attack && d.prompt.part == Part::Aim)
        .map(|d| slots(slots_by_id(d.about)))
}

/// Takes off the stack of `view`, a view of the game `s`, an opponent's ability whose cost is
/// still being paid by tapping permanents in place of mana: the viewer watches the permanents
/// tap before the activation lifts from its source. The controller's own view keeps the entry,
/// which says what they are paying for. A game does this as it draws a view; a view built from
/// a position alone ([`player_view`]) has it done here.
pub fn hold_back_activation_being_paid<L: Layout>(view: &mut PlayerView, s: &State<L>) {
    if matches!(s.pending(), Pending::Casting(_))
        && matches!(
            view.stack.last(),
            Some(StackItem::Ability {
                controller,
                taps_to_pay: Some(true),
                ..
            }) if *controller != Side::YOU
        )
    {
        view.stack.pop();
    }
}

/// Sets [`ObjectView::printing`] of each object in `view` whose card the viewer knows, to
/// `printing` of its object ID: which of its name's printings the slot shows, the same in both
/// seats' views (`crate::printings`). An object the viewer does not know shows none, so a
/// card's art says nothing about which card it is.
pub fn show_printings(
    view: &mut PlayerView,
    printing: impl Fn(ObjectId) -> Option<vellum_card_records::PrintingIx>,
) {
    for o in &mut view.objects {
        o.printing = o.name.as_ref().and_then(|_| printing(o.slot));
    }
}

/// The members of an unordered object set, in the protocol's object ID order.
pub(crate) fn slots_by_id<S: SlotId>(
    objects: vellum_engine::Bitboard<S>,
) -> impl Iterator<Item = S> {
    objects.sorted(|slot| slot).into_iter()
}

/// Slots as the protocol numbers them. A set of objects is sent in the candidate order.
pub(crate) fn slots<S: SlotId>(slots: impl IntoIterator<Item = S>) -> Vec<ObjectId> {
    slots.into_iter().map(|slot| ObjectId(slot.num())).collect()
}

/// The name of the face up of the object in `slot`, if the viewer knows it; for a face-down
/// permanent, the name of its card, which it turns face up with (CR 712.12a).
pub(crate) fn name<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<&'static str> {
    let face = match obs.object(slot).face() {
        FaceIx::DOWN => FaceIx::FRONT,
        face => face,
    };
    face_name(t, obs, slot, face)
}

/// The name of face `face` of the object in `slot`, if the viewer knows it: a copy's is the
/// copied card's (CR 707.2), since a token copy is a token of that card.
pub(super) fn face_name<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    face: FaceIx,
) -> Option<&'static str> {
    Some(t.def(obs.card(slot)?).face_name(face))
}

/// The owner and controller of the object in `slot`, as the viewer sees them. A card in a
/// shared library or graveyard has no owner: its record names one fixed side for both.
fn owner_and_controller<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> (Side, Side) {
    match obs.object(slot).owner() {
        Some(owner) if !obs.shown().in_shared_zone(slot) => {
            (side(obs, owner), side(obs, obs.controller(slot)))
        }
        _ => (SHARED_PILE_SIDE, SHARED_PILE_SIDE),
    }
}

/// Whether a face-up permanent is still counting down a paid impending cost.
fn impending<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> bool {
    obs.object(slot).face() != FaceIx::DOWN
        && obs.memos(slot).paid(CastingKind::Impending)
        && vellum_engine::UnsignedNumber::to_u64(obs.counters(slot).get(CounterKind::Time)) > 0
}

/// Whether a visible permanent is showing the back face of a transforming double-faced card
/// ([CR 712.1]). Uses the observed face and card so hidden objects and modal double-faced cards
/// never report transformed.
///
/// [CR 712.1]: https://yawgatog.com/resources/magic-rules/#R7121
fn is_transformed<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> bool {
    obs.object(slot).face() == FaceIx::BACK
        && obs
            .card(slot)
            .is_some_and(|card| t.def(card).shape == Shape::Transforming)
}

/// Whether a permanent has a stun counter, so that the next time it would untap, a counter
/// comes off instead ([CR 122.1d]: "If a permanent with a stun counter on it would become
/// untapped, instead remove a stun counter from it."). The table marks a tapped one as staying
/// tapped, as MTG Arena chains it.
///
/// [CR 122.1d]: https://yawgatog.com/resources/magic-rules/#R1221d
fn stunned<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> bool {
    vellum_engine::UnsignedNumber::to_u64(obs.counters(slot).get(CounterKind::Stun)) > 0
}

/// Whether the permanent in `slot` carries the mark that keeps it tapped through its
/// controller's next untap step. Without `Capability::SkipsUntap` no game writes the mark.
fn skips_next_untap<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> bool {
    t.can(Capability::SkipsUntap)
        && obs.memos(slot).iter().any(|memo| {
            matches!(memo, Memo::Marks(marks) if marks.contains(ObjectMarks::SKIPS_NEXT_UNTAP))
        })
}

fn object_view<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> ObjectView {
    let o = obs.object(slot);
    let on_battlefield = o.zone() == Zone::Battlefield;
    let derived = characteristics(t, obs, slot);
    let types = derived.map_or(Types::NONE, |d| d.types);
    let creature = types.contains(Types::CREATURE);
    let (text, type_line) = super::rules_text::object_rules(t, obs, slot);
    let (owner, controller) = owner_and_controller(obs, slot);
    let class_bars = class_bars(t, obs, slot, on_battlefield);
    let designations = designations(obs, slot, on_battlefield, !class_bars.is_empty());
    ObjectView {
        slot: ObjectId(slot.num()),
        zone: o.zone().into(),
        owner,
        zone_side: None,
        controller,
        name: name(t, obs, slot).map(str::to_owned),
        // Which copy of its name a card is, the engine cannot say: the game sets it
        // ([`show_printings`]).
        printing: None,
        other_face: obs.other_face_name(t, slot).map(str::to_owned),
        transformed: on_battlefield && is_transformed(t, obs, slot),
        facing: if o.face() == FaceIx::DOWN {
            Facing::Down
        } else {
            Facing::Up
        },
        token: o.is_token(),
        count: obs.shown().multiplicity(slot),
        tapped: o.is_tapped(),
        // CR 702.10b: "If a creature has haste, it can attack" even if it just entered.
        // CR 702.10c likewise lets its controller activate abilities with tap or untap costs.
        summoning_sick: creature
            && o.is_summoning_sick()
            && !derived.is_some_and(|d| d.keywords.contains(Keywords::HASTE)),
        damage: vellum_engine::Number::to_i64(o.damage()),
        counters: counter_views(obs, slot),
        // A phased-out Saga is on the battlefield by its zone but has no layer results to read
        // its subtypes from ([CR 702.26b]): "a phased-out permanent is treated as though it does
        // not exist". Its chapters show once it phases in.
        //
        // [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
        saga_chapters: saga_chapters(t, obs, slot, o.on_battlefield() && o.face() != FaceIx::DOWN),
        class_bars,
        types: CardType::ALL
            .iter()
            .filter(|&&(bit, _)| types.contains(bit))
            .map(|&(_, ty)| ty)
            .collect(),
        impending: on_battlefield && !creature && impending(obs, slot),
        pt: super::defined_pt::shown(
            t,
            obs,
            slot,
            derived.filter(|_| creature).map(|d| (d.power, d.toughness)),
        ),
        keywords: derived.map_or_else(Vec::new, |d| {
            Keyword::ALL
                .iter()
                .filter(|&&(bit, _)| d.keywords.contains(bit))
                .map(|&(_, k)| k)
                .collect()
        }),
        condition_progress: super::progress::of(t, obs, slot),
        cost: cost_in_hand(t, obs, slot),
        mana_ability: on_battlefield && has_mana_ability(t, obs, slot),
        attached_to: o.attached_to().map(ObjectId::of),
        exiled_by: obs.memos(slot).exiled_until().map(ObjectId::of),
        exiled_with: obs.memos(slot).exiled_with().map(ObjectId::of),
        phased_out: o.is_phased_out(),
        part_of: obs.memos(slot).iter().find_map(|memo| match memo {
            Memo::PartOf(host) => Some(ObjectId(host.num())),
            _ => None,
        }),
        // A merged permanent's cards are drawn under it instead ([`player_view`]).
        really: really(t, obs, slot)
            .filter(|_| obs.shown().pile(slot).next().is_none())
            .map(str::to_owned),
        chosen: obs.shown().chosen(slot).map(|value| value.name(t)),
        text,
        type_line,
        granted: super::rules_text::granted_text(t, obs, slot),
        custom_colors: None,
        token_printing: crate::card_records::shown_token_printing(t, obs, slot, &o),
        combat: combat_view(&o),
        note: None,
        pinned: None,
        face: super::FaceName::Front,
        named_counters: Vec::new(),
        doesnt_untap: on_battlefield && o.is_tapped() && stunned(obs, slot),
        skips_next_untap: on_battlefield && skips_next_untap(t, obs, slot),
        hidden_pick: owner == Side::YOU && obs.hidden_picks().contains(slot),
        private: private(obs, slot, owner),
        castable_from_graveyard: false,
        castable_from_exile: false,
        castable_from_exile_later: false,
        entered_exile_this_turn: false,
        exile_permission: None,
        exile_cast_kind: None,
        designations,
    }
}

/// Whether the card in `slot`, owned by the viewer's `owner` side, lies in the viewer's library
/// known to them and not to the opponent: a card of a private look, such as the top four cards
/// a loyalty ability lets its controller look at. A card in a library is in a hidden zone
/// ([CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Library and hand are
/// hidden zones, even if all the cards in one such zone happen to be revealed."
fn private<L: Layout>(obs: Observation<'_, L>, slot: L::Slot, owner: Side) -> bool {
    owner == Side::YOU
        && obs.object(slot).zone() == Zone::Library
        && obs.knows(slot)
        && obs
            .shown()
            .opponents_of(obs.viewer())
            .in_seat_order()
            .all(|opponent| !obs.shown().knows(opponent, slot))
}

/// Chapter counts are public only for face-up permanents.
fn saga_chapters<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    face_up_permanent: bool,
) -> Option<u8> {
    if !face_up_permanent || !t.can(vellum_engine::table::Capability::Saga) {
        return None;
    }
    vellum_engine::saga_chapters(obs.shown(), t, slot)
}

/// The level bars of the face up of the permanent in `slot`, in the order its text prints them,
/// each with the paragraph that says it ([`ObjectView::class_bars`]); none unless it is a
/// face-up Class on the battlefield, as `on_battlefield` says. A game with no Class pays one
/// capability test.
fn class_bars<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
    on_battlefield: bool,
) -> Vec<LevelBar> {
    let face = obs.object(slot).face();
    if !on_battlefield
        || face == FaceIx::DOWN
        || !t.can(vellum_engine::table::Capability::DesignatedAbilities)
    {
        return Vec::new();
    }
    let Some(card) = obs.card(slot) else {
        return Vec::new();
    };
    let abilities = t.def(card).face(face).abilities;
    (abilities.iter().enumerate())
        .filter_map(|(i, a)| match a.designation() {
            Designation::LevelUp(level) => Some(LevelBar {
                level,
                nth: ability_order(
                    abilities,
                    u8::try_from(i).expect("a face has fewer than 256 abilities"),
                )
                .1,
            }),
            _ => None,
        })
        .collect()
}

/// The designations of the permanent in `slot` that the view shows ([`DesignationView`]): a
/// Class's level, from its memo or 1 without one, when `class` says it is a Class, solved,
/// monstrous, prepared and earthbent; none off the battlefield, as `on_battlefield` says. Designations are public.
fn designations<L: Layout>(
    obs: Observation<'_, L>,
    slot: L::Slot,
    on_battlefield: bool,
    class: bool,
) -> Vec<DesignationView> {
    let mut out = Vec::new();
    if !on_battlefield {
        return out;
    }
    let memos = obs.memos(slot);
    if class {
        let level = memos
            .iter()
            .find_map(|memo| match memo {
                Memo::ClassLevel(level) => Some(level),
                _ => None,
            })
            .unwrap_or(1);
        out.push(DesignationView::Level { level });
    }
    if memos.iter().any(|memo| memo == Memo::Solved) {
        out.push(DesignationView::Solved);
    }
    if memos.iter().any(|memo| memo == Memo::Monstrous) {
        out.push(DesignationView::Monstrous);
    }
    if memos.iter().any(|memo| matches!(memo, Memo::Prepared(_))) {
        out.push(DesignationView::Prepared);
    }
    if earthbent(obs, slot) {
        out.push(DesignationView::Earthbent);
    }
    out
}

/// Whether an earthbend's delayed ability waits for the permanent in `slot` to leave
/// ([CR 701.66a]): "When that land dies or is put into exile, return it to the battlefield
/// tapped under your control." The waiting ability is the only record of it, so a game
/// without earthbend reads an empty list.
///
/// [CR 701.66a]: https://yawgatog.com/resources/magic-rules/#R70166a
fn earthbent<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> bool {
    let s = obs.shown();
    let object = s.object_ref(slot);
    s.delayed()
        .iter()
        .any(|d| d.of.ability.is_earthbend() && d.info.object == Some(object))
}

/// The name of the card the permanent in `slot` really is, when a copy effect shows another
/// ([CR 707.2]).
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
fn really<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<&'static str> {
    if !obs.knows(slot) || obs.object(slot).zone() != Zone::Battlefield {
        return None;
    }
    let card = t.def(obs.really(slot)?).face_name(FaceIx::FRONT);
    (Some(card) != name(t, obs, slot)).then_some(card)
}

/// Whether the face up of the object in `slot` has a mana ability ([CR 605.1a]): "An activated
/// ability is a mana ability if it meets all of the following criteria". A face-down permanent
/// has none, having no text ([CR 708.2a]): "a 2/2 face-down creature with no text, no name, no
/// subtypes, and no mana cost". False for an object the viewer does not know.
///
/// [CR 605.1a]: https://yawgatog.com/resources/magic-rules/#R6051a
/// [CR 708.2a]: https://yawgatog.com/resources/magic-rules/#R7082a
fn has_mana_ability<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> bool {
    let face = obs.object(slot).face();
    face != FaceIx::DOWN
        && obs.card(slot).is_some_and(|card| {
            t.def(card)
                .face(face)
                .abilities
                .iter()
                .any(|a| a.kind() == AbilityKind::Mana)
        })
}

/// An object's types, power, toughness and keywords as the view shows them.
#[derive(Clone, Copy)]
struct Shown {
    types: Types,
    power: i64,
    toughness: i64,
    keywords: Keywords,
}

/// The characteristics of the permanent in `slot`: after continuous effects, or for a
/// phased-out permanent, which has no layer results, those printed on its face up, as it is
/// treated as though it does not exist ([CR 702.26b]): "a phased-out permanent is treated as
/// though it does not exist". A face-down spell uses its public face ([CR 708.2a]).
///
/// [CR 708.2a]: https://yawgatog.com/resources/magic-rules/#R7082a
///
/// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
fn characteristics<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<Shown> {
    let object = obs.object(slot);
    let face = if object.zone() == Zone::Battlefield {
        if !object.is_phased_out() {
            let d = obs.derived(slot);
            return Some(Shown {
                types: d.types,
                power: vellum_engine::Number::to_i64(d.power),
                toughness: vellum_engine::Number::to_i64(d.toughness),
                keywords: d.keywords,
            });
        }
        t.def(obs.card(slot)?).face(object.face())
    } else if object.zone() == Zone::Stack && object.face() == FaceIx::DOWN {
        &vellum_engine::card::FACE_DOWN
    } else {
        return None;
    };
    Some(Shown {
        types: face.types,
        power: i64::from(face.power.unwrap_or(0)),
        toughness: i64::from(face.toughness.unwrap_or(0)),
        keywords: face.keywords,
    })
}

/// Whether ability `index` of `list` is triggered, and how many paragraphs of the face's text
/// say abilities of its kind (triggered, or activated) before the one that says it, so the UI
/// finds its paragraph.
pub(super) fn ability_order(list: &[Ability], index: u8) -> (bool, u8) {
    // Triggered, or activated (mana abilities are written as activated ones are); the other
    // kinds have no paragraph of their own to find.
    let class = |a: &Ability| match a.kind() {
        AbilityKind::Triggered => Some(true),
        AbilityKind::Activated | AbilityKind::Mana => Some(false),
        _ => None,
    };
    let kind = list.get(usize::from(index)).and_then(class) == Some(true);
    let nth = paragraphs_before(list, usize::from(index), |a| class(a) == Some(kind));
    (kind, nth)
}

/// How many paragraphs of a face's text say abilities of one kind (those `of_kind` accepts)
/// before the one that says ability `index` of `list`: an ability said in the paragraph of
/// the one before it ([`Ability::shares_paragraph`]) has none of its own, as the attack
/// trigger of "Whenever this creature enters or attacks" does.
pub(super) fn paragraphs_before(
    list: &[Ability],
    index: usize,
    of_kind: impl Fn(&Ability) -> bool,
) -> u8 {
    let own = |a: &&Ability| of_kind(a) && !a.shares_paragraph();
    let before = list.iter().take(index).filter(own).count();
    // Said in the paragraph before its own, it is the last of those counted.
    let shares = list
        .get(index)
        .is_some_and(|a| of_kind(a) && a.shares_paragraph());
    u8::try_from(before - usize::from(shares)).expect("a face has fewer than 256 abilities")
}
