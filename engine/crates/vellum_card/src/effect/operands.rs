//! The operands of an instruction: the expressions it holds, whichever entry it is.
//!
//! What is asked of every expression of a definition (does it name a target the ability
//! lacks, which filters does it hold, does it read what a cost took) is asked the same way
//! of every entry. [`Effect::operands`] is the one place that says which expressions an
//! entry holds, so a new entry is listed once and each such walk reads it.

use crate::PutOnto;
use crate::cost::{Chosen, Cost, CostPart};
use crate::effect::{Amount, Branches, Condition, Effect, Objects, Players, Recipients, Taken};
use crate::filter::Filter;

/// The expressions one instruction holds. An instruction that holds other instructions
/// ([`Effect::Sequence`], [`Effect::If`], [`Effect::May`], [`Effect::Unless`],
/// [`Effect::ForEachPlayer`]) has here only its own: theirs are their own.
#[derive(Clone, Copy, Debug, Default)]
pub struct Operands<'a> {
    /// The players who do it or have it done to them.
    pub players: Option<&'a Players>,
    /// A second set of players, as the players whose library another looks at.
    pub others: Option<&'a Players>,
    pub objects: Option<&'a Objects>,
    /// A second set of objects, as the creature an Equipment is attached to.
    pub to: Option<&'a Objects>,
    pub amount: Option<&'a Amount>,
    /// A second amount, as the size of the X/X tokens [`Effect::CreateSizedTokens`] creates.
    pub size: Option<&'a Amount>,
    pub filter: Option<&'a Filter>,
    pub condition: Option<&'a Condition>,
}

impl<'a> Operands<'a> {
    pub(crate) const NONE: Operands<'static> = Operands {
        players: None,
        others: None,
        objects: None,
        to: None,
        amount: None,
        size: None,
        filter: None,
        condition: None,
    };

    const fn of_players(players: &'a Players) -> Self {
        Operands {
            players: Some(players),
            ..Operands::NONE
        }
    }

    const fn of_objects(objects: &'a Objects) -> Self {
        Operands {
            objects: Some(objects),
            ..Operands::NONE
        }
    }

    const fn amount(self, amount: &'a Amount) -> Self {
        Operands {
            amount: Some(amount),
            ..self
        }
    }

    const fn objects(self, objects: &'a Objects) -> Self {
        Operands {
            objects: Some(objects),
            ..self
        }
    }

    const fn filter(self, filter: Option<&'a Filter>) -> Self {
        Operands { filter, ..self }
    }

    /// Whether any of them reads what a cost took ([`Objects::Paid`]).
    pub const fn names_paid(&self) -> bool {
        let players = match self.players {
            Some(players) => players.names_paid(),
            None => false,
        };
        let others = match self.others {
            Some(players) => players.names_paid(),
            None => false,
        };
        let objects = match self.objects {
            Some(objects) => objects.names_paid(),
            None => false,
        } || match self.to {
            Some(objects) => objects.names_paid(),
            None => false,
        };
        let amount = match self.amount {
            Some(amount) => amount.names_paid(),
            None => false,
        };
        let condition = match self.condition {
            Some(condition) => condition.names_paid(),
            None => false,
        };
        players || others || objects || amount || condition
    }
}

/// The filter of the one card a cost is paid with, where it is such a cost: what an
/// [`Effect::Unless`] may have its player discard.
const fn chosen_for(cost: &Cost) -> Option<&Filter> {
    match cost.parts() {
        [CostPart::Chosen(_, Chosen { filter, .. })] => Some(filter),
        _ => None,
    }
}

/// The filter of the cards an [`Effect::Dig`] may take, where it has one.
const fn taken_of(take: &Taken) -> Option<&Filter> {
    match take {
        Taken::None
        | Taken::Put(_)
        | Taken::PutIf { .. }
        | Taken::OneOfEachType
        | Taken::ExileFaceDown => None,
        Taken::MayReveal(filter) | Taken::MayTakeRevealed(filter) => Some(filter),
    }
}

impl Effect {
    /// The expressions this instruction holds ([`Operands`]).
    #[allow(clippy::too_many_lines)] // A line or five per entry.
    pub const fn operands(&self) -> Operands<'_> {
        match self {
            Effect::Keyword(keyword) => keyword.operands(),
            // Its rule is the ability's own (`Ability::rule`).
            Effect::Sequence(_)
            | Effect::If { .. }
            | Effect::ChangeRule { .. }
            // Its condition is read where the instruction's branches are walked.
            | Effect::Reflexive { .. }
            // Its ability's expressions are that ability's own.
            | Effect::GrantTrigger { .. }
            | Effect::AdditionalStep(_)
            | Effect::Subgame
            | Effect::AdditionalPhases { .. }
            | Effect::CumulativeUpkeep
            | Effect::OnStack(crate::StackEffect::Ward)
            | Effect::MarkAbilityUsed
            | Effect::ItBecomes(_)
            | Effect::Proliferate
            | Effect::Adapt(_)
            | Effect::EndTurn => Operands::NONE,
            Effect::OnStack(crate::StackEffect::ChangeTargets { of, how }) => Operands {
                to: match how {
                    crate::TargetChange::ChangeOneTo(to) => Some(to),
                    crate::TargetChange::ChangeTheTarget | crate::TargetChange::ChooseNew => None,
                },
                ..Operands::of_objects(of)
            },
            Effect::ChangeMana { change, .. } => match change {
                crate::ManaChange::Adds {
                    tapped: crate::Tapped::A(filter) | crate::Tapped::Your(filter),
                    ..
                }
                | crate::ManaChange::Multiplies { tapped: filter, .. }
                | crate::ManaChange::ReplaceIfAtLeast { tapped: filter, .. } => {
                    Operands::NONE.filter(Some(filter))
                }
                crate::ManaChange::Adds {
                    tapped: crate::Tapped::AttachedTo,
                    ..
                } => Operands::NONE,
            },
            Effect::RestartGame { filter } => Operands::NONE.filter(Some(filter)),
            Effect::May { player, .. }
            | Effect::MayPayCounters { player, .. }
            | Effect::MayPayAnyCounters { player, .. }
            | Effect::MayPay { player, .. }
            | Effect::ForEachPlayer {
                players: player, ..
            }
            | Effect::Repeat { player, .. }
            | Effect::PutAnyOnBottom { player }
            | Effect::Shuffle { player }
            | Effect::ChangeSpeed { player, .. }
            | Effect::AddMana { player, .. }
            | Effect::AddProduct { player, .. }
            | Effect::GetEmblem { player, .. }
            | Effect::ManifestDread(player)
            | Effect::FlipCoin(player)
            | Effect::WinGame(player)
            | Effect::TakeDesignation { player, .. }
            | Effect::VentureIntoUndercity { player }
            | Effect::Venture { player }
            | Effect::RingTempts(player)
            | Effect::LoseGame(player)
            | Effect::ControlPlayer(player)
            | Effect::ExtraTurn(player, _) => Operands::of_players(player),
            Effect::RollDie(crate::Roll { player, .. }) => Operands::of_players(player),
            Effect::ChooseValue { player, among, .. } => Operands::of_players(player).filter(*among),
            Effect::CopySpell { spells, count, .. } => Operands::of_objects(spells).amount(count),
            Effect::Unless { player, cost, .. } => {
                Operands::of_players(player).filter(chosen_for(cost))
            }
            Effect::ChooseAtRandom(objects)
            | Effect::ForEachObject { objects, .. }
            | Effect::Counter(objects)
            | Effect::CounterInto {
                spells: objects, ..
            }
            | Effect::Destroy { objects, .. }
            | Effect::Regenerate(objects)
            | Effect::Tap(objects)
            | Effect::Untap(objects)
            | Effect::SkipNextUntap(objects)
            | Effect::Unattach(objects)
            | Effect::PhaseOut(objects)
            | Effect::Goad(objects)
            | Effect::SetPrepared { objects, .. }
            | Effect::Exile(objects)
            | Effect::DiscardCards(objects)
            | Effect::ExileUntilThisLeaves(objects)
            | Effect::ExileLinked(objects)
            | Effect::Sacrifice(objects)
            | Effect::ReturnToHand(objects)
            | Effect::PutIntoGraveyard(objects)
            | Effect::ReturnToBattlefield(objects)
            | Effect::Transform(objects)
            | Effect::Flip(objects)
            | Effect::Reveal(objects)
            | Effect::GainFlashback(objects)
            | Effect::PutIntoLibrary { objects, .. }
            | Effect::Explore(objects)
            | Effect::Mutate(objects)
            | Effect::Modify { objects, .. }
            | Effect::ChangeText { objects, .. }
            | Effect::RemoveAllCounters(objects)
            | Effect::DoubleCounters { objects, .. } => Operands::of_objects(objects),
            // This object, and the partner it melds with.
            Effect::Meld(partner) => Operands::of_objects(&Objects::This).filter(Some(partner)),
            // The player who will control the permanents.
            Effect::Manifest(super::Manifest {
                player, cards, ..
            }) => Operands {
                players: Some(player),
                ..Operands::of_objects(cards)
            },
            Effect::ReturnTransformed { cards: objects, under }
            | Effect::PutOntoBattlefield(PutOnto { objects, under, .. }) => Operands {
                others: under.as_ref(),
                ..Operands::of_objects(objects)
            },
            Effect::Attach { objects, to }
            | Effect::ExchangeControl(objects, to)
            | Effect::Fight(objects, to)
            | Effect::BecomeCopy {
                objects, of: to, ..
            } => Operands {
                to: Some(to),
                ..Operands::of_objects(objects)
            },
            // The source is the permanent it acts on, which no operand names.
            Effect::Monstrosity(count) => Operands::NONE.amount(count),
            Effect::Draw { player, count }
            | Effect::Discard { player, count }
            | Effect::DiscardUpTo { player, count }
            | Effect::DiscardAtRandom { player, count }
            | Effect::Mill { player, count }
            | Effect::Scry { player, count }
            | Effect::Surveil { player, count }
            | Effect::PutBack { player, count }
            | Effect::GainLife {
                player,
                amount: count,
            }
            | Effect::LoseLife {
                player,
                amount: count,
            }
            | Effect::CreateTokens { player, count, .. }
            | Effect::CreateTappedTokens { player, count, .. }
            | Effect::Amass { player, count, .. }
            | Effect::AddManaOfKind {
                player,
                amount: count,
                ..
            }
            | Effect::AddManaOfOneColor {
                player,
                amount: count,
            }
            | Effect::AddManaInAnyCombination {
                player,
                amount: count,
            } => Operands::of_players(player).amount(count),
            Effect::CreateSizedTokens(sized) => Operands {
                size: Some(&sized.size),
                ..Operands::of_players(&sized.player).amount(&sized.count)
            },
            Effect::CreateAttackingTokens {
                player,
                count,
                attacking,
                ..
            } => Operands {
                others: Some(attacking),
                ..Operands::of_players(player).amount(count)
            },
            Effect::ShuffleInto {
                player,
                cards: objects,
            }
            | Effect::PermitCast {
                player,
                cards: objects,
                ..
            }
            | Effect::LookAt {
                player,
                cards: objects,
            }
            | Effect::Choose {
                player,
                among: objects,
                ..
            } => Operands::of_players(player).objects(objects),
            Effect::ChooseCards {
                player,
                among,
                count,
                ..
            } => Operands::of_players(player).objects(among).amount(count),
            Effect::KeepByTypeSacrificeRest { players, among, .. } => {
                Operands::of_players(players).filter(Some(among))
            }
            Effect::SacrificeChosen {
                player,
                filter,
                count,
                ..
            } => Operands::of_players(player)
                .filter(Some(filter))
                .amount(count),
            Effect::MayCast {
                player,
                card,
                free_below,
                ..
            } => Operands {
                amount: free_below.as_ref(),
                ..Operands::of_players(player).objects(card)
            },
            Effect::RevealUntil { player, filter } => {
                Operands::of_players(player).filter(Some(filter))
            }
            Effect::ExileUntil {
                player, matching, ..
            } => match matching {
                super::ExileMatch::ManaValueBelow { filter, below } => Operands::of_players(player)
                    .amount(below)
                    .filter(Some(filter)),
                super::ExileMatch::SharesTypeWithTriggeringSpell => Operands::of_players(player),
            },
            Effect::Dig {
                player, look, take, ..
            } => Operands {
                condition: match take {
                    Taken::PutIf { condition, .. } => Some(condition),
                    Taken::None
                    | Taken::Put(_)
                    | Taken::MayReveal(_)
                    | Taken::MayTakeRevealed(_)
                    | Taken::OneOfEachType
                    | Taken::ExileFaceDown => None,
                },
                ..Operands::of_players(player)
                    .amount(look)
                    .filter(taken_of(take))
            },
            Effect::Fateseal {
                player,
                library,
                count,
            } => Operands {
                others: Some(library),
                ..Operands::of_players(player).amount(count)
            },
            Effect::Wish { filter } => Operands::of_players(&Players::You).filter(Some(filter)),
            Effect::Search {
                player,
                filter,
                count,
                ..
            } => Operands::of_players(player)
                .amount(count)
                .filter(Some(filter)),
            Effect::SearchZones {
                searcher,
                owner,
                filter,
                count,
                ..
            } => Operands {
                others: Some(owner),
                ..Operands::of_players(searcher)
                    .amount(count)
                    .filter(Some(filter))
            },
            Effect::DealDamage { to, amount } => match to {
                Recipients::Players(players) => Operands::of_players(players).amount(amount),
                Recipients::Permanents(objects) => Operands::of_objects(objects).amount(amount),
                Recipients::Divided { .. } => Operands::NONE.amount(amount),
                Recipients::Both(players, objects) => Operands::of_players(players)
                    .objects(objects)
                    .amount(amount),
            },
            Effect::PreventDamage { to, from, .. } => match to {
                Recipients::Players(players) => Operands::of_players(players),
                Recipients::Permanents(objects) => Operands::of_objects(objects),
                Recipients::Divided { .. } => Operands::NONE,
                Recipients::Both(players, objects) => {
                    Operands::of_players(players).objects(objects)
                }
            }
            .filter(*from),
            Effect::CreateCopies {
                player,
                of: objects,
                count,
                ..
            }
            | Effect::UntapUpTo {
                player,
                count,
                permanents: objects,
            } => Operands::of_players(player).objects(objects).amount(count),
            Effect::AddPlayerCounters { player, count, .. } => {
                Operands::of_players(player).amount(count)
            }
            Effect::AddCounters { objects, count, .. }
            | Effect::Earthbend {
                target: objects,
                count,
            }
            | Effect::RemoveCounters { objects, count, .. } => {
                Operands::of_objects(objects).amount(count)
            }
            Effect::Delay {
                carrying, object, ..
            } => Operands {
                amount: carrying.as_ref(),
                ..match object {
                    Some(object) => Operands::of_objects(object),
                    None => Operands::NONE,
                }
            },
        }
    }
}

impl Effect {
    /// Whether it reads what a cost of its spell or ability took ([`Objects::Paid`]), which
    /// the engine does not keep: a card table refuses the definition.
    pub const fn names_paid(&self) -> bool {
        if self.operands().names_paid() {
            return true;
        }
        match self.branches() {
            Branches::Sequence(effects) => {
                let mut i = 0;
                while i < effects.len() {
                    if effects[i].names_paid() {
                        return true;
                    }
                    i += 1;
                }
                false
            }
            Branches::If {
                condition,
                then,
                otherwise,
            } => {
                condition.names_paid()
                    || then.names_paid()
                    || match otherwise {
                        Some(otherwise) => otherwise.names_paid(),
                        None => false,
                    }
            }
            Branches::Repeat {
                body,
                condition,
                action,
            } => {
                body.names_paid()
                    || match condition {
                        Some(condition) => condition.names_paid(),
                        None => false,
                    }
                    || match action {
                        Some(action) => action.names_paid(),
                        None => false,
                    }
            }
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.names_paid(),
            Branches::Table(rows) => {
                let mut row = 0;
                while row < rows.len() {
                    if Effect::Sequence(rows[row].effect).names_paid() {
                        return true;
                    }
                    row += 1;
                }
                false
            }
            Branches::Single => {
                if let Effect::Reflexive {
                    condition: Some(condition),
                    ..
                } = self
                {
                    condition.names_paid()
                } else {
                    false
                }
            }
        }
    }
}
