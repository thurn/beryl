//! Encore ([CR 702.141a]): an activated ability of a card in its owner's graveyard that makes a
//! hasty token copy of the card for each opponent, which must attack that opponent this turn and
//! is sacrificed at the beginning of the next end step.
//!
//! [CR 702.141a]: https://yawgatog.com/resources/magic-rules/#R702141a

use crate::characteristics::Keywords;
use crate::continuous::{Duration, Governed, Modification, RuleChange, When};
use crate::cost::{Cost, CostAction, CostPart};
use crate::effect::build::{create_copy, delay_with, those, you};
use crate::effect::{Effect, Objects, Players};
use crate::ids::ZoneSet;
use crate::mana::ManaCost;

use super::Ability;

/// The requirement of each copy encore makes: "attacks that opponent this turn if able". It
/// names each opponent of the token's owner, the player who activated encore, so in a game of
/// two it is the opponent the copy was made for ([`Governed::AttacksPlayerIfAble`]).
pub static ATTACKS_THAT_OPPONENT: RuleChange = RuleChange {
    players: Players::EachOpponent,
    what: Governed::AttacksPlayerIfAble(Objects::Those),
    when: When::AsUsual,
};

/// What encore does to each copy after making it: "They gain haste."
static HASTE: [Modification; 1] = [Modification::AddKeywords(Keywords::HASTE)];

/// Encore's cost after its mana: "Exile this card from your graveyard".
static EXILE_THIS: [CostPart; 1] = [CostPart::This(CostAction::Exile)];

impl Ability {
    /// Encore [cost] ([CR 702.141a]): "[Cost], Exile this card from your graveyard: For each
    /// opponent, create a token that's a copy of this card that attacks that opponent this
    /// turn if able. The tokens gain haste. Sacrifice them at the beginning of the next end
    /// step. Activate only as a sorcery."
    ///
    /// Write it as
    /// `Ability::encore(mana("{5}{U}{U}"), &for_each_player(each_opponent(), &sequence(&Ability::encore_steps(sacrifice_index))))`
    /// so the face's static ability data owns the instructions, and list
    /// [`Ability::encore_sacrifice`] on the same face at `sacrifice_index`, counting from
    /// zero. The copies are of the card as it is in exile, its printed values (see CR 707.2),
    /// since the cost moved it there before the ability resolves.
    ///
    /// [CR 702.141a]: https://yawgatog.com/resources/magic-rules/#R702141a
    pub const fn encore(mana: ManaCost, effect: &'static Effect) -> Ability {
        Ability::activated(Cost::of(mana, &EXILE_THIS))
            .in_zones(ZoneSet::GRAVEYARD)
            .as_a_sorcery()
            .effect(effect)
    }

    /// The instructions [`Ability::encore`] follows for each opponent: create a copy of the
    /// card, give it haste, make it attack that opponent this turn if able, and have the
    /// delayed ability at `sacrifice_index` ([`Ability::encore_sacrifice`]) carry it.
    pub const fn encore_steps(sacrifice_index: u8) -> [Effect; 4] {
        [
            create_copy(you(), Objects::This),
            Effect::Modify {
                objects: those(),
                modifications: &HASTE,
                duration: Duration::Indefinite,
            },
            Effect::ChangeRule {
                rule: &ATTACKS_THAT_OPPONENT,
                duration: Duration::EndOfTurn,
            },
            delay_with(sacrifice_index, those()),
        ]
    }

    /// The delayed ability [`Ability::encore`] creates, carrying the copies: "Sacrifice them at
    /// the beginning of the next end step." The same as mobilize's
    /// ([`Ability::mobilize_sacrifice`]). Only the copies its controller still controls are
    /// sacrificed.
    pub const fn encore_sacrifice() -> Ability {
        Ability::mobilize_sacrifice()
    }

    /// Encore's mana cost, if this is encore's activated ability ([`Ability::encore`]): an
    /// activated ability of a graveyard card, at sorcery timing, that exiles its card and
    /// follows [`Ability::encore_steps`] for each opponent.
    pub fn encore_mana(&self) -> Option<ManaCost> {
        use super::{AbilityKind, Behavior, Timing};
        if self.kind() != AbilityKind::Activated
            || self.zones() != ZoneSet::GRAVEYARD
            || self.timing() != Timing::Sorcery
            || self.cost().parts() != EXILE_THIS.as_slice()
        {
            return None;
        }
        let Behavior::Data(Effect::ForEachPlayer {
            players: Players::EachOpponent,
            effect: Effect::Sequence([create, haste, rule, delay]),
        }) = self.body()
        else {
            return None;
        };
        let encore = matches!(
            create,
            Effect::CreateCopies {
                player: Players::You,
                of: Objects::This,
                count: crate::effect::Amount::Fixed(1),
                except: None,
            }
        ) && matches!(
            haste,
            Effect::Modify {
                objects: Objects::Those,
                modifications: [Modification::AddKeywords(Keywords::HASTE)],
                duration: Duration::Indefinite,
            }
        ) && matches!(
            rule,
            Effect::ChangeRule { rule, duration: Duration::EndOfTurn }
                if std::ptr::eq(*rule, &raw const ATTACKS_THAT_OPPONENT)
        ) && matches!(
            delay,
            Effect::Delay {
                carrying: None,
                object: Some(Objects::Those),
                ..
            }
        );
        encore.then_some(self.cost().mana)
    }
}
