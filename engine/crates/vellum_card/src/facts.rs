//! Facts about what an effect does, read from its data for code that judges play rather than
//! runs it: the AI's card knowledge, which generic agents derive from definitions, and later the exporters and the renderer. Each fact is defined by the
//! instructions an effect holds, never by a card's name, so a new card that says the same
//! thing has the same fact with no list to update.
//!
//! Each fact looks through [`Effect::any`]: every instruction a resolution could come to,
//! inside sequences, conditions and choices.

use crate::continuous::Modification;
use crate::counter::CounterKind;
use crate::effect::{Effect, Objects, Players};
use crate::ids::Zone;
use crate::index::SpecIx;

impl Effect {
    /// Whether it puts cards from the top of its controller's library into their hand or
    /// onto the battlefield: it has them draw
    /// ([CR 121.1](https://yawgatog.com/resources/magic-rules/#R1211): "A player draws a
    /// card by putting the top card of their library into their hand"), take cards from the
    /// top few ([`Effect::Dig`]) or manifest dread ([`Effect::ManifestDread`]). Each of these
    /// shrinks the library, and a draw from an empty one loses the game
    /// ([CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b)): "If a player
    /// attempted to draw a card from a library with no cards in it since the last time
    /// state-based actions were checked, that player loses the game."
    ///
    /// Only an instruction for the controller alone counts. One for every player, such as a
    /// wheel's draw of seven, is not, because the wheel puts cards back into the library
    /// first ([`Effect::wheels`]).
    pub fn takes_from_own_library(&self) -> bool {
        self.any(&|instruction| {
            matches!(
                instruction,
                Effect::Draw {
                    player: Players::You,
                    ..
                } | Effect::Dig {
                    player: Players::You,
                    ..
                } | Effect::ManifestDread(Players::You)
                    | Effect::Manifest(crate::Manifest {
                        player: Players::You,
                        cards: crate::Objects::LibraryTop { .. },
                        ..
                    })
            )
        })
    }

    /// Whether all it does is return the object chosen for the `target`th instance of the
    /// word "target" to its owner's hand ([`Effect::ReturnToHand`]), as Unsubstantiate does.
    /// Aimed at a spell, this removes the spell from the stack without countering it, so its
    /// owner may cast it again. A spell that also does something else, such as Reprieve's
    /// "Draw a card.", is not one.
    pub fn only_returns_target_to_hand(&self, target: SpecIx) -> bool {
        matches!(self, Effect::ReturnToHand(objects) if *objects == Objects::Target(target))
    }

    /// Whether it can end the turn ([`Effect::EndTurn`]), as Day's Undoing does on its
    /// controller's turn. The game then "skips straight to the cleanup step"
    /// ([CR 725.1c](https://yawgatog.com/resources/magic-rules/#R7251c)), so a player who
    /// casts it in their first main phase gives up that turn's combat.
    pub fn ends_turn(&self) -> bool {
        self.any(&|instruction| matches!(instruction, Effect::EndTurn))
    }

    /// Whether it replaces every player's hand, as a wheel does: each player shuffles their
    /// hand into their library ([`Effect::ShuffleInto`] of cards in each player's hand, with
    /// their graveyard or without it) and each player draws. Worth casting from a nearly
    /// empty hand, and a way to refill a library that is running low.
    pub fn wheels(&self) -> bool {
        let shuffles_hands = self.any(&|instruction| {
            matches!(
                instruction,
                Effect::ShuffleInto {
                    player: Players::EachPlayer,
                    cards: Objects::CardsIn {
                        players: Players::EachPlayer,
                        zones,
                    },
                } if zones.contains(&Zone::Hand)
            )
        });
        shuffles_hands
            && self.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::Draw {
                        player: Players::EachPlayer,
                        ..
                    }
                )
            })
    }

    /// Whether it helps the object chosen for the `target`th instance of the word "target":
    /// it puts a +1/+1 counter on it, gives it a keyword, or gives it +N/+N with neither
    /// number negative. Such a target belongs on its controller's side even when the target's
    /// filter would allow either side.
    #[expect(
        clippy::too_many_lines,
        reason = "The match classifies every instruction explicitly."
    )]
    pub fn helps_target(&self, target: SpecIx) -> bool {
        let is_target = |objects: &Objects| *objects == Objects::Target(target);
        self.any(&|instruction| match instruction {
            Effect::AddCounters {
                objects,
                kind: CounterKind::PlusOne,
                ..
            } => is_target(objects),
            Effect::Modify {
                objects,
                modifications,
                ..
            } => is_target(objects) && modifications.iter().all(Modification::helps_target),
            Effect::Earthbend { target, .. } => is_target(target),
            Effect::Sequence(_)
            | Effect::RollDie(crate::Roll { .. })
            | Effect::If { .. }
            | Effect::May { .. }
            | Effect::Unless { .. }
            | Effect::ForEachPlayer { .. }
            | Effect::ForEachObject { .. }
            | Effect::Repeat { .. }
            | Effect::Choose { .. }
            | Effect::ChooseCards { .. }
            | Effect::KeepByTypeSacrificeRest { .. }
            | Effect::SacrificeChosen { .. }
            | Effect::ChooseAtRandom(_)
            | Effect::LookAt { .. }
            | Effect::ChooseValue { .. }
            | Effect::Counter(_)
            | Effect::CounterInto { .. }
            | Effect::CopySpell { .. }
            | Effect::Destroy { .. }
            | Effect::Regenerate(_)
            | Effect::Tap(_)
            | Effect::Untap(_)
            | Effect::SkipNextUntap(_)
            | Effect::Unattach(_)
            | Effect::PhaseOut(_)
            | Effect::Goad(_)
            | Effect::SetPrepared { .. }
            | Effect::Exile(_)
            | Effect::ExileUntilThisLeaves(_)
            | Effect::ExileLinked(_)
            | Effect::Sacrifice(_)
            | Effect::ReturnToHand(_)
            | Effect::PutIntoGraveyard(_)
            | Effect::ReturnToBattlefield(_)
            | Effect::PutOntoBattlefield(_)
            | Effect::ReturnTransformed { .. }
            | Effect::Transform(_)
            | Effect::Meld(_)
            | Effect::Flip(_)
            | Effect::Reveal(_)
            | Effect::RevealUntil { .. }
            | Effect::PutIntoLibrary { .. }
            | Effect::PutBack { .. }
            | Effect::PutAnyOnBottom { .. }
            | Effect::Shuffle { .. }
            | Effect::ChangeSpeed { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Dig { .. }
            | Effect::ExileUntil { .. }
            | Effect::Fateseal { .. }
            | Effect::Wish { .. }
            | Effect::Search { .. }
            | Effect::SearchZones { .. }
            | Effect::Draw { .. }
            | Effect::Discard { .. }
            | Effect::DiscardCards(_)
            | Effect::DiscardUpTo { .. }
            | Effect::DiscardAtRandom { .. }
            | Effect::Mill { .. }
            | Effect::Manifest(_)
            | Effect::Scry { .. }
            | Effect::Surveil { .. }
            | Effect::Explore(_)
            | Effect::Keyword(_)
            | Effect::ManifestDread(_)
            | Effect::Amass { .. }
            | Effect::Subgame
            | Effect::FlipCoin(_)
            | Effect::DealDamage { .. }
            | Effect::PreventDamage { .. }
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateSizedTokens(_)
            | Effect::CreateAttackingTokens { .. }
            | Effect::CreateCopies { .. }
            | Effect::BecomeCopy { .. }
            | Effect::Mutate(_)
            | Effect::AddCounters { .. }
            | Effect::AddPlayerCounters { .. }
            | Effect::MayPayCounters { .. }
            | Effect::MayPayAnyCounters { .. }
            | Effect::MayPay { .. }
            | Effect::RemoveCounters { .. }
            | Effect::RemoveAllCounters(_)
            | Effect::DoubleCounters { .. }
            | Effect::Monstrosity(_)
            | Effect::Adapt(_)
            | Effect::MarkAbilityUsed
            | Effect::ItBecomes(_)
            | Effect::Proliferate
            | Effect::AddMana { .. }
            | Effect::AddManaOfKind { .. }
            | Effect::AddManaInAnyCombination { .. }
            | Effect::AddManaOfOneColor { .. }
            | Effect::AddProduct { .. }
            | Effect::ChangeText { .. }
            | Effect::ExchangeControl(..)
            | Effect::Fight(..)
            | Effect::Attach { .. }
            | Effect::ChangeRule { .. }
            | Effect::ChangeMana { .. }
            | Effect::GainFlashback(_)
            | Effect::PermitCast { .. }
            | Effect::MayCast { .. }
            | Effect::UntapUpTo { .. }
            | Effect::Delay { .. }
            | Effect::GrantTrigger { .. }
            | Effect::Reflexive { .. }
            | Effect::GetEmblem { .. }
            | Effect::WinGame(_)
            | Effect::TakeDesignation { .. }
            | Effect::VentureIntoUndercity { .. }
            | Effect::Venture { .. }
            | Effect::RingTempts(_)
            | Effect::LoseGame(_)
            | Effect::ControlPlayer(_)
            | Effect::RestartGame { .. }
            | Effect::CumulativeUpkeep
            | Effect::OnStack(_)
            | Effect::EndTurn
            | Effect::AdditionalStep(_)
            | Effect::AdditionalPhases { .. }
            | Effect::ExtraTurn(..) => false,
        })
    }

    /// Whether it has its controller draw cards and wins them the game: an ability that wins
    /// by drawing its controller's library empty, as "Draw seven cards. Then if your library
    /// has no cards in it, you win the game" does. Worth using only when the library is that
    /// small.
    pub fn wins_by_drawing_out(&self) -> bool {
        self.any(&|instruction| {
            matches!(
                instruction,
                Effect::Draw {
                    player: Players::You,
                    ..
                }
            )
        }) && self.any(&|instruction| matches!(instruction, Effect::WinGame(Players::You)))
    }
}
