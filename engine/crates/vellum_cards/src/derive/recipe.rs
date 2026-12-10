//! Starting positions and game actions that exercise a card's abilities. Recipes change
//! only their own starting positions, so ordinary openings keep their original setup.

use std::cell::RefCell;

use vellum_card::mana::Kinds;
use vellum_card::{
    Ability, AbilityKind, Amount, Behavior, CardDef, CastNumber, ChosenKind, Comparison, Condition,
    CounterKind, Designation, Draws, Effect, Filter, Governed, ManaChange, Node, Objects, Players,
    Replaced, Rewrite, Seat, SpellCost, Subject, Taken, TargetKind, Trigger, TriggerEvent,
};
use vellum_engine::{TurnStep, Zone, filter::is_for};
use vellum_scenario::{Counters, Live, P0, P1};

use super::position::Place;

mod designation;
mod graveyard;
mod opening;
mod stack;

use graveyard::{graveyard_grants, graveyard_recipe};
use opening::open_recipe;
pub(super) use opening::{Opening, priced_mana_openings, spent_mana_openings};
pub(super) use stack::openings as stack_openings;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Recipe {
    PlaySource,
    PayWithLinkedMana,
    Attack(Seat),
    /// The source attacks into two untapped ground creatures, which may each block it.
    AttackIntoBlockers,
    AttackWithout(Filter),
    TargetAttacker {
        attacker: Seat,
        action: CombatAction,
        through_damage: bool,
    },
    ActivateWithGraveyardTarget(u8, Filter),
    WithGraveyardTypes(u8),
    WithGraveyardCards(Filter, u8),
    DigWithGraveyard(&'static Condition),
    Step(Seat, TurnStep),
    BeginTurnWithTappedSource,
    Chapter(u8),
    ClassLevel(u8),
    Cast(Seat, Filter, Zone, u8),
    CastWithManaValueLimit,
    CastAfterNaming {
        player: Seat,
        extra: u8,
        named: bool,
    },
    PlayLand(Seat, Filter),
    TapLandForMana(Filter, u8),
    Draw(Seat),
    DrawFromShortLibrary(Seat),
    DrawWithSmallHand(Seat, u8),
    Discard(Seat, Filter),
    MillBatch(Seat, Filter),
    GainLife(Seat),
    LoseLife(Seat, u8),
    ExileCreature,
    Escape,
    Retrace,
    PermitFromGraveyard(Option<u8>),
    PermitFromExile,
    DamageCreature,
    DamagePlayer,
    Destroy(Seat),
    RemoveSource,
    TargetSource,
    /// The opponent casts Lightning Bolt at the source, which is dealt damage.
    BoltSource,
    CreateTokens(Seat),
    CastPlaneswalker,
    ReturnCreature,
    Mutate,
    RemoveLastCounter(CounterKind),
    /// The source begins its controller's turn with one counter of the kind, for an upkeep
    /// ability that removes it.
    UpkeepWithLastCounter(CounterKind),
    WithoutPermanent(Filter),
    ObserveState,
    EmptyHand,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CombatAction {
    Cast,
    Activate(u8),
}

fn players(whose: Players) -> &'static [Seat] {
    match whose {
        Players::You => &[P0],
        Players::EachOpponent => &[P1],
        // Contextual player references are checked by the engine when the event occurs.
        _ => &Seat::BOTH,
    }
}

fn on(event: Trigger, recipe: impl Fn(Seat) -> Recipe) -> Vec<Recipe> {
    players(event.whose).iter().copied().map(recipe).collect()
}

/// Find the next step that could fire a delayed ability the opening actually created.
/// Delays that wait for a game action, such as their source leaving, use that action's
/// recipe instead.
pub(super) fn next_delayed_step(live: &Live, def: &CardDef) -> Option<(u16, TurnStep)> {
    let state = live.state();
    let table = live.table();
    let turn = state.turn();
    state
        .delayed()
        .iter()
        .filter_map(|pending| {
            let of = &pending.of;
            let source = table.def(of.card);
            if !std::ptr::eq(source, def) && !def.tokens.iter().any(|&t| std::ptr::eq(source, t)) {
                return None;
            }
            let trigger = of.ability.of_face(source.face(of.face)).trigger()?;
            let matches_step = |step| match trigger.event {
                TriggerEvent::Step(at) => step == at,
                TriggerEvent::MainPhase => {
                    matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain)
                }
                _ => false,
            };
            let matches_player = |player| is_for(&trigger.whose, player, of.controller.seat());
            if pending.turn.is_none_or(|due| due.get() == turn.number())
                && matches_player(turn.active())
                && let Some((step, _)) = state
                    .later_steps(table.format())
                    .find(|&(step, _)| matches_step(step))
            {
                return Some((turn.number(), step));
            }
            let step = table
                .format()
                .turn()
                .iter()
                .copied()
                .find(|&step| matches_step(step))?;
            let next_turn = match pending.turn {
                Some(due) if due.get() > turn.number() => due.get(),
                Some(_) => return None,
                None if matches_player(state.next_turn_player()) => turn.number() + 1,
                None => turn.number() + 2,
            };
            Some((next_turn, step))
        })
        .min()
}

/// The counters each possible payer starts with for a payment of any amount of them.
const ANY_AMOUNT_SETUP: u8 = 3;

/// Give each possible payer enough of each kind for the largest optional payment
/// the card can ask for. Other openings start with no counters, so a card that
/// earns counters or skips an unaffordable payment can also show that path.
pub(super) fn counter_payment_setup(def: &CardDef) -> [&'static [Counters]; 2] {
    let counts = RefCell::new([Vec::<Counters>::new(), Vec::new()]);
    for ability in def
        .faces
        .iter()
        .flat_map(|f| f.abilities.iter().chain(f.grants))
    {
        if let Behavior::Data(effect) = ability.body() {
            effect.any(&|instruction| {
                let payment = match *instruction {
                    Effect::MayPayCounters {
                        player,
                        kind,
                        count,
                    } => Some((player, kind, count)),
                    // Enough for a choice among several amounts, short of every mana value.
                    Effect::MayPayAnyCounters { player, kind } => {
                        Some((player, kind, ANY_AMOUNT_SETUP))
                    }
                    _ => None,
                };
                if let Some((player, kind, count)) = payment
                    && count > 0
                {
                    for &player in players(player) {
                        let counters = &mut counts.borrow_mut()[player.index()];
                        if let Some(existing) = counters.iter_mut().find(|c| c.kind == kind) {
                            existing.count = existing.count.max(count);
                        } else {
                            counters.push(Counters { kind, count });
                        }
                    }
                }
                false
            });
        }
    }
    counts
        .into_inner()
        .map(|c| if c.is_empty() { &[][..] } else { &*c.leak() })
}

/// Exhaustive so a new trigger event must say how to produce it.
#[allow(clippy::too_many_lines)] // One arm per trigger event.
fn trigger(event: Trigger) -> Vec<Recipe> {
    let filter = match event.subject {
        Subject::Carried(_) => return Vec::new(),
        Subject::This | Subject::AttachedTo | Subject::AttackingYouOrYourPlaneswalkers => {
            Filter::Any
        }
        Subject::A(filter) | Subject::Another(filter) | Subject::ThisOr(filter) => filter,
    };
    match event.event {
        TriggerEvent::Enters
        | TriggerEvent::EntersUntapped
        | TriggerEvent::Casts
        | TriggerEvent::CastsFrom(Zone::Hand)
            if matches!(event.subject, Subject::This) =>
        {
            // A trigger on "this" must ignore another permanent entering, so a land
            // played beside the source is an opening too.
            let mut recipes = vec![Recipe::PlaySource];
            if matches!(
                event.event,
                TriggerEvent::Enters | TriggerEvent::EntersUntapped
            ) {
                recipes.push(Recipe::PlayLand(P0, Filter::Any));
            }
            recipes
        }
        TriggerEvent::Enters | TriggerEvent::EntersUntapped => {
            let mut recipes = on(event, |player| Recipe::PlayLand(player, filter));
            recipes.extend(on(event, |player| {
                Recipe::Cast(player, filter, Zone::Battlefield, 1)
            }));
            if matches!(event.subject, Subject::Another(_) | Subject::ThisOr(_)) {
                recipes.push(Recipe::PlaySource);
            }
            recipes
        }
        // A land played, and the source played first for "another land".
        TriggerEvent::PlaysLand => {
            let mut recipes = on(event, |player| Recipe::PlayLand(player, filter));
            if matches!(event.subject, Subject::Another(_)) {
                recipes.push(Recipe::PlaySource);
            }
            recipes
        }
        TriggerEvent::Dies | TriggerEvent::Leaves if matches!(event.subject, Subject::This) => {
            vec![Recipe::RemoveSource, Recipe::Destroy(P1)]
        }
        TriggerEvent::Dies | TriggerEvent::Leaves => on(event, |player| {
            Recipe::Destroy(if player == P0 { P1 } else { P0 })
        }),
        TriggerEvent::Attacks | TriggerEvent::PlayerAttacks | TriggerEvent::AttacksAlone => {
            on(event, Recipe::Attack)
        }
        TriggerEvent::Blocks => vec![Recipe::Attack(P1)],
        // Two possible blockers, so a branch blocks with both and shows once-per-creature
        // apart from once-per-blocker.
        TriggerEvent::BecomesBlocked { .. } => vec![Recipe::AttackIntoBlockers],
        TriggerEvent::BlocksOrBecomesBlocked { .. } => {
            vec![Recipe::AttackIntoBlockers, Recipe::Attack(P1)]
        }
        // An ability of the face that removes the counter, activated or at the upkeep.
        TriggerEvent::LastCounterRemoved(kind) => vec![
            Recipe::RemoveLastCounter(kind),
            Recipe::UpkeepWithLastCounter(kind),
        ],
        // For combat damage the trigger's player is the recipient.
        TriggerEvent::DealsCombatDamageToPlayer(_) | TriggerEvent::CombatDamageBatch => {
            on(event, |recipient| {
                Recipe::Attack(if recipient == P0 { P1 } else { P0 })
            })
        }
        TriggerEvent::Step(step) | TriggerEvent::FirstStep(step) => {
            on(event, |player| Recipe::Step(player, step))
        }
        TriggerEvent::MainPhase => on(event, |player| {
            Recipe::Step(player, TurnStep::PostcombatMain)
        }),
        TriggerEvent::CreatesTokens => on(event, Recipe::CreateTokens),
        TriggerEvent::Casts | TriggerEvent::CastsFrom(Zone::Hand) => {
            let count = match event.cast_number {
                None => 1,
                Some(CastNumber::InTurn(count) | CastNumber::ByCaster(count)) => count,
            };
            on(event, |player| {
                Recipe::Cast(player, filter, Zone::Stack, count)
            })
        }
        TriggerEvent::Discards => on(event, |player| Recipe::Discard(player, filter)),
        TriggerEvent::PutIntoGraveyard { from } => graveyard(event, from, filter),
        // A draw outside the draw step reaches the second card of a turn, and an `n`th card
        // trigger it doesn't reach is a scenario in which nothing triggers.
        TriggerEvent::Draws(Draws::Each | Draws::Nth(_)) => on(event, Recipe::Draw),
        TriggerEvent::Draws(Draws::ExceptFirstInDrawStep) => {
            let mut recipes = on(event, Recipe::Draw);
            recipes.extend(on(event, |player| Recipe::Step(player, TurnStep::Draw)));
            recipes
        }
        TriggerEvent::BecomesTarget
        | TriggerEvent::BecomesTargetOfSpell
        | TriggerEvent::BecomesTargetOfSpellOrAbility => vec![Recipe::TargetSource],
        TriggerEvent::Mutates => vec![Recipe::Mutate],
        TriggerEvent::DealsDamage => vec![Recipe::Attack(P0)],
        TriggerEvent::IsDealtDamage { to, .. } => opening::dealt_damage(event, to),
        // A reflexive ability triggers as an instruction of its own face runs, which the
        // recipes of that instruction's ability reach.
        // A player takes a designation as an instruction of a card that gives it runs, which
        // the recipes of that instruction's ability reach. Miracle's ability triggers as its
        // own card is revealed while it is drawn, which no recipe of another object reaches.
        // A room's ability triggers as its owner ventures, which the recipes of the
        // instruction that makes them venture reach. An exploit ability's own resolution makes
        // "exploits a creature" trigger. No recipe yet takes a card out of a graveyard. A permanent becomes monstrous as its
        // own monstrosity ability resolves, which the recipes of that ability reach.
        TriggerEvent::LeavesGraveyard
        | TriggerEvent::DiesOrExiled
        | TriggerEvent::BecomesMonstrous
        | TriggerEvent::TurnedFaceUp
        | TriggerEvent::CastsFrom(_)
        | TriggerEvent::Reflexive
        | TriggerEvent::Exploits
        | TriggerEvent::Takes(_)
        | TriggerEvent::Miracle
        | TriggerEvent::Room(_) => Vec::new(),
        TriggerEvent::Chapter { first, .. } => vec![Recipe::Chapter(first)],
        TriggerEvent::ClassLevel(level) => vec![Recipe::ClassLevel(level)],
        TriggerEvent::State(condition) => vec![match *condition {
            Condition::Compare(Amount::Counters(Objects::This, kind), _, Amount::Fixed(0)) => {
                Recipe::RemoveLastCounter(kind)
            }
            Condition::Compare(
                Amount::Count(Objects::All {
                    zone: Zone::Battlefield,
                    filter,
                }),
                _,
                Amount::Fixed(0),
            ) => Recipe::WithoutPermanent(*filter),
            _ => Recipe::ObserveState,
        }],
    }
}

/// A graveyard arrival can follow a permanent dying, a discard, or a batch of cards milled.
fn graveyard(event: Trigger, from: Option<Zone>, filter: Filter) -> Vec<Recipe> {
    match from {
        None | Some(Zone::Battlefield) if matches!(event.subject, Subject::This) => {
            vec![Recipe::RemoveSource, Recipe::Destroy(P1)]
        }
        None if event.batched => {
            let mut recipes = on(event, |player| Recipe::Discard(player, filter));
            recipes.extend(on(event, |player| Recipe::MillBatch(player, filter)));
            recipes
        }
        Some(Zone::Library) if event.batched => {
            on(event, |player| Recipe::MillBatch(player, filter))
        }
        None | Some(Zone::Hand) => on(event, |player| Recipe::Discard(player, filter)),
        Some(_) => Vec::new(),
    }
}

/// Exhaustive for the same reason as `trigger`. There is no event for `Replaced::None`.
fn replacement(event: Replaced) -> Vec<Recipe> {
    match event {
        // No card replaces its own discard until madness is built.
        Replaced::None | Replaced::Discarded => vec![],
        Replaced::BeginTurn => vec![Recipe::BeginTurnWithTappedSource],
        Replaced::ThisEnters => vec![Recipe::PlaySource],
        Replaced::Draw(whose, _) | Replaced::DrawOfAny(whose) => {
            players(whose).iter().copied().map(Recipe::Draw).collect()
        }
        Replaced::PutInto(filter, zone) => match zone {
            Zone::Graveyard => vec![
                Recipe::Destroy(P0),
                Recipe::Discard(P0, *filter),
                Recipe::Discard(P1, *filter),
            ],
            Zone::Library => vec![Recipe::GainLife(P0), Recipe::GainLife(P1)],
            Zone::Hand => vec![Recipe::RemoveSource, Recipe::Draw(P0)],
            Zone::Battlefield => vec![Recipe::Cast(P0, *filter, zone, 1), Recipe::ReturnCreature],
            Zone::Exile => vec![Recipe::ExileCreature],
            Zone::Stack => vec![Recipe::Cast(P0, *filter, zone, 1)],
            Zone::Nowhere | Zone::Merged | Zone::Command => vec![],
        },
        Replaced::Enters { not_cast: true, .. } => vec![Recipe::ReturnCreature],
        Replaced::Enters {
            objects,
            not_cast: false,
        } => vec![
            Recipe::Cast(P0, *objects, Zone::Battlefield, 1),
            Recipe::PlayLand(P0, *objects),
            Recipe::ReturnCreature,
        ],
        Replaced::Damage => vec![
            Recipe::DamagePlayer,
            Recipe::DamageCreature,
            Recipe::Attack(P0),
            Recipe::Attack(P1),
        ],
        // Damage to a player: a burn spell, or an attack by either side.
        Replaced::DamageTo(_) => vec![Recipe::DamagePlayer, Recipe::Attack(P0), Recipe::Attack(P1)],
        Replaced::Tokens { .. } => vec![Recipe::CreateTokens(P0), Recipe::CreateTokens(P1)],
        // A planeswalker entering puts its loyalty counters on it by an effect.
        Replaced::Counters { .. } => vec![Recipe::CastPlaneswalker],
    }
}

fn recipes(def: &'static CardDef, place: Place) -> Vec<Recipe> {
    let (face, zone) = match place {
        Place::Battlefield(face) => (def.face(face), Zone::Battlefield),
        Place::Hand => (def.front(), Zone::Hand),
        Place::Graveyard => (def.front(), Zone::Graveyard),
        Place::Exile => (def.front(), Zone::Exile),
        Place::Mana(..) => return vec![],
    };
    let mut recipes = Vec::new();
    if place == Place::Hand {
        named_cost_recipes(face.abilities, &mut recipes);
    }
    for (index, ability) in face.abilities.iter().enumerate() {
        recipes.extend(attacker_target_recipes(place, ability, index));
        if place == Place::Hand
            && ability
                .product()
                .iter()
                .any(|term| term.kinds == Kinds::ColorsOfExiledWithThis)
        {
            recipes.push(Recipe::PayWithLinkedMana);
        }
        if let Designation::LevelUp(level) = ability.designation()
            && matches!(place, Place::Battlefield(_))
        {
            recipes.push(Recipe::ClassLevel(level));
        }
        if let Some(triggered) = ability.trigger()
            && (ability.zones().contains(zone) && !triggered.delayed
                || place == Place::Hand
                    && (triggered.event == TriggerEvent::Mutates
                        || matches!(triggered.event, TriggerEvent::Dies | TriggerEvent::Leaves)))
        {
            recipes.extend(trigger(*triggered));
        }
        if let Some(replaced) = ability.replacement() {
            let works_here = if matches!(replaced.rewrite, Rewrite::Dredge(_)) {
                zone == Zone::Graveyard
            } else {
                ability.zones().contains(zone)
            };
            if works_here {
                recipes.extend(replacement(replaced.replaces));
                if ability.condition().is_some()
                    && let Replaced::Draw(whose, _) = replaced.replaces
                {
                    recipes.extend(
                        players(whose)
                            .iter()
                            .copied()
                            .map(Recipe::DrawFromShortLibrary),
                    );
                }
                if let (Some(condition), Replaced::Draw(whose, _) | Replaced::DrawOfAny(whose)) =
                    (ability.condition(), replaced.replaces)
                    && let Some(count) = small_hand(condition)
                {
                    recipes.extend(
                        players(whose)
                            .iter()
                            .copied()
                            .map(|player| Recipe::DrawWithSmallHand(player, count)),
                    );
                }
            }
        }
        conditional_dig_recipes(ability, place, &mut recipes);
        if let Some(recipe) = casting_permission(ability, place, face.abilities) {
            recipes.push(recipe);
        }
        if !ability.zones().contains(zone) {
            continue;
        }
        if matches!(place, Place::Battlefield(_)) && ability.kind() == AbilityKind::Activated {
            let index = u8::try_from(index).expect("a face has fewer than 256 abilities");
            recipes.extend(ability.targets().iter().filter_map(|target| {
                (target.kind == TargetKind::GraveyardCard)
                    .then_some(Recipe::ActivateWithGraveyardTarget(index, target.filter))
            }));
        }
        if let Some(ManaChange::ReplaceIfAtLeast {
            tapped, min_amount, ..
        }) = ability.changes_mana()
            && matches!(place, Place::Battlefield(_))
        {
            recipes.push(Recipe::TapLandForMana(*tapped, *min_amount));
        }
        rule_and_layer_recipes(ability, place, &mut recipes);
    }
    let mut unique = Vec::new();
    for recipe in recipes {
        if !unique.contains(&recipe) {
            unique.push(recipe);
        }
    }
    unique
}

fn conditional_dig_recipes(ability: &Ability, place: Place, recipes: &mut Vec<Recipe>) {
    if place == Place::Hand
        && ability.kind() == AbilityKind::Spell
        && let Behavior::Data(effect) = ability.body()
    {
        let extra_digs = RefCell::new(recipes);
        effect.any(&|instruction| {
            if let Effect::Dig {
                take: Taken::PutIf { condition, .. },
                ..
            } = *instruction
            {
                extra_digs
                    .borrow_mut()
                    .push(Recipe::DigWithGraveyard(condition));
            }
            false
        });
    }
}

/// Exercises a named cost after the spell enters and its controller chooses the name.
fn named_cost_recipes(abilities: &[Ability], recipes: &mut Vec<Recipe>) {
    if !abilities.iter().any(|ability| {
        ability.replacement().is_some_and(|replacement| {
            matches!(
                replacement.rewrite,
                Rewrite::Choose(ChosenKind::CardName, None)
            )
        })
    }) {
        return;
    }
    for rule in abilities.iter().filter_map(Ability::rule) {
        if let Governed::SpellCosts {
            spells: Filter::HasChosenName,
            change,
        } = rule.what
        {
            let extra = match change {
                SpellCost::More(n) | SpellCost::AtLeast(n) => n,
                SpellCost::Less(_) | SpellCost::LessBy(_) | SpellCost::MoreBy(_) => 0,
            };
            for &player in players(rule.players) {
                for named in [true, false] {
                    recipes.push(Recipe::CastAfterNaming {
                        player,
                        extra,
                        named,
                    });
                }
            }
        }
    }
}

fn rule_and_layer_recipes(ability: &Ability, place: Place, recipes: &mut Vec<Recipe>) {
    if let Some(rule) = ability.rule() {
        match rule.what {
            // Blocking rules need an attacker. A rule allowing multiple blocks is
            // checked after the first block, even with no other attacker to block.
            Governed::Block(_) | Governed::BlockAnyNumber(_) | Governed::BlocksOnly { .. } => {
                recipes.push(Recipe::Attack(P1));
            }
            Governed::Attack {
                unless_defender_controls: Some(filter),
                ..
            } => {
                recipes.push(Recipe::AttackWithout(filter));
            }
            Governed::Attack { .. } | Governed::BlockedByAtLeast { .. } => {
                recipes.push(Recipe::Attack(P0));
            }
            Governed::UntapInUntapStep(_) => recipes.push(Recipe::BeginTurnWithTappedSource),
            Governed::CastSpells(_)
                if matches!(place, Place::Battlefield(_)) && rule.limits_cast_mana_value() =>
            {
                recipes.push(Recipe::CastWithManaValueLimit);
            }
            _ => {}
        }
    }
    if let Some(layer) = ability.layer() {
        recipes.extend(graveyard_grants(layer.modifications));
        match layer.condition {
            Some(Condition::Compare(Amount::Life(whose), _, Amount::Fixed(n))) => {
                recipes.extend(
                    players(whose)
                        .iter()
                        .copied()
                        .map(|p| Recipe::LoseLife(p, n)),
                );
            }
            Some(Condition::Compare(
                Amount::Count(Objects::InZoneOf {
                    zone: Zone::Hand,
                    players: Players::You,
                    filter: Filter::Any,
                }),
                Comparison::Equal,
                Amount::Fixed(0),
            )) if matches!(place, Place::Battlefield(_)) => {
                recipes.push(Recipe::EmptyHand);
            }
            _ => {}
        }
    }
    if matches!(place, Place::Battlefield(_)) {
        recipes.extend(
            ability
                .condition()
                .into_iter()
                .chain(ability.layer().and_then(|layer| layer.condition.as_ref()))
                .filter_map(graveyard_recipe),
        );
    }
}

fn small_hand(condition: &Condition) -> Option<u8> {
    let Condition::Compare(
        Amount::Count(Objects::InZoneOf {
            zone: Zone::Hand,
            players: Players::You,
            filter: Filter::Any,
        }),
        comparison,
        Amount::Fixed(count),
    ) = *condition
    else {
        return None;
    };
    match comparison {
        Comparison::AtMost => Some(count),
        Comparison::LessThan => count.checked_sub(1),
        _ => None,
    }
}

/// Try a spell or activated ability that targets an attacker during each player's combat.
/// For a prevention shield, observe the game after combat damage has been dealt.
fn attacker_target_recipes(
    place: Place,
    ability: &Ability,
    index: usize,
) -> impl Iterator<Item = Recipe> {
    let action = match (place, ability.kind()) {
        (Place::Hand, AbilityKind::Spell) => Some(CombatAction::Cast),
        (Place::Battlefield(_), AbilityKind::Activated)
            if ability.zones().contains(Zone::Battlefield) =>
        {
            u8::try_from(index).ok().map(CombatAction::Activate)
        }
        _ => None,
    };
    let through_damage = matches!(ability.body(), Behavior::Data(effect) if effect.any(
        &|instruction| matches!(instruction, Effect::PreventDamage { .. })
    ));
    action
        .filter(|_| {
            ability.targets().iter().any(|target| {
                let mut attacking = false;
                target.filter.walk(&mut |node| {
                    attacking |= matches!(node, Node::Filter(Filter::Attacking));
                });
                attacking
            })
        })
        .into_iter()
        .flat_map(move |action| {
            Seat::BOTH.map(|attacker| Recipe::TargetAttacker {
                attacker,
                action,
                through_damage,
            })
        })
}

/// Permissions are created by playing the granting ability. An object set up in a zone
/// without that action has no permission to cast it from there.
fn casting_permission(ability: &Ability, place: Place, abilities: &[Ability]) -> Option<Recipe> {
    let Behavior::Data(effect) = ability.body() else {
        return None;
    };
    if !effect.any(&|e| matches!(e, Effect::GainFlashback(_) | Effect::PermitCast { .. })) {
        return None;
    }
    let exiles = effect.any(&|e| {
        matches!(
            e,
            Effect::Exile(_) | Effect::ExileLinked(_) | Effect::ExileUntilThisLeaves(_)
        )
    });
    let targets_graveyard = ability
        .targets()
        .iter()
        .any(|t| t.kind == TargetKind::GraveyardCard);
    match place {
        Place::Hand if exiles => Some(Recipe::PermitFromExile),
        Place::Hand
            if targets_graveyard
                && matches!(ability.kind(), AbilityKind::Spell | AbilityKind::Triggered) =>
        {
            Some(Recipe::PermitFromGraveyard(None))
        }
        Place::Battlefield(_) if targets_graveyard && ability.kind() == AbilityKind::Activated => {
            let index = abilities.iter().position(|a| std::ptr::eq(a, ability))?;
            Some(Recipe::PermitFromGraveyard(Some(u8::try_from(index).ok()?)))
        }
        _ => None,
    }
}

pub(super) fn openings(def: &'static CardDef) -> Vec<Opening> {
    Place::of(def)
        .into_iter()
        .flat_map(|place| {
            recipes(def, place)
                .into_iter()
                .filter_map(move |recipe| open_recipe(def, place, recipe))
                .chain(designation::openings(def, place))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_has_a_recipe() {
        let events = [
            TriggerEvent::Enters,
            TriggerEvent::Dies,
            TriggerEvent::Leaves,
            TriggerEvent::Attacks,
            TriggerEvent::Blocks,
            TriggerEvent::PlayerAttacks,
            Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER.event,
            Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER.event,
            TriggerEvent::Step(TurnStep::Upkeep),
            TriggerEvent::MainPhase,
            TriggerEvent::CreatesTokens,
            TriggerEvent::Casts,
            TriggerEvent::Discards,
            Trigger::draws(Players::EachPlayer).event,
            TriggerEvent::BecomesTarget,
            TriggerEvent::Mutates,
            TriggerEvent::State(&Condition::Did),
            TriggerEvent::Chapter { first: 1, last: 1 },
            TriggerEvent::ClassLevel(2),
        ];
        for event in events {
            for subject in [Subject::This, Subject::A(Filter::Any)] {
                assert!(
                    !trigger(Trigger::of(event, subject)).is_empty(),
                    "{event:?}"
                );
            }
        }
        let events = [
            Replaced::ThisEnters,
            Replaced::Draw(Players::You, vellum_card::Draws::Each),
            Replaced::PutInto(&Filter::Any, Zone::Graveyard),
            Replaced::Enters {
                objects: &Filter::Any,
                not_cast: false,
            },
            Replaced::Enters {
                objects: &Filter::Any,
                not_cast: true,
            },
            Replaced::BeginTurn,
            Replaced::Damage,
            Replaced::DamageTo(Players::You),
            Replaced::Tokens {
                players: Players::You,
            },
            Replaced::Counters {
                objects: &Filter::Any,
                kind: None,
                only_effects: true,
            },
        ];
        for event in events {
            assert!(!replacement(event).is_empty(), "{event:?}");
        }
        assert!(replacement(Replaced::None).is_empty());
    }
}
