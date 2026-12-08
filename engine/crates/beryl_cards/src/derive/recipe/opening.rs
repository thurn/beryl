//! Setup and legal game actions for each event recipe.

use beryl_card::{
    Amount, Behavior, CardDef, CastingOption, Castings, Comparison, Condition, CounterKind, Effect,
    FaceIx, Filter, ManaColor, ManaCost, Objects, Players, Seat, TargetKind, Types,
};
use beryl_engine::{DecisionKind, TurnStep, Zone};
use beryl_scenario::{Action, P0, P1, Permanent, Scenario};
use beryl_scenario_types::ME;

use super::{CombatAction, Recipe, players};
use crate::derive::play::Stimulus;
use crate::derive::position::{LAST_TURN, Place, TURN, preamble, printed, start};
use crate::{CARDS, names, props};

mod mana;

pub(in crate::derive) struct Opening {
    pub(in crate::derive) label: String,
    pub(in crate::derive) start: Scenario,
    pub(in crate::derive) place: Place,
    pub(in crate::derive) stimuli: Vec<Stimulus>,
}

impl Opening {
    pub(super) fn new(def: &'static CardDef, place: Place, label: impl Into<String>) -> Self {
        Self {
            label: format!("{} {}", label.into(), place.words()),
            start: start(def, place, None),
            place,
            stimuli: preamble(def, place),
        }
    }

    fn hand(&mut self, player: Seat, card: &'static str) {
        let setup = &mut self.start.setup.players[player.index()];
        if !setup.hand.contains(&card) {
            setup.hand = Vec::leak([setup.hand, &[card]].concat());
        }
    }

    fn graveyard_target(&mut self, def: &CardDef, filter: Filter) -> bool {
        let eligible = |name: &str, player| {
            CARDS
                .get(name)
                .is_some_and(|card| matches(filter, card, player, Zone::Graveyard))
        };
        let players = &mut self.start.setup.players;
        if Seat::BOTH.into_iter().any(|player| {
            players[player.index()]
                .graveyard
                .iter()
                .any(|card| eligible(card, player))
        }) {
            return false;
        }
        let candidates = || {
            props::ALL
                .iter()
                .filter_map(|prop| CARDS.get(prop.card))
                .chain(CARDS.cards().iter().copied())
        };
        // Put the target across the table when the filter permits either graveyard.
        for player in [P1, P0] {
            if let Some(card) = candidates().find(|card| {
                card.name != def.name && matches(filter, card, player, Zone::Graveyard)
            }) {
                let setup = &mut players[player.index()];
                setup.graveyard = Vec::leak([setup.graveyard, &[card.name]].concat());
                self.admit(def, card.name);
                return true;
            }
        }
        false
    }

    /// Add props of different types until the controller's graveyard meets the threshold.
    fn graveyard_types(&mut self, def: &CardDef, count: u8) -> bool {
        let mut graveyard = self.start.setup.players[P0.index()].graveyard.to_vec();
        let mut types = graveyard
            .iter()
            .filter_map(|card| CARDS.get(card))
            .fold(Types::NONE, |types, card| types.union(card.front().types));
        for card in props::ALL.iter().filter_map(|prop| CARDS.get(prop.card)) {
            if types.0.count_ones() >= u32::from(count) {
                break;
            }
            let added = card.front().types;
            if card.name != def.name && !types.contains(added) {
                types = types.union(added);
                graveyard.push(card.name);
            }
        }
        if types.0.count_ones() < u32::from(count) {
            return false;
        }
        self.start.setup.players[P0.index()].graveyard = Vec::leak(graveyard);
        true
    }

    /// Add one qualifying card for each count-at-least-one check of your graveyard.
    fn dig_graveyard(&mut self, def: &CardDef, condition: &Condition) -> Option<()> {
        let checks = match condition {
            Condition::All(checks) => *checks,
            check => std::slice::from_ref(check),
        };
        let setup = &mut self.start.setup.players[P0.index()];
        let mut graveyard = setup.graveyard.to_vec();
        for check in checks {
            let Condition::Compare(Amount::Count(objects), Comparison::AtLeast, Amount::Fixed(1)) =
                *check
            else {
                return None;
            };
            let filter = match *objects {
                Objects::InZoneOf {
                    zone: Zone::Graveyard,
                    players: Players::You,
                    filter,
                } => filter,
                Objects::Matching(
                    Objects::InZoneOf {
                        zone: Zone::Graveyard,
                        players: Players::You,
                        filter: Filter::Any,
                    },
                    filter,
                ) => filter,
                _ => return None,
            };
            let eligible = |card: &CardDef| matches(filter, card, P0, Zone::Graveyard);
            if !graveyard
                .iter()
                .filter_map(|name| CARDS.get(name))
                .any(eligible)
            {
                let card = props::ALL
                    .iter()
                    .filter_map(|prop| CARDS.get(prop.card))
                    .find(|card| card.name != def.name && eligible(card))?;
                graveyard.push(card.name);
            }
        }
        if graveyard.len() == setup.graveyard.len() {
            return None;
        }
        setup.graveyard = Vec::leak(graveyard);
        Some(())
    }

    fn permanent(&mut self, player: Seat, card: &'static str) {
        let setup = &mut self.start.setup.players[player.index()];
        setup.permanents = Vec::leak([setup.permanents, &[Permanent::new(card)]].concat());
    }

    fn admit(&mut self, def: &CardDef, card: &'static str) {
        if card != def.name && !props::ALL.iter().any(|prop| prop.card == card) {
            self.start.interaction = Vec::leak([self.start.interaction, &[card]].concat());
        }
    }

    fn own_turn(&mut self, player: Seat) {
        if player == P1 {
            self.stimuli
                .push(Stimulus::PassUntil(LAST_TURN, TurnStep::PrecombatMain));
        }
    }

    fn cast(&mut self, def: &CardDef, player: Seat, card: &'static str) {
        self.hand(player, card);
        self.admit(def, card);
        self.stimuli.push(Stimulus::Try(Action::cast(player, card)));
    }

    fn aim(&mut self, player: Seat, card: &'static str) {
        self.stimuli.push(Stimulus::Aim(Action::choose(
            player,
            DecisionKind::Target,
            card,
        )));
    }
}

/// Cast with only the lands needed for a mana-spent condition. Extra lands would let an oracle
/// choose a different payment, even when Beryl can replay its own choice.
pub(in crate::derive) fn spent_mana_openings(def: &'static CardDef) -> Vec<Opening> {
    let face = def.front();
    let mut costs = Vec::new();
    face.abilities
        .iter()
        .filter_map(|ability| match ability.condition() {
            Some(&Condition::SpentMana(cost)) if !costs.contains(&cost) => {
                costs.push(cost);
                Some(cost)
            }
            _ => None,
        })
        .filter_map(|cost| {
            let lands = lands_for_mana_spent(face.cost, cost)?;
            let mut opening = Opening::new(def, Place::Hand, format!("cast spending {cost:?}"));
            opening.start.setup.players[P0.index()].permanents = Vec::leak(lands);
            opening.stimuli.push(Stimulus::Try(ME.casts(def.name)));
            Some(opening)
        })
        .collect()
}

fn lands_for_mana_spent(price: ManaCost, required: ManaCost) -> Option<Vec<Permanent>> {
    if required.hybrid.has_pairs() || required.total(0) > price.total(0) {
        return None;
    }
    let mut paid = price.symbols.map(usize::from);
    let minimum = required.symbols.map(usize::from);
    for (colors, count) in price.hybrid.pairs() {
        for _ in 0..count {
            let color = (0..paid.len())
                .filter(|&color| colors & (1 << color) != 0)
                .max_by_key(|&color| minimum[color].saturating_sub(paid[color]))?;
            paid[color] += 1;
        }
    }
    // Any remaining required color can pay part of the generic cost.
    let missing: usize = paid
        .iter()
        .zip(minimum)
        .map(|(&paid, minimum)| minimum.saturating_sub(paid))
        .sum();
    let spare = usize::from(price.generic).checked_sub(missing)?;
    for (paid, minimum) in paid.iter_mut().zip(minimum) {
        *paid = (*paid).max(minimum);
    }
    paid[ManaColor::White.index()] += spare;
    let names = [
        names::PLAINS,
        names::ISLAND,
        names::SWAMP,
        names::MOUNTAIN,
        names::FOREST,
        names::STRIP_MINE,
    ];
    Some(
        names
            .into_iter()
            .zip(paid)
            .flat_map(|(land, count)| std::iter::repeat_n(Permanent::new(land), count))
            .collect(),
    )
}

/// Match printed characteristics in the zone where the planned event will happen. The engine
/// still makes the real trigger and replacement checks after continuous effects.
fn matches(filter: Filter, def: &CardDef, owner: Seat, zone: Zone) -> bool {
    match filter {
        Filter::Whose(whose) | Filter::Owned(whose) => players(*whose).contains(&owner),
        Filter::Not(inner) => !matches(*inner, def, owner, zone),
        Filter::All(filters) => filters.iter().all(|&f| matches(f, def, owner, zone)),
        Filter::AnyOf(filters) => filters.iter().any(|&f| matches(f, def, owner, zone)),
        part => printed(part, Permanent::new(def.name), def.front(), zone).unwrap_or(false),
    }
}

fn cast_partner(def: &CardDef, player: Seat, filter: Filter, zone: Zone) -> Option<&'static str> {
    // Try the simple props first. Use the implemented pool for a printed restriction none
    // of them fits, such as legendary. Keep the first match so a new card does not add runs.
    let practice = [
        props::VANILLA,
        props::SORCERY,
        props::REGENERATION,
        props::EQUIPMENT,
        props::FLIER,
    ];
    practice
        .into_iter()
        .filter_map(|prop| CARDS.get(prop.card))
        .chain(CARDS.cards().iter().copied())
        .find(|partner| {
            let face = partner.front();
            def.name != partner.name
                && !face.types.contains(Types::LAND)
                && (zone != Zone::Battlefield
                    || !face.types.intersects(Types::INSTANT.union(Types::SORCERY)))
                && face.cost.mana_value() <= 5
                && matches(filter, partner, player, zone)
        })
        .map(|partner| partner.name)
}

pub(super) fn source_name(def: &CardDef, place: Place) -> &'static str {
    match place {
        Place::Battlefield(face) => def.face(face).name,
        _ => def.name,
    }
}

/// Cross a single chapter threshold using the turn-based action at precombat main.
fn chapter_opening(def: &'static CardDef, place: Place, chapter: u8) -> Option<Opening> {
    let Place::Battlefield(face) = place else {
        return None;
    };
    let mut out = Opening::new(def, place, format!("reach chapter {chapter}"));
    out.start = out.start.at(TURN, P0, TurnStep::Draw);
    let setup = &mut out.start.setup.players[P0.index()];
    let mut permanents = setup.permanents.to_vec();
    let saga = permanents.iter_mut().find(|p| p.card == def.name)?;
    *saga = saga.counters(CounterKind::Lore, chapter - 1);
    setup.permanents = Vec::leak(permanents);
    out.stimuli = vec![Stimulus::PassUntil(TURN, TurnStep::PrecombatMain)];
    for ability in def.face(face).abilities {
        if ability
            .chapter_numbers()
            .is_some_and(|(first, last)| (first..=last).contains(&chapter))
        {
            for target in ability.targets() {
                if target.kind == TargetKind::GraveyardCard {
                    out.graveyard_target(def, target.filter);
                }
            }
        }
    }
    Some(out)
}

#[allow(clippy::too_many_lines)]
pub(super) fn open_recipe(def: &'static CardDef, place: Place, recipe: Recipe) -> Option<Opening> {
    let new = |label: &str| Opening::new(def, place, label);
    let source = source_name(def, place);
    let out = match recipe {
        // Existing openings already play the source from each zone where the engine offers it.
        Recipe::PlaySource => return None,
        Recipe::PayWithLinkedMana => {
            // The base hand has a white nonartifact spell to exile. The artifact costs
            // {W}, which the Island cannot pay for.
            const LANDS: &[Permanent] = &[Permanent::new(names::ISLAND)];
            let mut out = new("pay for a spell with mana from a linked card");
            out.start.setup.players[P0.index()].permanents = LANDS;
            out.cast(def, P0, source);
            out.cast(def, P0, props::ARTIFACT.card);
            out
        }
        Recipe::TapLandForMana(filter, minimum) => {
            return mana::threshold_replacement(def, place, filter, minimum);
        }
        Recipe::Chapter(chapter) => return chapter_opening(def, place, chapter),
        Recipe::ClassLevel(level) => return super::designation::reach_level(def, place, level),
        Recipe::ActivateWithGraveyardTarget(index, filter) => {
            let mut out = new("activate with another graveyard target");
            if !out.graveyard_target(def, filter) {
                return None;
            }
            out.stimuli
                .push(Stimulus::Try(Action::activate(P0, source, index)));
            out
        }
        Recipe::WithGraveyardTypes(count) => {
            let mut out = new("go to combat with enough card types in the graveyard");
            if !out.graveyard_types(def, count) {
                return None;
            }
            out.stimuli.extend([
                Stimulus::PassUntil(TURN, TurnStep::EndOfCombat),
                Stimulus::Keep,
            ]);
            out
        }
        Recipe::DigWithGraveyard(condition) => {
            let mut out = new("dig with the required cards in your graveyard");
            out.dig_graveyard(def, condition)?;
            out.cast(def, P0, source);
            out
        }
        Recipe::TargetAttacker {
            attacker,
            action,
            through_damage,
        } => {
            let (turn, label) = if attacker == P0 {
                (TURN, "target an attacker on your turn")
            } else {
                (LAST_TURN, "target an attacker on the opponent's turn")
            };
            let mut out = new(label);
            // The opponent already starts with creatures. Give the source's controller
            // one too, then let the walk explore the attacker choices.
            if attacker == P0 {
                out.permanent(P0, props::VANILLA.card);
            }
            let action = match action {
                CombatAction::Cast => Action::cast(P0, source),
                CombatAction::Activate(index) => Action::activate(P0, source, index),
            };
            out.stimuli.extend([
                Stimulus::PassUntil(turn, TurnStep::DeclareAttackers),
                Stimulus::PassPriorityTo(P0),
                Stimulus::Try(action),
            ]);
            if through_damage {
                out.stimuli.extend([
                    Stimulus::PassUntil(turn, TurnStep::EndOfCombat),
                    Stimulus::Keep,
                ]);
            }
            out
        }
        Recipe::Attack(_) | Recipe::AttackWithout(_) => {
            let player = match recipe {
                Recipe::Attack(player) => player,
                _ => P0,
            };
            let mut out = new(if player == P0 {
                "attack with your creatures"
            } else {
                "face an opponent attack"
            });
            if player == P0 && !def.front().types.contains(Types::CREATURE) {
                out.permanent(P0, props::VANILLA.card);
            }
            if player == P1 {
                // One untapped ground attacker can be blocked by a ground creature.
                let setup = &mut out.start.setup.players[P1.index()];
                setup.permanents = Vec::leak(
                    setup
                        .permanents
                        .iter()
                        .copied()
                        .filter(|p| p.card != props::FLIER.card)
                        .collect(),
                );
            }
            if let Recipe::AttackWithout(filter) = recipe {
                let setup = &mut out.start.setup.players[P1.index()];
                setup.permanents = Vec::leak(
                    setup
                        .permanents
                        .iter()
                        .copied()
                        .filter(|p| {
                            CARDS
                                .get(p.card)
                                .is_none_or(|def| !matches(filter, def, P1, Zone::Battlefield))
                        })
                        .collect(),
                );
                out.permanent(P0, props::FLIER.card);
            }
            out.stimuli.push(Stimulus::PassUntil(
                if player == P0 { TURN } else { LAST_TURN },
                TurnStep::EndOfCombat,
            ));
            out.stimuli.push(Stimulus::Keep);
            out
        }
        Recipe::Step(player, step) => {
            let mut out = new("wait for a step");
            out.stimuli.push(Stimulus::PassUntil(
                if player == P0 { TURN } else { LAST_TURN },
                step,
            ));
            out
        }
        Recipe::BeginTurnWithTappedSource => {
            let mut out = new("begin your turn with the source tapped");
            out.start = out.start.at(TURN - 1, P1, TurnStep::End);
            let setup = &mut out.start.setup.players[P0.index()];
            let mut permanents = setup.permanents.to_vec();
            let permanent = permanents.iter_mut().find(|p| p.card == def.name)?;
            *permanent = permanent.tapped();
            setup.permanents = Vec::leak(permanents);
            out.stimuli
                .extend([Stimulus::PassUntil(TURN, TurnStep::Upkeep), Stimulus::Keep]);
            out
        }
        Recipe::Cast(player, filter, zone, count) => {
            let card = cast_partner(def, player, filter, zone)?;
            let mut out = if count == 1 {
                new("cast a matching spell")
            } else {
                Opening::new(def, place, format!("cast {count} spells"))
            };
            out.own_turn(player);
            out.cast(def, player, card);
            let cost = CARDS.get(card)?.front().cost;
            if count > 1 {
                let copies = usize::from(count - 1);
                let setup = &mut out.start.setup.players[player.index()];
                let mut hand = setup.hand.to_vec();
                hand.extend(std::iter::repeat_n(card, copies));
                setup.hand = hand.leak();
                out.stimuli.extend(std::iter::repeat_n(
                    Stimulus::Try(Action::cast(player, card)),
                    copies,
                ));
                for _ in 0..usize::from(cost.generic) * copies {
                    out.permanent(player, names::ISLAND);
                }
            }
            for (land, symbols) in [
                names::PLAINS,
                names::ISLAND,
                names::SWAMP,
                names::MOUNTAIN,
                names::FOREST,
                names::WASTES,
            ]
            .into_iter()
            .zip(cost.symbols)
            {
                for _ in 0..u16::from(count) * u16::from(symbols) {
                    out.permanent(player, land);
                }
            }
            if player == P1 {
                out.permanent(player, names::ISLAND);
                out.permanent(player, names::ISLAND);
            }
            out
        }
        Recipe::CastWithManaValueLimit => {
            let mut out = Opening::new(def, place, "cast with more mana than lands");
            out.own_turn(P1);
            out.permanent(P1, names::MANA_CRYPT);
            out.admit(def, names::MANA_CRYPT);
            // The artifact's two X symbols make its mana value grow faster than X.
            out.cast(def, P1, names::CHALICE_OF_THE_VOID);
            out
        }
        Recipe::CastAfterNaming {
            player,
            extra,
            named,
        } => {
            let card = props::VANILLA.card;
            let chosen = if named { card } else { props::FLIER.card };
            let spell = if named {
                "the chosen spell"
            } else {
                "a spell with another name"
            };
            let cast = if player == P0 {
                "cast"
            } else {
                "have the opponent cast"
            };
            let mut out = Opening::new(def, place, format!("{cast} {spell}"));
            out.cast(def, P0, source);
            out.stimuli.push(Stimulus::Act(ME.names(chosen)));
            out.own_turn(player);
            out.cast(def, player, card);
            for _ in 0..extra {
                out.permanent(player, names::ISLAND);
            }
            out
        }
        Recipe::PlayLand(player, filter) => {
            let land = [
                names::PLAINS,
                names::ISLAND,
                names::SWAMP,
                names::MOUNTAIN,
                names::FOREST,
            ]
            .into_iter()
            .filter(|&land| land != def.name)
            .find(|land| {
                CARDS
                    .get(land)
                    .is_some_and(|land| matches(filter, land, player, Zone::Battlefield))
            })?;
            let mut out = new("play a land");
            out.own_turn(player);
            out.hand(player, land);
            out.stimuli
                .push(Stimulus::Try(Action::PlayLand { player, card: land }));
            out
        }
        Recipe::Draw(player)
        | Recipe::DrawFromShortLibrary(player)
        | Recipe::DrawWithSmallHand(player, _) => {
            let mut out = new("draw outside the draw step");
            out.own_turn(player);
            if let Recipe::DrawWithSmallHand(_, count) = recipe {
                let hand = &mut out.start.setup.players[P0.index()].hand;
                if hand.len() <= usize::from(count) {
                    return None;
                }
                *hand = &hand[..usize::from(count)];
                out.label.push_str(" with a small hand");
            }
            if matches!(recipe, Recipe::DrawFromShortLibrary(_)) {
                out.start.setup.players[player.index()].library = &[names::ISLAND];
                out.cast(def, player, names::THIRST_FOR_DISCOVERY);
            } else {
                out.cast(def, player, names::TWISTED_IMAGE);
                out.aim(player, props::FLIER.card);
            }
            out
        }
        Recipe::MillBatch(player, filter) => {
            let mut out = new("mill matching cards together");
            let candidates = props::ALL
                .iter()
                .map(|prop| prop.card)
                .chain([names::ISLAND]);
            let card = candidates.filter_map(|name| CARDS.get(name)).find(|card| {
                card.name != def.name && matches(filter, card, player, Zone::Graveyard)
            })?;
            let mut library = vec![card.name; 2];
            library.extend(&[names::ISLAND; 3]);
            if player == P1 {
                // The draw for the turn happens before this player's mill spell.
                library.insert(0, names::ISLAND);
            }
            out.start = out.start.library(player, Vec::leak(library));
            out.permanent(player, names::ISLAND);
            out.own_turn(player);
            out.cast(def, player, names::MENTAL_NOTE);
            out
        }
        Recipe::Discard(player, filter) => {
            let mut out = new("draw and discard");
            let partner = names::JACE_VRYNS_PRODIGY;
            if partner == def.name {
                return None;
            }
            // Looting once gives the discard trigger one object to act on, even
            // when the player has several cards they could discard.
            out.permanent(player, partner);
            out.admit(def, partner);
            if let Some(card) = cast_partner(def, player, filter, Zone::Hand) {
                out.hand(player, card);
                out.admit(def, card);
            }
            out.own_turn(player);
            out.stimuli
                .push(Stimulus::Try(Action::activate(player, partner, 0)));
            out
        }
        Recipe::GainLife(recipient) => {
            let player = if recipient == P0 { P1 } else { P0 };
            let mut out = new("gain life");
            if recipient == P0 && !def.front().types.contains(Types::CREATURE) {
                out.permanent(P0, props::VANILLA.card);
            }
            out.own_turn(player);
            out.cast(def, player, props::SORCERY.card);
            out
        }
        Recipe::LoseLife(player, threshold) => {
            let mut out = new("lose life by paying for a land");
            out.start.setup.players[player.index()].life = i16::from(threshold) + 1;
            out.own_turn(player);
            out.hand(player, props::REMOVAL.card);
            out.stimuli.push(Stimulus::Try(Action::PlayLand {
                player,
                card: props::REMOVAL.card,
            }));
            out
        }
        Recipe::Escape => {
            let mut out = new("cast a spell with granted escape");
            let card = props::SORCERY.card;
            out.start.setup.players[P0.index()].hand = &[names::PLAINS];
            out.start.setup.players[P0.index()].graveyard =
                Vec::leak(vec![card, names::PLAINS, names::ISLAND, names::MOUNTAIN]);
            out.stimuli.push(Stimulus::Try(Action::Cast {
                player: P0,
                card,
                face: FaceIx::FRONT,
                costs: Castings::ESCAPE,
            }));
            out
        }
        Recipe::PermitFromGraveyard(ability) => {
            let mut out = new("use a casting permission from the graveyard");
            let spell = props::SORCERY.card;
            let setup = &mut out.start.setup.players[P0.index()];
            setup.graveyard = Vec::leak(vec![spell]);
            setup.hand = Vec::leak(
                setup
                    .hand
                    .iter()
                    .copied()
                    .filter(|&card| card != spell)
                    .collect(),
            );
            if let Some(index) = ability {
                out.stimuli
                    .push(Stimulus::Try(Action::activate(P0, source, index)));
            } else {
                out.cast(def, P0, def.name);
            }
            out.stimuli
                .push(Stimulus::CastFrom(P0, spell, Zone::Graveyard));
            out
        }
        Recipe::PermitFromExile => {
            let mut out = new("use a casting permission from exile");
            let spell = props::VANILLA.card;
            out.start.setup.players[P1.index()].hand = Vec::leak(vec![spell, names::PLAINS]);
            out.permanent(P1, names::ISLAND);
            out.permanent(P1, names::ISLAND);
            out.cast(def, P0, def.name);
            out.own_turn(P1);
            out.stimuli.push(Stimulus::CastFrom(P1, spell, Zone::Exile));
            out
        }
        Recipe::CastPlaneswalker => {
            let mut out = new("cast a planeswalker");
            for _ in 0..4 {
                out.permanent(P0, names::ISLAND);
            }
            out.cast(def, P0, props::PLANESWALKER.card);
            out
        }
        Recipe::ExileCreature => {
            let mut out = new("exile a creature");
            out.cast(def, P0, props::ARTIFACT.card);
            out.aim(P0, props::VANILLA.card);
            out
        }
        Recipe::DamageCreature | Recipe::DamagePlayer => {
            let mut out = new(if recipe == Recipe::DamageCreature {
                "deal damage to a creature"
            } else {
                "deal damage to a player"
            });
            out.cast(def, P0, names::LIGHTNING_BOLT);
            if recipe == Recipe::DamageCreature {
                out.aim(P0, props::FLIER.card);
            } else {
                out.stimuli.push(Stimulus::Aim(Action::answer(
                    P0,
                    DecisionKind::Target,
                    beryl_scenario::Pick::Player { player: P1 },
                )));
            }
            out
        }
        Recipe::Destroy(player) | Recipe::CreateTokens(player) => {
            let creates = matches!(recipe, Recipe::CreateTokens(_));
            let caster = if creates {
                if player == P0 { P1 } else { P0 }
            } else {
                player
            };
            let mut out = new(if creates {
                "create tokens"
            } else {
                "destroy a creature"
            });
            let mut target = props::FLIER.card;
            if caster == P1 {
                out.permanent(P1, names::PLAINS);
                if !def.front().types.contains(Types::CREATURE) || creates {
                    out.permanent(P0, props::VANILLA.card);
                    target = props::VANILLA.card;
                } else {
                    target = source;
                }
            }
            out.own_turn(caster);
            out.cast(def, caster, names::GET_LOST);
            out.aim(caster, target);
            out
        }
        Recipe::RemoveSource | Recipe::TargetSource => {
            let mut out = new("target the source with removal");
            if place == Place::Hand {
                out.permanent(P0, props::VANILLA.card);
                let setup = &mut out.start.setup.players[P1.index()];
                setup.graveyard = Vec::leak([setup.graveyard, &[props::VANILLA.card]].concat());
                out.cast(def, P0, def.name);
            }
            out.own_turn(P1);
            out.cast(def, P1, props::REMOVAL.card);
            out.aim(P1, source);
            out
        }
        Recipe::ReturnCreature => {
            let mut out = new("return a creature from exile");
            out.cast(def, P0, names::FLICKERWISP);
            out.aim(P0, props::FLIER.card);
            out.stimuli.push(Stimulus::PassUntil(TURN, TurnStep::End));
            out
        }
        Recipe::Mutate => {
            let mut out = new("mutate a creature");
            out.permanent(P0, props::VANILLA.card);
            let (index, _) = def
                .front()
                .casting
                .iter()
                .enumerate()
                .find(|(_, option)| matches!(option, CastingOption::Mutate { .. }))?;
            out.stimuli.push(Stimulus::Try(Action::Cast {
                player: P0,
                card: def.name,
                face: FaceIx::FRONT,
                costs: Castings::only(u8::try_from(index).ok()?),
            }));
            out
        }
        Recipe::RemoveLastCounter(kind) => {
            let mut out = new("remove the source's last counter");
            let (index, _) = def.front().abilities.iter().enumerate().find(|(_, a)| {
                matches!(a.body(), Behavior::Data(Effect::RemoveCounters { kind: removed, .. }) if *removed == kind)
            })?;
            let setup = &mut out.start.setup.players[P0.index()];
            let mut permanents = setup.permanents.to_vec();
            let permanent = permanents.iter_mut().find(|p| p.card == def.name)?;
            *permanent = permanent.counters(kind, 1);
            setup.permanents = Vec::leak(permanents);
            out.stimuli.push(Stimulus::Try(Action::activate(
                P0,
                source,
                u8::try_from(index).ok()?,
            )));
            out
        }
        Recipe::EmptyHand => {
            let mut out = new("observe the source with an empty hand");
            out.start.setup.players[P0.index()].hand = &[];
            out.stimuli
                .push(Stimulus::PassUntil(TURN, TurnStep::PostcombatMain));
            out.stimuli.push(Stimulus::Keep);
            out
        }
        Recipe::ObserveState | Recipe::WithoutPermanent(_) => {
            let mut out = new("wait for the state condition");
            if let Recipe::WithoutPermanent(filter) = recipe {
                for player in Seat::BOTH {
                    let setup = &mut out.start.setup.players[player.index()];
                    setup.permanents = Vec::leak(
                        setup
                            .permanents
                            .iter()
                            .copied()
                            .filter(|p| {
                                p.card == def.name
                                    || CARDS.get(p.card).is_none_or(|def| {
                                        !matches(filter, def, player, Zone::Battlefield)
                                    })
                            })
                            .collect(),
                    );
                }
            }
            out.stimuli
                .push(Stimulus::PassUntil(TURN, TurnStep::PostcombatMain));
            out
        }
    };
    Some(out)
}
