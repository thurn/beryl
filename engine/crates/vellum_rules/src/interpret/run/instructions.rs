//! The table of the instructions: [`Run::instruction`] names each entry's arm, which is in
//! its library function's module and named `instruction` (the crate's contract,
//! "Modules"). The instructions that hold others ([`Effect::Sequence`], [`Effect::If`] and
//! the like) carry those out through [`Run::carry_out`].
//!
//! An instruction acts on every object it names at once where the engine has a primitive
//! that does, and otherwise on each permanent in the order they entered the battlefield, an
//! order the game can see (slots are none: the deal puts cards in them at random). Either
//! way the events of such an instruction are kept as one group ([`at_once`]).
//!
//! Implements: CR 608.2f

use vellum_card::{Amount, Effect};

use crate::actions::{
    amass, attach, coins, counter, destroy, dice, discard, earthbend, exile, explore, fateseal,
    manifest_dread, meld, mill, regenerate, sacrifice, scry, search, shuffle, surveil, tap,
    transform,
};
use crate::card::Stop;
use crate::casting::{payment, start};
use crate::fixed::Full;
use crate::game::{designations, ending, life, restart, subgame};
use crate::interpret::run::Run;
use crate::interpret::scene::Outcome;
use crate::interpret::{choose, fight, may, named, repeat};
use crate::keywords::flashback;
use crate::layout::Layout;
use crate::objects::{copy, linked, one_shot};
use crate::stack::delayed_triggers::{self, reflexive};
use crate::zones::{self, counters, drawing, emblems, library, proliferate, tokens};
use crate::{combat::damage, continuous, mana};

impl<L: Layout> Run<'_, '_, L> {
    /// Carries out one instruction: the table of the entries, each naming its arm. The
    /// outcome is what the instruction after reads. An instruction that holds others comes
    /// to the outcome of the last one it carried out, which [`Run::carry_out`] has kept.
    #[inline]
    #[allow(clippy::too_many_lines)] // A line or five per entry.
    pub(super) fn instruction(&mut self, effect: &'static Effect) -> Result<Outcome<L>, Stop> {
        Ok(match *effect {
            Effect::Sequence(effects) => {
                for effect in effects {
                    self.carry_out(effect)?;
                }
                self.registers.outcome
            }
            // See CR 608.2h: "the answer is determined only once, when the effect is applied."
            Effect::If {
                condition,
                then,
                otherwise,
            } => {
                let branch = if self.scene().try_holds(&condition)? {
                    Some(then)
                } else {
                    otherwise
                };
                self.carry_out_or_nothing(branch)?;
                self.registers.outcome
            }
            // See CR 608.2d: "If an effect of a spell or ability offers any choices ..., the
            // player announces these while applying the effect."
            Effect::May { player, effect } => {
                if let Effect::Discard {
                    player: discarder,
                    count: Amount::Fixed(1),
                } = *effect
                    && let Some(chooser) = self.one(player)
                    && self.in_turn_order(discarder).eq([chooser])
                {
                    crate::coverage::hit(effect);
                    discard::optional_one(self, chooser)?
                } else if let Effect::SacrificeChosen {
                    player: sacrificer,
                    filter,
                    count: Amount::Fixed(1),
                    distinct_types,
                    other,
                } = *effect
                    && distinct_types.is_empty()
                    && let Some(chooser) = self.one(player)
                    && self.in_turn_order(sacrificer).eq([chooser])
                {
                    crate::coverage::hit(effect);
                    sacrifice::optional_one(self, chooser, filter, other)?
                } else if let Effect::AddManaOfOneColor {
                    player: recipient,
                    amount,
                } = *effect
                    && let Some(chooser) = self.one(player)
                    && self.in_turn_order(recipient).eq([chooser])
                {
                    crate::coverage::hit(effect);
                    mana::add_of_one_color_instruction(self, recipient, amount, true)?
                } else {
                    may::instruction(self, player, effect)?;
                    self.registers.outcome
                }
            }
            Effect::Unless {
                effect,
                player,
                cost,
            } => {
                payment::unless_instruction(self, effect, player, cost)?;
                self.registers.outcome
            }
            Effect::CumulativeUpkeep => {
                crate::keywords::cumulative_upkeep::instruction(self)?;
                self.registers.outcome
            }
            Effect::OnStack(vellum_card::StackEffect::Ward) => {
                crate::keywords::ward::instruction(self)?;
                self.registers.outcome
            }
            Effect::OnStack(vellum_card::StackEffect::ChangeTargets { of, how }) => {
                crate::stack::retarget::instruction(self, of, how)?;
                self.registers.outcome
            }
            Effect::ForEachPlayer { players, effect } => {
                self.for_each_player(players, effect)?;
                self.registers.outcome
            }
            Effect::ForEachObject { objects, effect } => {
                self.for_each_object(objects, effect)?;
                self.registers.outcome
            }
            Effect::Repeat { player, body, stop } => {
                repeat::instruction(self, player, body, stop)?;
                self.registers.outcome
            }
            Effect::RestartGame { filter } => {
                restart::instruction(self, filter)?;
                self.registers.outcome
            }
            Effect::EndTurn => {
                let (game, resolving) = self.resolving();
                crate::turn::end_the_turn(game, resolving)?;
                return Err(Stop::EndTurn);
            }
            Effect::Choose {
                player,
                among,
                prompt,
                optional,
                hidden,
            } => choose::instruction(self, player, among, prompt, (optional, hidden))?,
            Effect::ChooseCards {
                player,
                among,
                count,
                prompt,
            } => search::cards_instruction(self, player, among, count, prompt)?,
            Effect::ChooseAtRandom(among) => choose::at_random_instruction(self, among)?,
            Effect::LookAt { player, cards } => zones::look_at_instruction(self, player, cards),
            Effect::ChooseValue {
                player,
                kind,
                among,
            } => named::instruction(self, player, kind, among)?,
            Effect::Counter(objects) => counter::instruction(self, objects)?,
            Effect::CounterInto { spells, zone } => counter::into_instruction(self, spells, zone)?,
            Effect::CopySpell {
                spells,
                count,
                except,
                new_targets,
            } => copy::instruction(self, spells, count, except, new_targets)?,
            Effect::Destroy {
                objects,
                regeneration,
            } => destroy::instruction(self, objects, regeneration)?,
            Effect::Regenerate(objects) => regenerate::instruction(self, objects)?,
            Effect::Tap(objects) => crate::actions::tap::instruction(self, objects)?,
            Effect::Untap(objects) => tap::untap_instruction(self, objects)?,
            Effect::SkipNextUntap(objects) => tap::skip_next_untap_instruction(self, objects)?,
            Effect::Unattach(objects) => attach::unattach_instruction(self, objects),
            Effect::PhaseOut(objects) => crate::objects::phasing::instruction(self, objects)?,
            Effect::Goad(objects) => crate::actions::goad::instruction(self, objects)?,
            Effect::SetPrepared { objects, prepared } => {
                crate::objects::preparation::instruction(self, objects, prepared)?
            }
            Effect::PreventDamage {
                to,
                prevention,
                from,
                side,
                combat_only,
            } => damage::prevent_instruction(self, to, prevention, from, side, combat_only)?,
            Effect::Attach { objects, to } => attach::instruction(self, objects, to)?,
            Effect::Exile(objects) => exile::instruction(self, objects)?,
            Effect::ExileUntil {
                player,
                matching,
                when_found,
            } => exile::until_instruction(self, player, matching, when_found)?,
            Effect::ExileUntilThisLeaves(objects) => {
                one_shot::exile_until_this_leaves_instruction(self, objects)?
            }
            Effect::ExileLinked(cards) => linked::exile_instruction(self, cards)?,
            Effect::Sacrifice(objects) => sacrifice::instruction(self, objects)?,
            Effect::SacrificeChosen {
                player,
                filter,
                count,
                distinct_types,
                other,
            } => sacrifice::chosen_instruction(self, player, filter, count, distinct_types, other)?,
            Effect::KeepByTypeSacrificeRest {
                players,
                among,
                types,
            } => sacrifice::keep_by_type_instruction(self, players, among, types)?,
            Effect::ReturnToHand(objects) => zones::return_to_hand_instruction(self, objects)?,
            Effect::PutIntoGraveyard(objects) => {
                zones::put_into_graveyard_instruction(self, objects)?
            }
            Effect::ReturnToBattlefield(cards) => zones::return_instruction(self, cards)?,
            Effect::PutOntoBattlefield(onto) => zones::put_onto_instruction(self, onto)?,
            Effect::Reveal(cards) => crate::actions::reveal::instruction(self, cards)?,
            Effect::RevealUntil { player, filter } => {
                crate::actions::reveal::until_instruction(self, player, filter)
            }
            Effect::Transform(objects) => transform::instruction(self, objects)?,
            Effect::Meld(partner) => meld::instruction(self, partner)?,
            Effect::Flip(objects) => crate::actions::flip::instruction(self, objects)?,
            Effect::ReturnTransformed { cards, under } => {
                transform::return_instruction(self, cards, under)?
            }
            Effect::PutIntoLibrary { objects, position } => {
                library::put_instruction(self, objects, position)?
            }
            Effect::PutBack { player, count } => {
                library::put_back_instruction(self, player, count)?
            }
            Effect::PutAnyOnBottom { player } => {
                library::put_any_on_bottom_instruction(self, player)?
            }
            Effect::Shuffle { player } => shuffle::instruction(self, player)?,
            Effect::ShuffleInto { player, cards } => {
                shuffle::into_instruction(self, player, cards)?
            }
            Effect::Dig {
                player,
                look,
                take,
                top,
                top_optional,
                rest,
            } => library::dig_instruction(self, player, look, take, top, top_optional, rest)?,
            Effect::Fateseal {
                player,
                library,
                count,
            } => fateseal::instruction(self, player, library, count)?,
            Effect::Search {
                player,
                filter,
                count,
                found,
            } => search::instruction(self, player, filter, count, found)?,
            Effect::SearchZones {
                searcher,
                owner,
                zones,
                filter,
                count,
                found,
            } => search::zones_instruction(self, searcher, *owner, zones, filter, count, found)?,
            Effect::Wish { filter } => zones::outside::wish(self, filter)?,
            Effect::Draw { player, count } => drawing::instruction(self, player, count)?,
            Effect::Discard { player, count } => discard::instruction(self, player, count)?,
            Effect::DiscardCards(cards) => discard::named_instruction(self, cards)?,
            Effect::DiscardUpTo { player, count } => {
                discard::up_to_instruction(self, player, count)?
            }
            Effect::DiscardAtRandom { player, count } => {
                discard::at_random_instruction(self, player, count)?
            }
            Effect::Mill { player, count } => mill::instruction(self, player, count)?,
            Effect::Scry { player, count } => scry::instruction(self, player, count)?,
            Effect::Surveil { player, count } => surveil::instruction(self, player, count)?,
            Effect::Explore(objects) => explore::instruction(self, objects)?,
            Effect::Keyword(keyword) => crate::interpret::keyword::keyword(self, keyword)?,
            Effect::Mutate(objects) => crate::objects::mutate::instruction(self, objects)?,
            Effect::ManifestDread(players) => manifest_dread::instruction(self, players)?,
            Effect::Manifest(m) => crate::actions::manifest::instruction(self, m)?,
            Effect::Amass {
                player,
                army,
                count,
            } => amass::instruction(self, player, army, count)?,
            Effect::Earthbend { target, count } => earthbend::instruction(self, target, count)?,
            Effect::Subgame => subgame::instruction(self)?,
            Effect::FlipCoin(players) => coins::instruction(self, players)?,
            Effect::RollDie(vellum_card::Roll {
                player,
                sides,
                results,
            }) => dice::instruction(self, *player, sides, results)?,
            Effect::DealDamage { to, amount } => damage::instruction(self, to, amount)?,
            Effect::GainLife { player, amount } => life::gain_instruction(self, player, amount)?,
            Effect::LoseLife { player, amount } => life::lose_instruction(self, player, amount)?,
            Effect::CreateTokens {
                player,
                token,
                count,
            } => tokens::create_instruction(self, player, token, count)?,
            Effect::CreateTappedTokens {
                player,
                token,
                count,
            } => tokens::create_tapped_instruction(self, player, token, count)?,
            Effect::CreateSizedTokens(sized) => tokens::create_sized_instruction(self, sized)?,
            Effect::CreateAttackingTokens {
                player,
                token,
                count,
                attacking,
            } => tokens::create_attacking_instruction(self, player, token, count, attacking)?,
            Effect::CreateCopies {
                player,
                of,
                count,
                except,
            } => tokens::create_copies_instruction(self, player, of, count, except)?,
            Effect::BecomeCopy {
                objects,
                of,
                except,
            } => continuous::become_copy_instruction(self, objects, of, except)?,
            Effect::AddCounters {
                objects,
                kind,
                count,
            } => counters::add_instruction(self, objects, kind, count)?,
            Effect::AddPlayerCounters {
                player,
                kind,
                count,
            } => counters::add_player_instruction(self, player, kind, count)?,
            Effect::Proliferate => proliferate::instruction(self)?,
            Effect::MayPayCounters {
                player,
                kind,
                count,
            } => payment::may_pay_counters(self, player, kind, count)?,
            Effect::MayPayAnyCounters { player, kind } => {
                payment::may_pay_any_counters(self, player, kind)?
            }
            Effect::MayPay { player, cost } => payment::may_pay_instruction(self, player, cost)?,
            Effect::RemoveCounters {
                objects,
                kind,
                count,
            } => counters::remove_instruction(self, objects, kind, count)?,
            Effect::RemoveAllCounters(objects) => counters::remove_all_instruction(self, objects)?,
            Effect::DoubleCounters { objects, kind } => counters::double(self, objects, kind)?,
            Effect::Monstrosity(count) => crate::actions::monstrosity::instruction(self, count)?,
            Effect::Adapt(n) => crate::actions::adapt::instruction(self, n)?,
            Effect::MarkAbilityUsed => self.mark_ability_used()?,
            Effect::ItBecomes(time) => crate::turn::day_night::instruction(self, time)?,
            Effect::ChangeSpeed { player, by } => crate::game::speed::instruction(self, player, by),
            Effect::AddMana { player, mana } => mana::add_instruction(self, player, mana)?,
            Effect::AddProduct { player } => mana::add_product_instruction(self, player)?,
            Effect::AddManaOfKind {
                player,
                kind,
                amount,
            } => mana::add_of_kind_instruction(self, player, kind, amount)?,
            Effect::AddManaOfOneColor { player, amount } => {
                mana::add_of_one_color_instruction(self, player, amount, false)?
            }
            Effect::AddManaInAnyCombination { player, amount } => {
                mana::add_in_any_combination_instruction(self, player, amount)?
            }
            Effect::Modify {
                objects,
                modifications,
                duration,
            } => continuous::instruction(self, objects, modifications, duration)?,
            Effect::ChangeText {
                objects,
                words,
                duration,
            } => crate::continuous::text::instruction(self, objects, words, duration)?,
            Effect::ExchangeControl(first, second) => {
                continuous::exchange_instruction(self, first, second)?
            }
            Effect::Fight(first, second) => fight::instruction(self, first, second)?,
            Effect::ChangeRule { rule, duration } => {
                continuous::change_rule_instruction(self, rule, duration)?
            }
            Effect::ChangeMana { change, duration } => {
                continuous::change_mana_instruction(self, change, duration)?
            }
            Effect::ControlPlayer(players) => {
                continuous::control_player_instruction(self, players)?
            }
            Effect::AdditionalStep(step) => crate::turn::additional_step(self.game(), step)?,
            Effect::AdditionalPhases { after, phases } => {
                crate::turn::additional_phases(self.game(), after, phases)?
            }
            Effect::ExtraTurn(players, ability) => {
                continuous::extra_turn_instruction(self, players, ability)?
            }
            Effect::GainFlashback(cards) => flashback::instruction(self, cards)?,
            Effect::PermitCast {
                player,
                cards,
                duration,
                terms,
            } => start::permit_instruction(self, player, cards, duration, terms)?,
            Effect::MayCast {
                player,
                card,
                free,
                free_below,
                copy,
                face,
                within_x,
            } => start::may_cast_instruction(
                self, player, card, free, free_below, copy, face, within_x,
            )?,
            Effect::UntapUpTo {
                player,
                count,
                permanents,
            } => tap::untap_up_to_instruction(self, player, count, permanents)?,
            Effect::Delay {
                ability,
                carrying,
                object,
            } => delayed_triggers::instruction(self, ability, carrying, object)?,
            Effect::GrantTrigger { ability } => delayed_triggers::grant(self, ability)?,
            Effect::Reflexive {
                condition,
                ability,
                carrying,
            } => reflexive(self, condition, ability, carrying)?,
            Effect::GetEmblem { player, emblem } => emblems::instruction(self, player, emblem)?,
            Effect::WinGame(players) => ending::win_instruction(self, players),
            Effect::LoseGame(players) => ending::lose_instruction(self, players),
            Effect::TakeDesignation {
                player,
                designation,
            } => designations::instruction(self, player, designation)?,
            Effect::RingTempts(players) => crate::actions::ring::instruction(self, players)?,
            Effect::Venture { player } => {
                crate::game::dungeon::venture_instruction(self, player, None)?
            }
            Effect::VentureIntoUndercity { player } => crate::game::dungeon::venture_instruction(
                self,
                player,
                Some(vellum_card::Subtype::Undercity),
            )?,
        })
    }

    /// A declined action and an instruction adding zero mana have an empty outcome.
    #[cold]
    #[inline(never)]
    fn mark_ability_used(&mut self) -> Result<Outcome<L>, Full> {
        let scene = self.scene();
        let outcome = scene.registers.outcome;
        if outcome.did
            && let Some(source) = scene.source()
            && let Some(ability) = self.resolution().entry.ability()
            && !self
                .state()
                .ability_used_this_turn(source.slot, ability.number())
        {
            self.game()
                .state
                .mark_ability_used(source.slot, ability.number())?;
        }
        Ok(outcome)
    }
}

/// Whether what `effect` does to every player and object it names is one event of the
/// rules ([CR 608.2f](https://yawgatog.com/resources/magic-rules/#R6082f)): "Some spells and
/// abilities include actions taken on multiple players and/or objects. In most cases, each
/// such action is processed simultaneously. If the action can't be processed
/// simultaneously, it's instead processed considering each affected player or object
/// individually."
///
/// Not so the instructions of several steps (a search and its shuffle, a look and what is
/// done with each card), those that take whole other actions (casting a spell), nor draws
/// (see [CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212)): "Cards may only be drawn
/// one at a time. If a player is instructed to draw multiple cards, that player performs
/// that many individual card draws." A move of several cards those make is still one event,
/// which the move itself says (`event::move_batch`).
///
/// Only a recording sink asks.
#[cold]
pub(super) fn at_once(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Destroy { .. }
            | Effect::Exile(_)
            | Effect::ExileUntilThisLeaves(_)
            | Effect::ExileLinked(_)
            | Effect::Sacrifice(_)
            | Effect::KeepByTypeSacrificeRest { .. }
            | Effect::ReturnToHand(_)
            | Effect::PutIntoGraveyard(_)
            | Effect::ReturnToBattlefield(_)
            | Effect::PutOntoBattlefield(_)
            | Effect::PutIntoLibrary { .. }
            | Effect::Shuffle { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Discard { .. }
            | Effect::DiscardCards(_)
            | Effect::DiscardUpTo { .. }
            | Effect::DiscardAtRandom { .. }
            | Effect::Mill { .. }
            | Effect::DealDamage { .. }
            | Effect::Fight(..)
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateSizedTokens(_)
            | Effect::CreateAttackingTokens { .. }
            | Effect::CreateCopies { .. }
            | Effect::AddCounters { .. }
            | Effect::AddPlayerCounters { .. }
            | Effect::MayPayCounters { .. }
            | Effect::MayPayAnyCounters { .. }
            | Effect::MayPay { .. }
            | Effect::RemoveCounters { .. }
            | Effect::RemoveAllCounters(_)
            | Effect::DoubleCounters { .. }
            | Effect::MarkAbilityUsed
            | Effect::ItBecomes(_)
            | Effect::ChangeSpeed { .. }
            | Effect::AddMana { .. }
            | Effect::AddManaOfKind { .. }
            | Effect::AddManaInAnyCombination { .. }
            | Effect::AddManaOfOneColor { .. }
            | Effect::AddProduct { .. }
            | Effect::Untap(_)
            | Effect::UntapUpTo { .. }
            | Effect::WinGame(_)
            | Effect::LoseGame(_)
    )
}

/// Stops on an entry the engine has no primitive for: no card can come to depend on one
/// before the engine can do it.
#[cold]
pub(crate) fn no_primitive(entry: &dyn std::fmt::Debug) -> ! {
    unimplemented!("the engine cannot do {entry:?} yet")
}
