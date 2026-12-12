//! The neighbouring values of a single effect instruction, with its children left alone.

use vellum_card::{Condition, Effect, Regeneration};

use super::super::continuous::rules;
use super::super::operands::{
    amounts, chooser, objects, objects_of, player_count, players, preparation, zones,
};
use super::super::{Kind, LINKED, Neighbours, leak, leak_slice};

mod battlefield;
mod casting;
mod counters;
mod damage;
mod faces;
mod flow;
mod keyword;
mod modify;
mod phases;
mod sacrifice;
mod search;
mod tokens;
mod turn;

/// The neighbours of the node `effect` itself, its children unchanged.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per entry of the vocabulary that has fields to change"
)]
pub(super) fn local(effect: &'static Effect) -> Vec<(Kind, String, Effect)> {
    let mut out: Vec<(Kind, String, Effect)> = Vec::new();
    let mut add = |kind, name: String, changed: Effect| out.push((kind, name, changed));
    match *effect {
        Effect::Keyword(effect) => keyword::keyword(*effect, &mut add),
        Effect::Subgame => add(Kind::SequenceStep, "skip".to_owned(), Effect::NOTHING),
        Effect::Sequence(effects) => {
            for i in 0..effects.len() {
                let mut steps = effects.to_vec();
                steps.remove(i);
                add(
                    Kind::SequenceStep,
                    format!("drop step {i}"),
                    Effect::Sequence(leak_slice(steps)),
                );
            }
        }
        Effect::If {
            condition,
            then,
            otherwise,
        } => {
            let negated = match condition {
                Condition::Not(inner) => *inner,
                _ => Condition::Not(leak(condition)),
            };
            add(
                Kind::EffectCondition,
                "condition negated".to_owned(),
                Effect::If {
                    condition: negated,
                    then,
                    otherwise,
                },
            );
        }
        Effect::Reflexive {
            condition,
            ability,
            carrying,
        } => flow::reflexive(condition, ability, carrying, &mut add),
        Effect::May { player, effect } => flow::may(player, effect, &mut add),
        Effect::Unless { effect, .. } => {
            add(Kind::Unless, "without the unless".to_owned(), *effect);
        }
        Effect::Repeat { player, body, stop } => flow::repeat(player, body, stop, &mut add),
        Effect::RollDie(vellum_card::Roll {
            player,
            sides,
            results,
        }) => flow::roll_die(player, sides, results, &mut add),
        Effect::ForEachPlayer { players, effect } => flow::for_each_player(players, effect, &mut add),
        Effect::ForEachObject { objects, effect } => flow::for_each_object(objects, effect, &mut add),
        Effect::Choose {
            player,
            among,
            prompt,
            optional,
            hidden,
        } => {
            // A hidden pick is optional (`Malformed::Chosen`), so it is not made required.
            if !hidden {
                let name = if optional { "required" } else { "optional" };
                add(
                    Kind::ChoiceOptional,
                    name.to_owned(),
                    Effect::Choose {
                        player,
                        among,
                        prompt,
                        optional: !optional,
                        hidden,
                    },
                );
            }
            if optional {
                let name = if hidden { "revealed" } else { "hidden" };
                add(
                    Kind::ChoiceVisibility,
                    name.to_owned(),
                    Effect::Choose {
                        player,
                        among,
                        prompt,
                        optional,
                        hidden: !hidden,
                    },
                );
            }
            for (name, among) in objects(among) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::Choose {
                        player,
                        among,
                        prompt,
                        optional,
                        hidden,
                    },
                );
            }
        }
        Effect::ChooseCards {
            player,
            among,
            count,
            prompt,
        } => {
            let build = |player, count| Effect::ChooseCards {
                player,
                among,
                count,
                prompt,
            };
            player_count(player, count, build, &mut add);
            for (name, among) in objects(among) {
                let changed = Effect::ChooseCards {
                    player,
                    among,
                    count,
                    prompt,
                };
                add(Kind::EffectObjects, name, changed);
            }
        }
        Effect::SacrificeChosen { .. } | Effect::KeepByTypeSacrificeRest { .. } => {
            sacrifice::neighbours(*effect, &mut add);
        }
        Effect::ChooseAtRandom(among) => {
            for (name, among) in objects(among) {
                add(Kind::EffectObjects, name, Effect::ChooseAtRandom(among));
            }
        }
        Effect::LookAt { player, cards } => {
            for (name, player) in chooser(player) {
                add(Kind::EffectPlayers, name, Effect::LookAt { player, cards });
            }
        }
        Effect::ChooseValue { player, .. } => {
            for (name, who) in chooser(player) {
                let mut changed = *effect;
                if let Effect::ChooseValue { player, .. } = &mut changed {
                    *player = who;
                }
                add(Kind::EffectPlayers, name, changed);
            }
        }
        Effect::CounterInto { spells, zone } => {
            for (name, zone) in zones(zone) {
                add(
                    Kind::Destination,
                    name,
                    Effect::CounterInto { spells, zone },
                );
            }
        }
        Effect::Destroy {
            objects: which,
            regeneration,
        } => {
            let other = match regeneration {
                Regeneration::Allowed => Regeneration::Forbidden,
                Regeneration::Forbidden => Regeneration::Allowed,
            };
            add(
                Kind::Regeneration,
                format!("Regeneration::{other:?}"),
                Effect::Destroy {
                    objects: which,
                    regeneration: other,
                },
            );
            for (name, which) in objects(which) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::Destroy {
                        objects: which,
                        regeneration,
                    },
                );
            }
        }
        Effect::Counter(o) => objects_of(o, Effect::Counter, &mut add),
        Effect::Regenerate(o) => objects_of(o, Effect::Regenerate, &mut add),
        Effect::Tap(o) => objects_of(o, Effect::Tap, &mut add),
        Effect::Untap(o) => objects_of(o, Effect::Untap, &mut add),
        Effect::SkipNextUntap(o) => objects_of(o, Effect::SkipNextUntap, &mut add),
        Effect::Unattach(o) => objects_of(o, Effect::Unattach, &mut add),
        Effect::PhaseOut(o) => objects_of(o, Effect::PhaseOut, &mut add),
        Effect::Goad(o) => objects_of(o, Effect::Goad, &mut add),
        Effect::SetPrepared { objects, prepared } => preparation(objects, prepared, &mut add),
        Effect::Exile(o) => objects_of(o, Effect::Exile, &mut add),
        Effect::DiscardCards(o) => objects_of(o, Effect::DiscardCards, &mut add),
        Effect::ExileUntilThisLeaves(o) => objects_of(o, Effect::ExileUntilThisLeaves, &mut add),
        Effect::Sacrifice(o) => objects_of(o, Effect::Sacrifice, &mut add),
        Effect::ReturnToHand(o) => objects_of(o, Effect::ReturnToHand, &mut add),
        Effect::PutIntoGraveyard(o) => objects_of(o, Effect::PutIntoGraveyard, &mut add),
        Effect::ReturnToBattlefield(o) => objects_of(o, Effect::ReturnToBattlefield, &mut add),
        Effect::ReturnTransformed {
            cards,
            under: Some(controller),
        } => {
            faces::return_under(cards, controller, &mut add);
        }
        Effect::PutOntoBattlefield(onto) => battlefield::put_onto(onto, &mut add),
        Effect::GainFlashback(o) => objects_of(o, Effect::GainFlashback, &mut add),
        Effect::PutIntoLibrary {
            objects: which,
            position,
        } => {
            for (name, which) in objects(which) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::PutIntoLibrary {
                        objects: which,
                        position,
                    },
                );
            }
        }
        Effect::PutBack { player, count } => {
            player_count(
                player,
                count,
                |player, count| Effect::PutBack { player, count },
                &mut add,
            );
        }
        Effect::PutAnyOnBottom { player } => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::PutAnyOnBottom { player });
            }
        }
        Effect::Shuffle { player } => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::Shuffle { player });
            }
        }
        Effect::ShuffleInto { player, cards } => {
            for (name, player) in players(player) {
                let shuffled = Effect::ShuffleInto { player, cards };
                add(Kind::EffectPlayers, name, shuffled);
            }
        }
        Effect::Dig {
            player,
            look,
            take,
            top,
            top_optional,
            rest,
        } => {
            player_count(
                player,
                look,
                |player, look| Effect::Dig {
                    player,
                    look,
                    take,
                    top,
                    top_optional,
                    rest,
                },
                &mut add,
            );
        }
        Effect::Fateseal {
            player,
            library,
            count,
        } => {
            player_count(
                library,
                count,
                |library, count| Effect::Fateseal {
                    player,
                    library,
                    count,
                },
                &mut add,
            );
        }
        Effect::Wish { .. } | Effect::Search { .. } | Effect::SearchZones { .. } => {
            search::neighbours(*effect, &mut add);
        }
        Effect::Draw { player, count } => {
            player_count(
                player,
                count,
                |player, count| Effect::Draw { player, count },
                &mut add,
            );
        }
        Effect::DiscardUpTo { player, count } => {
            player_count(
                player,
                count,
                |player, count| Effect::DiscardUpTo { player, count },
                &mut add,
            );
        }
        Effect::DiscardAtRandom { player, count } => {
            player_count(
                player,
                count,
                |player, count| Effect::DiscardAtRandom { player, count },
                &mut add,
            );
        }
        Effect::Discard { player, count } => {
            player_count(
                player,
                count,
                |player, count| Effect::Discard { player, count },
                &mut add,
            );
        }
        Effect::Mill { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Mill { player, count },
            &mut add,
        ),
        Effect::Scry { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Scry { player, count },
            &mut add,
        ),
        Effect::Surveil { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Surveil { player, count },
            &mut add,
        ),
        Effect::Amass {
            player,
            army,
            count,
        } => player_count(
            player,
            count,
            |player, count| Effect::Amass {
                player,
                army,
                count,
            },
            &mut add,
        ),
        Effect::Earthbend { target, count } => {
            for (name, count) in amounts(count) {
                add(Kind::Amount, name, Effect::Earthbend { target, count });
            }
        }
        Effect::Manifest(m) => {
            // Manifest and cloak differ by ward {2} on the face-down permanent.
            let way = match m.way {
                vellum_card::FaceDownWay::Manifest => vellum_card::FaceDownWay::Cloak,
                vellum_card::FaceDownWay::Cloak => vellum_card::FaceDownWay::Manifest,
            };
            add(
                Kind::Keyword,
                format!("{way:?}"),
                Effect::Manifest(vellum_card::Manifest { way, ..m }),
            );
            for (name, player) in players(m.player) {
                add(
                    Kind::EffectPlayers,
                    name,
                    Effect::Manifest(vellum_card::Manifest { player, ..m }),
                );
            }
        }
        Effect::ManifestDread(player) => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::ManifestDread(player));
            }
        }
        Effect::DealDamage { to, amount } => damage::dealing(to, amount, &mut add),
        Effect::PreventDamage {
            to,
            prevention,
            from,
            side,
            combat_only,
        } => damage::preventing(to, prevention, from, side, combat_only, &mut add),
        Effect::GainLife { player, amount } => {
            player_count(
                player,
                amount,
                |player, amount| Effect::GainLife { player, amount },
                &mut add,
            );
        }
        Effect::LoseLife { player, amount } => {
            player_count(
                player,
                amount,
                |player, amount| Effect::LoseLife { player, amount },
                &mut add,
            );
        }
        Effect::CreateTokens { .. }
        | Effect::CreateTappedTokens { .. }
        | Effect::CreateAttackingTokens { .. }
        | Effect::CreateSizedTokens(_) => tokens::neighbours(*effect, &mut add),
        Effect::CreateCopies {
            player,
            of,
            count,
            except,
        } => {
            for (name, count) in amounts(count) {
                add(
                    Kind::Amount,
                    name,
                    Effect::CreateCopies {
                        player,
                        of,
                        count,
                        except,
                    },
                );
            }
        }
        Effect::CopySpell {
            spells,
            count,
            except,
            new_targets,
        } => {
            let copy = |count, except, new_targets| Effect::CopySpell {
                spells,
                count,
                except,
                new_targets,
            };
            for (name, count) in amounts(count) {
                add(Kind::Amount, name, copy(count, except, new_targets));
            }
            add(
                Kind::CopyTargets,
                format!("new_targets {}", !new_targets),
                copy(count, except, !new_targets),
            );
            if except.is_some() {
                add(
                    Kind::CopyException,
                    "except None".to_owned(),
                    copy(count, None, new_targets),
                );
            }
        }
        Effect::AddPlayerCounters { .. }
        | Effect::MayPayCounters { .. }
        | Effect::MayPayAnyCounters { .. }
        | Effect::MayPay { .. } => {
            counters::player_counters(*effect, &mut add);
        }
        Effect::AddCounters {
            objects: which,
            kind,
            count,
        } => {
            for (name, which) in objects(which) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::AddCounters {
                        objects: which,
                        kind,
                        count,
                    },
                );
            }
            for (name, count) in amounts(count) {
                add(
                    Kind::Amount,
                    name,
                    Effect::AddCounters {
                        objects: which,
                        kind,
                        count,
                    },
                );
            }
        }
        Effect::RemoveCounters {
            objects: which,
            kind,
            count,
        } => {
            for (name, which) in objects(which) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::RemoveCounters {
                        objects: which,
                        kind,
                        count,
                    },
                );
            }
            for (name, count) in amounts(count) {
                add(
                    Kind::Amount,
                    name,
                    Effect::RemoveCounters {
                        objects: which,
                        kind,
                        count,
                    },
                );
            }
        }
        Effect::AddManaOfKind {
            player,
            kind,
            amount,
        } => {
            for (name, amount) in amounts(amount) {
                add(
                    Kind::Amount,
                    name,
                    Effect::AddManaOfKind {
                        player,
                        kind,
                        amount,
                    },
                );
            }
        }
        Effect::AddManaOfOneColor { player, amount } => {
            for (name, amount) in amounts(amount) {
                let changed = Effect::AddManaOfOneColor { player, amount };
                add(Kind::Amount, name, changed);
            }
        }
        Effect::AddManaInAnyCombination { player, amount } => {
            for (name, amount) in amounts(amount) {
                let changed = Effect::AddManaInAnyCombination { player, amount };
                add(Kind::Amount, name, changed);
            }
        }
        Effect::Modify { .. } => modify::modify(effect, &mut add),
        Effect::ChangeText { .. } => modify::change_text(effect, &mut add),
        Effect::ExchangeControl(first, second) => {
            for (name, first) in objects(first) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::ExchangeControl(first, second),
                );
            }
            for (name, second) in objects(second) {
                add(
                    Kind::EffectObjects,
                    format!("second: {name}"),
                    Effect::ExchangeControl(first, second),
                );
            }
        }
        Effect::Fight(first, second) => {
            for (name, first) in objects(first) {
                add(Kind::EffectObjects, name, Effect::Fight(first, second));
            }
            for (name, second) in objects(second) {
                let second_name = format!("second: {name}");
                add(Kind::EffectObjects, second_name, Effect::Fight(first, second));
            }
        }
        Effect::BecomeCopy {
            objects: which,
            of,
            except,
        } => {
            let copy = |objects, of| Effect::BecomeCopy {
                objects,
                of,
                except,
            };
            for (name, which) in objects(which) {
                add(Kind::EffectObjects, name, copy(which, of));
            }
            for (name, of) in objects(of) {
                add(Kind::EffectObjects, format!("of: {name}"), copy(which, of));
            }
        }
        Effect::Attach { objects: which, to } => {
            for (name, which) in objects(which) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::Attach { objects: which, to },
                );
            }
            for (name, to) in objects(to) {
                add(
                    Kind::EffectObjects,
                    format!("to: {name}"),
                    Effect::Attach { objects: which, to },
                );
            }
        }
        Effect::PermitCast {
            player,
            cards,
            duration,
            terms,
        } => {
            for (name, cards) in objects(cards) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::PermitCast {
                        player,
                        cards,
                        duration,
                        terms,
                    },
                );
            }
        }
        Effect::MayCast { .. } => casting::may_cast(effect, &mut add),
        Effect::UntapUpTo {
            player,
            count,
            permanents,
        } => {
            for (name, count) in amounts(count) {
                add(
                    Kind::Amount,
                    name,
                    Effect::UntapUpTo {
                        player,
                        count,
                        permanents,
                    },
                );
            }
            for (name, permanents) in objects(permanents) {
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::UntapUpTo {
                        player,
                        count,
                        permanents,
                    },
                );
            }
        }
        Effect::Delay {
            ability,
            carrying,
            object,
        } => {
            // A delay that carries no number has none to change.
            for (name, carrying) in carrying.map(amounts).unwrap_or_default() {
                add(
                    Kind::Amount,
                    name,
                    Effect::Delay {
                        ability,
                        carrying: Some(carrying),
                        object,
                    },
                );
            }
            for (name, which) in object.map(objects).unwrap_or_default() {
                let object = Some(which);
                add(
                    Kind::EffectObjects,
                    name,
                    Effect::Delay {
                        ability,
                        carrying,
                        object,
                    },
                );
            }
        }
        Effect::WinGame(player) => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::WinGame(player));
            }
        }
        Effect::LoseGame(player) => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::LoseGame(player));
            }
        }
        Effect::TakeDesignation {
            player,
            designation,
        } => {
            for (name, player) in players(player) {
                add(
                    Kind::EffectPlayers,
                    name,
                    Effect::TakeDesignation {
                        player,
                        designation,
                    },
                );
            }
        }
        Effect::Venture { player } | Effect::VentureIntoUndercity { player } => {
            turn::venture(player, *effect, &mut add);
        }
        Effect::RingTempts(player) => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::RingTempts(player));
            }
        }
        Effect::ControlPlayer(player) => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::ControlPlayer(player));
            }
        }
        Effect::AdditionalStep(_) | Effect::RestartGame { .. } | Effect::EndTurn => {
            add(Kind::SequenceStep, turn::omission(effect), Effect::NOTHING);
        }
        Effect::AdditionalPhases { after, phases } => phases::neighbours(after, phases, &mut add),
        Effect::ExtraTurn(player, ability) => turn::extra_turn(player, ability, &mut add),
        Effect::ItBecomes(time) => turn::other_time(time, &mut add),
        Effect::ChangeSpeed { player, by } => {
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, Effect::ChangeSpeed { player, by });
            }
        }
        Effect::ChangeRule { rule, duration } => {
            for (kind, name, rule) in rules(rule) {
                add(
                    kind,
                    name,
                    Effect::ChangeRule {
                        rule: leak(rule),
                        duration,
                    },
                );
            }
        }
        Effect::Transform(_) | Effect::Flip(_) | Effect::Meld(_) => faces::turned(effect, &mut add),
        // Cumulative upkeep's and ward's costs are the ability's, not the instruction's.
        Effect::CumulativeUpkeep
        | Effect::OnStack(_)
        | Effect::ExileLinked(_)
        | Effect::ExileUntil { .. }
        | Effect::RevealUntil { .. }
        | Effect::ReturnTransformed { under: None, .. }
        | Effect::Reveal(_)
        | Effect::Explore(_)
        | Effect::Mutate(_)
        | Effect::RemoveAllCounters(_)
        | Effect::DoubleCounters { .. }
        | Effect::Monstrosity(_)
        | Effect::Adapt(_)
        | Effect::FlipCoin(_)
        | Effect::MarkAbilityUsed
        | Effect::Proliferate
        | Effect::AddMana { .. }
        | Effect::AddProduct { .. }
        | Effect::ChangeMana { .. }
        | Effect::GetEmblem { .. }
        // Its ability's neighbours are that ability's own.
        | Effect::GrantTrigger { .. } => {}
    }
    out
}
