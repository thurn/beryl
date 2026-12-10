//! The public counters, mana, life and piles of each seat.

use vellum_engine::layout::Queue;

use vellum_engine::{
    Candidates, GameTable, Layout, Observation, Opt, Seat, SlotId, State, Zone, ZoneKey,
};

use super::super::{
    CommanderDamage, CompanionView, DungeonView, ManaPool, NamedCounter, ObjectId,
    PlayerDesignation, PlayerState, Side, slots, slots_by_id,
};

/// The player whose open decision offers the companion special action.
pub(super) fn companion_payer<L: Layout>(moment: super::Moment<'_, L>) -> Option<Seat> {
    let decision = match moment {
        super::Moment::Deciding(_, decision, _) => decision,
        super::Moment::Thinking { decision, .. } => decision?,
        _ => return None,
    };
    let Candidates::Options(opts) = &decision.candidates else {
        return None;
    };
    opts.iter()
        .any(|opt| matches!(opt, Opt::Companion))
        .then_some(decision.player)
}

pub(super) fn player_state<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    p: Seat,
    can_pay_companion: bool,
) -> PlayerState {
    let player = obs.player(p);
    // Mana that remembers what it may be spent on counts as mana of its kind (CR 106.6: "This
    // doesn't affect the mana's type").
    let mut amounts = player
        .mana()
        .amounts()
        .map(vellum_engine::UnsignedNumber::to_u64);
    for mana in player.remembered_mana() {
        amounts[mana.color.index()] += 1;
    }
    let [white, blue, black, red, green, colorless] = amounts;
    // The commanders `p` owns that are in the command zone now, in slot order.
    let command: Vec<L::Slot> = state_command(obs, p);
    let mut named_counters: Vec<_> = obs
        .shown()
        .player_counters(p)
        .map(|(kind, count)| NamedCounter {
            name: kind.name().to_owned(),
            count: vellum_engine::Number::to_i64(count),
        })
        .collect();
    named_counters.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    PlayerState {
        life: vellum_engine::Number::to_i64(player.life()),
        mana: ManaPool {
            white,
            blue,
            black,
            red,
            green,
            colorless,
        },
        lands_played: player.lands_played(),
        land_plays_left: u8::try_from(vellum_engine::land_plays_left(obs.shown(), t, p))
            .unwrap_or(u8::MAX),
        mulligans: player.mulligans(),
        mulligan: player.mulligan().into(),
        library: own_pile(obs, obs.library(p)),
        graveyard: own_pile(obs, obs.graveyard(p)),
        emblems: player
            .emblems()
            .iter()
            .map(|&e| t.def(e).name.to_owned())
            .collect(),
        companion: obs.shown().companion(t, p).map(|(_, card)| CompanionView {
            name: t.def(card).name.to_owned(),
            can_pay: can_pay_companion,
        }),
        named_counters,
        designations: vellum_engine::protected_from_everything(obs.shown(), t, p)
            .then_some(PlayerDesignation::ProtectionFromEverything)
            .into_iter()
            .chain(
                vellum_card::PlayerDesignation::ALL
                    .into_iter()
                    .filter_map(|designation| {
                        obs.shown()
                            .holds_designation(p, designation)
                            .then_some(viewed(designation))
                    }),
            )
            .collect(),
        dungeon: dungeon(t, obs, p),
        completed_dungeons: obs.shown().dungeon_place(p).completed(),
        completed_dungeon_names: completed_dungeon_names(t, obs, p),
        // The session says who left, and why.
        left: None,
        hand_count: u8::try_from(obs.zone(ZoneKey::Of(p, Zone::Hand)).count()).unwrap_or(u8::MAX),
        command: slots(command.iter().copied()),
        commander_tax: command
            .iter()
            .map(|&slot| commander_tax(obs.casts(slot)))
            .collect(),
        commander_damage: commander_damage(obs, p),
    }
}

/// The additional generic mana of casting the commander that has been cast `casts` times from the
/// command zone ([CR 903.8]): "A commander cast from the command zone costs an additional {2} for
/// each previous time the player casting it has cast it from the command zone that game."
///
/// [CR 903.8]: https://yawgatog.com/resources/magic-rules/#R9038
fn commander_tax(casts: u8) -> u8 {
    casts.saturating_mul(2)
}

/// The combat damage each commander has dealt `victim`, for every commander that has dealt any
/// ([CR 903.10a]): "A player who's been dealt 21 or more combat damage by the same commander over
/// the course of the game loses the game."
///
/// [CR 903.10a]: https://yawgatog.com/resources/magic-rules/#R90310a
fn commander_damage<L: Layout>(obs: Observation<'_, L>, victim: Seat) -> Vec<CommanderDamage> {
    let state = obs.shown();
    state
        .seated()
        .in_seat_order()
        .flat_map(|owner| slots_by_id(state.commanders_of(owner)))
        .filter_map(|slot| {
            let amount = obs.commander_damage(victim, slot);
            (amount > 0).then(|| CommanderDamage {
                from: ObjectId(slot.num()),
                amount,
            })
        })
        .collect()
}

/// The commanders `p` owns that are in the command zone, in the protocol's object order.
fn state_command<L: Layout>(obs: Observation<'_, L>, p: Seat) -> Vec<L::Slot> {
    let in_zone = obs.command_zone();
    slots_by_id(obs.shown().commanders_of(p))
        .filter(|&slot| in_zone.contains(slot))
        .collect()
}

/// The names of the dungeons `p` has completed (CR 309.7), each once, in the game table's
/// order; empty in a game with no dungeon, without looking at the table's cards.
fn completed_dungeon_names<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    p: Seat,
) -> Vec<String> {
    let place = obs.shown().dungeon_place(p);
    if place.completed() == 0 {
        return Vec::new();
    }
    (1..=u8::MAX)
        .map_while(|number| Some((number, t.dungeon::<L::Card>(number)?.1)))
        .filter(|&(number, _)| place.has_completed(number))
        .map(|(_, def)| def.name.to_owned())
        .collect()
}

/// The dungeon `p` has in the command zone, its rooms and the one their venture marker is on.
fn dungeon<L: Layout>(t: &GameTable, obs: Observation<'_, L>, p: Seat) -> Option<DungeonView> {
    let place = obs.shown().dungeon_place(p);
    let (_, def) = t.dungeon::<L::Card>(place.dungeon())?;
    Some(DungeonView {
        name: def.name.to_owned(),
        rooms: (def.faces[0].abilities.iter())
            .filter_map(|ability| Some(ability.room_of()?.name.to_owned()))
            .collect(),
        room: place.room(),
    })
}

/// A player's own library or graveyard, `pile`: empty in a shared-deck game, whose piles are
/// [`PlayerView::shared`]'s.
fn own_pile<L: Layout>(obs: Observation<'_, L>, pile: &[L::Slot]) -> Vec<ObjectId> {
    if obs.shown().shares_zones() {
        Vec::new()
    } else {
        slots(pile.iter().copied())
    }
}

/// The designation a player holds, as the view names it.
pub(crate) fn viewed(designation: vellum_card::PlayerDesignation) -> PlayerDesignation {
    match designation {
        vellum_card::PlayerDesignation::Monarch => PlayerDesignation::Monarch,
        vellum_card::PlayerDesignation::Initiative => PlayerDesignation::Initiative,
        vellum_card::PlayerDesignation::CitysBlessing => PlayerDesignation::CitysBlessing,
    }
}

/// Player `p` as the viewer of `obs` sees them: their position after the viewer in turn order
/// among every seated player, those who left included, so that a player's side never changes
/// during a game. The viewer is [`Side::YOU`], and at a table of two the other player is
/// [`Side::OPPONENT`].
pub(crate) fn side<L: Layout>(obs: Observation<'_, L>, p: Seat) -> Side {
    side_in(obs.shown(), obs.viewer(), p)
}

/// Player `p` as `viewer` sees them in the game `s`, as [`side`] says.
pub(crate) fn side_in<L: Layout>(s: &State<L>, viewer: Seat, p: Seat) -> Side {
    if p == viewer {
        return Side::YOU;
    }
    let position = s
        .players_in_turn_order_from(viewer, s.seated())
        .position(|seat| seat == p)
        .expect("a seated player");
    Side::new(u8::try_from(position).expect("a seat fits in u8"))
}
