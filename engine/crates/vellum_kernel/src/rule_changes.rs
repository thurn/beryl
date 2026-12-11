//! The rule changes a game's cards can make, numbered (the crate's contract, "Static rule
//! changes").
//!
//! See [CR 613.11](https://yawgatog.com/resources/magic-rules/#R61311): "Some continuous effects affect
//! game rules rather than objects." A card says one as data (`vellum_card`'s [`RuleChange`]), and
//! any number of cards may say any number of them, so a game numbers those its own cards name
//! ([`RuleId`]) as its table is built. A set of them is then one word ([`Rules`]), an entry of the
//! Effects store holds one in a byte, and the table keeps the set of each kind the rules check
//! ([`RuleKind`]): whether a change of a kind is in force for a player is one AND, and only when
//! one is does a check read what it says.
//!
//! Implements: none. Classifies and indexes rule changes described by card definitions.

use vellum_card::{
    AbilityKind, AbilitySources, CardDef, Condition, Face, Filter, Governed, Named, Objects,
    Players, RuleChange, When,
};
use vellum_card::{TurnStep, Zone};

mod number;
mod set;
mod spell;
mod unchecked;
pub(crate) use number::number;
pub use set::{RuleId, Rules};
use spell::{of_a_spells_characteristics, of_ability_cost, of_casting, of_cost};
pub use unchecked::Unchecked;

/// What the rules check a rule change at: the kinds of change the engine has code for,
/// each read where the rule it changes is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuleKind {
    /// Some players may cast some spells only when they could cast a sorcery (see [CR 307.1]).
    ///
    /// [CR 307.1]: https://yawgatog.com/resources/magic-rules/#R3071
    CastOnlyAsSorcery,
    /// Some players may cast some spells any time they could cast an instant, as though the spells
    /// had flash (see [CR 702.8a]).
    ///
    /// [CR 702.8a]: https://yawgatog.com/resources/magic-rules/#R7028a
    CastAsInstant,
    /// Some players can't cast some spells (see [CR 601.3]): "A player can begin to cast a spell
    /// only if a rule or effect allows that player to cast it and no rule or effect prohibits
    /// that player from casting it."
    ///
    /// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
    CantCast,
    /// The loyalty abilities of the permanent with the ability may be activated any time its
    /// controller could cast an instant. The usual timing is "during a main phase of their
    /// turn" (see [CR 606.3]).
    ///
    /// [CR 606.3]: https://yawgatog.com/resources/magic-rules/#R6063
    LoyaltyAsInstant,
    /// The creature with the ability can't be declared as a blocker (see [CR 509.1a]): "The
    /// defending player chooses which creatures they control, if any, will block."
    ///
    /// [CR 509.1a]: https://yawgatog.com/resources/magic-rules/#R5091a
    CantBlock,
    /// The creature with the ability can't be declared as an attacker, or only against a
    /// defending player who controls a permanent of a kind (see [CR 508.1c]): "The active player
    /// checks each creature they control to see whether it's affected by any restrictions
    /// (effects that say a creature can't attack, or that it can't attack unless some
    /// condition is met)."
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    CantAttack,
    /// Some players can't activate the activated abilities other than mana abilities of the
    /// sources with the card name the permanent that makes the change chose as it entered
    /// (see [CR 602.5]): "A player can't begin to activate an ability that's prohibited from
    /// being activated."
    ///
    /// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
    CantActivateNamed,
    /// Some players can't activate the activated abilities other than mana abilities of the
    /// permanents a filter accepts, read for the controller of the permanent that makes the
    /// change (see [CR 602.5]): "A player can't begin to activate an ability that's prohibited
    /// from being activated."
    ///
    /// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
    CantActivateFiltered,
    /// Some players can't activate any activated ability, mana abilities among them, of the
    /// permanents a filter accepts, as "Activated abilities of artifacts can't be activated."
    /// says (see [CR 602.5]). Kept apart from [`RuleKind::CantActivateFiltered`] so that
    /// finding mana sources, which every payment does, asks one set that is empty in a game
    /// whose cards stop no mana ability.
    ///
    /// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
    CantActivateMana,
    /// The spell can't be countered (see [CR 701.6a]): "To counter a spell or ability means to
    /// cancel it, removing it from the stack." The mask for this kind includes both rules
    /// that apply to one spell and rules that apply to players' spells.
    ///
    /// [CR 701.6a]: https://yawgatog.com/resources/magic-rules/#R7016a
    CantBeCountered,
    /// What casting some spells costs some players changes (see [CR 601.2f]): "The total cost is
    /// the mana cost or alternative cost (as determined in rule 601.2b), plus all additional
    /// costs and cost increases, and minus all cost reductions." Asked of each permanent
    /// whose static ability makes one, with its condition, as the total cost is found.
    ///
    /// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
    SpellCost,
    /// Some players may cast some spells from a zone without paying their mana costs, an
    /// alternative cost (see [CR 118.9]): "An alternative cost is a cost listed in a spell's
    /// text, or applied to it from another effect, that its controller may pay rather than
    /// paying the spell's mana cost." Only a cost of no mana is checked.
    ///
    /// [CR 118.9]: https://yawgatog.com/resources/magic-rules/#R1189
    AlternativeCost,
    /// A change to some players themselves ([`vellum_card::PlayerRules`]): their life totals
    /// can't change (see [CR 119.8]), or they have protection from everything (see [CR 702.16j]). Each
    /// rule asked about reads which changes it makes.
    ///
    /// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
    /// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
    Player,
    /// The creature with this ability can block any number of attackers (see CR 509.1a).
    BlockAnyNumber,
    /// Damage can't be prevented (see CR 615.12).
    CantPreventDamage,
    /// The affected players skip a named step (see CR 500.11).
    SkipStep,
    /// The permanent with this ability stays tapped during its controller's untap step.
    StaysTapped,
    /// The affected player may spend mana as though it were mana of any color to activate
    /// abilities of permanents accepted by the rule's filter.
    SpendAsAnyColor,
    /// Each creature able to block the creature this is about must block it (see
    /// [CR 509.1c]): "The defending player checks each creature they control to see whether
    /// it's affected by any requirements (effects that say a creature must block, or that it
    /// must block if some condition is met)." About the creature with the ability, the one
    /// its Aura or Equipment is attached to, or one an effect names.
    ///
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    MustBlock,
    /// The creature this is about must be blocked if able (see [CR 509.1c]), a requirement
    /// obeyed when one or more creatures block it.
    ///
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    MustBeBlocked,
    /// The creature this is about attacks each combat if able, or attacks some players this
    /// turn if able ([`Governed::AttacksPlayerIfAble`]) (see [CR 508.1d]): "The active
    /// player checks each creature they control to see whether it's affected by any
    /// requirements (effects that say a creature attacks if able, or that it attacks if some
    /// condition is met)."
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    MustAttack,
    /// The creature this is about can't attack alone, block alone, or either (see
    /// [CR 508.1c], see [CR 509.1b]): restrictions on a declaration in which it is the only
    /// creature.
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    Alone,
    /// No more than a number of creatures can attack, or block, each combat (see [CR 508.1c],
    /// see [CR 509.1b]). A rule of every player, kept with the other players' rules.
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    CombatLimit,
    /// Creatures can't attack the players this applies to unless their controller pays a cost
    /// for each (see [CR 508.1h]): "If any of the chosen creatures require paying costs to
    /// attack, or if any optional costs to attack were chosen, the active player determines
    /// the total cost to attack." A rule of the defending player.
    ///
    /// [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
    AttackCost,
    /// A blocked attacker must have at least the required number of blockers
    /// (see [CR 509.1b]): "If any restrictions are being disobeyed, the declaration of
    /// blockers is illegal."
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BlockedByAtLeast,
    /// Each attacker assigned to this blocker must pass its filter (see [CR 509.1b]).
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BlocksOnly,
    /// The players this applies to may play more lands each turn (see [CR 305.2]): "A player
    /// can normally play one land during their turn; however, continuous effects may increase
    /// this number." Each permanent that makes one adds its number.
    ///
    /// [CR 305.2]: https://yawgatog.com/resources/magic-rules/#R3052
    ExtraLandPlays,
    /// The creature this is about is goaded (see [CR 701.15b]): it "attacks each combat if
    /// able and attacks a player other than the controller of the permanent, spell, or
    /// ability that caused it to be goaded if able". Only an effect starts it, once for each
    /// player who goads the creature ([`crate::State::goaders`]).
    ///
    /// [CR 701.15b]: https://yawgatog.com/resources/magic-rules/#R70115b
    Goaded,
    /// The creatures a filter accepts, read for the controller of the permanent with the
    /// ability, can't be declared as attackers, as "Creatures you control can't attack." says
    /// (see [CR 508.1c]): "The active player checks each creature they control to see whether
    /// it's affected by any restrictions". Asked of each permanent whose static ability makes
    /// it, not of the creature, so a game with none asks nothing more of a creature than
    /// [`RuleKind::CantAttack`] does.
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    CreaturesCantAttack,
    /// Some players can't cast the spells with the card name the permanent that makes the
    /// change chose as it entered (see [CR 601.3]): "A player can begin to cast a spell only if
    /// a rule or effect allows that player to cast it and no rule or effect prohibits that
    /// player from casting it."
    ///
    /// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
    CantCastNamed,
    /// The players this applies to may play land cards from their graveyard or the top of
    /// their library, as the rule's zone says (see [CR 116.2a]): "To play a land, a player
    /// puts that land onto the battlefield from the zone it was in (usually that player's
    /// hand)."
    ///
    /// [CR 116.2a]: https://yawgatog.com/resources/magic-rules/#R1162a
    PlayLandsFrom,
    /// Spells controlled by an affected player can't be countered (see CR 701.6a).
    SpellsCantBeCountered,
    /// Some players can't cast matching spells from particular zones (see CR 601.3).
    CantCastFromZone,
    /// Matching cards can't enter the battlefield from particular zones (see CR 101.2).
    CantEnterFromZone,
    /// Per-turn spell limits for affected players.
    SpellCap,
    /// The subset of spell costs paid once per spell the caster already cast this turn.
    SpellCountTax,
    /// The players this applies to may cast the top card of their library if the rule's
    /// filter accepts the spell (see [CR 601.3]): "A player can begin to cast a spell only if
    /// a rule or effect allows that player to cast it".
    ///
    /// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
    CastFromLibraryTop,
    /// The creature this is about can't be blocked (see [CR 509.1b]): "The defending player
    /// checks each creature they control to see whether it's affected by any restrictions".
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BeBlocked,
    /// What activating some sources' abilities costs changes ([`vellum_card::AbilityCost`]).
    AbilityCost,
}

impl RuleKind {
    const fn index(self) -> usize {
        self as usize
    }

    const COUNT: usize = Self::AbilityCost as usize + 1;

    /// The kind of change `rule` is, or the part of it no code reads.
    #[allow(
        clippy::too_many_lines,
        reason = "every pair of change and time is classified explicitly"
    )]
    pub fn of(rule: &RuleChange) -> Result<RuleKind, Unchecked> {
        let for_controller = |kind| {
            if matches!(rule.players, Players::You) {
                Ok(kind)
            } else {
                Err(Unchecked::Players)
            }
        };
        let supported_players = matches!(
            rule.players,
            Players::You | Players::EachOpponent | Players::EachPlayer
        );
        let for_players = |kind| {
            if supported_players {
                Ok(kind)
            } else {
                Err(Unchecked::Players)
            }
        };
        match (rule.what, rule.when) {
            (Governed::CastFromZone { zones, spells }, When::Never) if !zones.is_empty() => {
                if !of_a_spells_characteristics(spells) {
                    return Err(Unchecked::Filter);
                }
                for_players(RuleKind::CantCastFromZone)
            }
            (Governed::EnterFromZone { from, .. }, When::Never) if !from.is_empty() => {
                for_players(RuleKind::CantEnterFromZone)
            }
            (Governed::SpellCap { spells, limit }, When::Never) => {
                if spells == Filter::Any
                    || matches!(spells, Filter::Not(&Filter::Types(types))
                        if types == vellum_card::Types::CREATURE && limit <= 1)
                {
                    for_players(RuleKind::SpellCap)
                } else {
                    Err(Unchecked::Filter)
                }
            }
            (Governed::CastSpells(filter), when) => of_casting(filter, when, supported_players),
            (Governed::SpellCosts { spells, .. }, When::AsUsual)
            | (Governed::AlternativeCost { spells, .. }, When::AsUsual | When::AsInstant) => {
                of_cost(rule.what, spells).and_then(for_players)
            }
            // Only its controller activates a permanent's abilities (see CR 606.3), so the
            // change is asked of the permanent, and is for "you" or for nobody.
            (Governed::ActivateLoyaltyAbilities(Objects::This), When::AsInstant) => {
                for_controller(RuleKind::LoyaltyAsInstant)
            }
            // Its controller declares the block (see CR 509.1a), so the change is asked of the
            // creature, and is for "you" or for nobody.
            (Governed::Block(Objects::This), When::Never) => for_controller(RuleKind::CantBlock),
            (Governed::UntapInUntapStep(Objects::This), When::Never) => {
                for_controller(RuleKind::StaysTapped)
            }
            (Governed::BlockAnyNumber(Objects::This), When::AsUsual) => {
                for_controller(RuleKind::BlockAnyNumber)
            }
            // Its controller declares the attack (see CR 508.1a), so the change is asked of the
            // creature, and is for "you" or for nobody.
            (
                Governed::Attack {
                    attackers: Objects::This,
                    ..
                }
                | Governed::Attack {
                    attackers: Objects::Target(_),
                    unless_defender_controls: None,
                },
                When::Never,
            ) => for_controller(RuleKind::CantAttack),
            // "Creatures you control can't attack": the filter says whose creatures, read for
            // the controller of the permanent with the ability, so the change is for "you".
            (
                Governed::Attack {
                    attackers:
                        Objects::All {
                            zone: Zone::Battlefield,
                            ..
                        },
                    unless_defender_controls: None,
                },
                When::Never,
            ) => for_controller(RuleKind::CreaturesCantAttack),
            (
                Governed::ActivateAbilities {
                    sources: AbilitySources::Named(Named::Chosen),
                    mana_abilities: false,
                },
                When::Never,
            ) => for_players(RuleKind::CantActivateNamed),
            // The permanents a filter accepts: with their mana abilities, which finding mana
            // sources asks of its own kind, or without.
            (
                Governed::ActivateAbilities {
                    sources: AbilitySources::Matching(filter),
                    mana_abilities,
                },
                When::Never,
            ) => {
                if !of_a_permanent(filter) {
                    return Err(Unchecked::Filter);
                }
                for_players(if mana_abilities {
                    RuleKind::CantActivateMana
                } else {
                    RuleKind::CantActivateFiltered
                })
            }
            (Governed::AbilityCosts(cost), when) => {
                of_ability_cost(cost, when).and_then(for_players)
            }
            (Governed::CastNamed(Named::Chosen), When::Never) => {
                for_players(RuleKind::CantCastNamed)
            }
            // Whoever would counter it, the change is asked of the spell, and is for every
            // player or for nobody.
            (Governed::Counter(Objects::This), When::Never) => {
                if matches!(rule.players, Players::EachPlayer) {
                    Ok(RuleKind::CantBeCountered)
                } else {
                    Err(Unchecked::Players)
                }
            }
            (
                Governed::Counter(Objects::All {
                    zone: Zone::Stack,
                    filter,
                }),
                When::Never,
            ) => {
                if !of_a_spells_characteristics(filter) {
                    return Err(Unchecked::Filter);
                }
                for_players(RuleKind::SpellsCantBeCountered)
            }
            (Governed::PreventDamage, When::Never)
                if matches!(rule.players, Players::EachPlayer) =>
            {
                Ok(RuleKind::CantPreventDamage)
            }
            // A resolving effect may also change a rule for the player it targets or the one an
            // event named: "Target player can't gain life for the rest of the game", "that
            // player can't gain life for the rest of the game".
            (Governed::Player(_), When::AsUsual)
                if supported_players
                    || matches!(rule.players, Players::Target(_) | Players::ThatPlayer) =>
            {
                Ok(RuleKind::Player)
            }
            (
                Governed::MustBlock(_)
                | Governed::MustBeBlocked(_)
                | Governed::BeBlocked(_)
                | Governed::BlockedByAtLeast { .. }
                | Governed::BlocksOnly { .. }
                | Governed::MustAttack(_)
                | Governed::AttacksPlayerIfAble(_)
                | Governed::Goaded
                | Governed::Alone { .. }
                | Governed::CombatLimit { .. }
                | Governed::AttackCost(_),
                _,
            ) => of_combat(rule),
            (
                Governed::TakeStep(TurnStep::Untap | TurnStep::Upkeep | TurnStep::Draw),
                When::Never,
            ) => for_players(RuleKind::SkipStep),
            (Governed::SpendAsAnyColor(_), When::AsUsual) => {
                for_controller(RuleKind::SpendAsAnyColor)
            }
            (Governed::ExtraLandPlays(n), When::AsUsual) if n > 0 => {
                for_players(RuleKind::ExtraLandPlays)
            }
            (Governed::PlayLandsFrom(Zone::Graveyard | Zone::Library), When::AsUsual) => {
                for_players(RuleKind::PlayLandsFrom)
            }
            (Governed::CastFromLibraryTop(filter), When::AsUsual) => {
                if !of_a_spells_characteristics(filter) {
                    return Err(Unchecked::Filter);
                }
                for_players(RuleKind::CastFromLibraryTop)
            }
            // A change to players said with a time, other permanents' loyalty abilities, attacks
            // or blocks, a restriction to the timing the rules have already, a change to when a
            // creature attacks or blocks, mana abilities or the timing of named sources'
            // abilities, countering spells other than the one it is on, a change to what a spell
            // costs said with a change to when it is cast.
            (
                Governed::ActivateLoyaltyAbilities(_)
                | Governed::Block(_)
                | Governed::UntapInUntapStep(_)
                | Governed::BlockAnyNumber(_)
                | Governed::Attack { .. }
                | Governed::ActivateAbilities { .. }
                | Governed::CastNamed(_)
                | Governed::CastFromZone { .. }
                | Governed::EnterFromZone { .. }
                | Governed::SpellCap { .. }
                | Governed::Counter(_)
                | Governed::SpellCosts { .. }
                | Governed::AlternativeCost { .. }
                | Governed::Player(_)
                | Governed::PreventDamage
                | Governed::TakeStep(_)
                | Governed::ExtraLandPlays(_)
                | Governed::PlayLandsFrom(_)
                | Governed::CastFromLibraryTop(_)
                | Governed::SpendAsAnyColor(_),
                _,
            ) => Err(Unchecked::Rule),
        }
    }

    /// Whether a change of this kind applies to players, who are found with the layers; a
    /// change of any other kind is asked of the permanent with the ability.
    #[inline]
    pub const fn of_players(self) -> bool {
        matches!(
            self,
            RuleKind::CastOnlyAsSorcery
                | RuleKind::CastAsInstant
                | RuleKind::CantCast
                | RuleKind::CantActivateNamed
                | RuleKind::CantActivateFiltered
                | RuleKind::CantActivateMana
                | RuleKind::CantCastNamed
                | RuleKind::SpellCap
                | RuleKind::SpellsCantBeCountered
                | RuleKind::CantCastFromZone
                | RuleKind::CantEnterFromZone
                | RuleKind::AlternativeCost
                | RuleKind::Player
                | RuleKind::CantPreventDamage
                | RuleKind::SkipStep
                | RuleKind::SpendAsAnyColor
                | RuleKind::CombatLimit
                | RuleKind::AttackCost
                | RuleKind::ExtraLandPlays
                | RuleKind::PlayLandsFrom
                | RuleKind::CastFromLibraryTop
        )
    }

    /// Whether a change of this kind is a combat requirement or restriction, or a cost to
    /// attack, which the declarations of attackers and blockers read (see [CR 508.1c], see
    /// [CR 508.1d], see [CR 509.1b], see [CR 509.1c]).
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    #[inline]
    pub const fn is_combat(self) -> bool {
        matches!(
            self,
            RuleKind::MustBlock
                | RuleKind::MustBeBlocked
                | RuleKind::BeBlocked
                | RuleKind::BlockedByAtLeast
                | RuleKind::BlocksOnly
                | RuleKind::MustAttack
                | RuleKind::Goaded
                | RuleKind::Alone
                | RuleKind::CombatLimit
                | RuleKind::AttackCost
        )
    }

    /// The combat kinds asked of the creature they are about ([`RuleKind::is_combat`]): the
    /// kinds read by the combat requirements and restrictions walker. A ban on attacking
    /// uses its own rule set, shared by static and temporary prohibitions.
    pub const OF_A_CREATURE_IN_COMBAT: [RuleKind; 8] = [
        RuleKind::MustBlock,
        RuleKind::MustBeBlocked,
        RuleKind::BeBlocked,
        RuleKind::BlockedByAtLeast,
        RuleKind::BlocksOnly,
        RuleKind::MustAttack,
        RuleKind::Goaded,
        RuleKind::Alone,
    ];

    /// Whether a resolving effect may start a change of this kind about a permanent
    /// ([`RuleKind::OF_A_CREATURE_IN_COMBAT`] and [`RuleKind::CantAttack`]).
    #[inline]
    const fn started_on_a_permanent(self) -> bool {
        matches!(self, RuleKind::CantAttack) || (self.is_combat() && !self.of_players())
    }

    /// Whether a change of this kind reads the permanent that makes it: a value it chose as it
    /// entered, its controller, for whom a filter is read, or the permanent it is attached
    /// to. So only a static ability may make it.
    #[inline]
    const fn reads_its_maker(self) -> bool {
        matches!(
            self,
            RuleKind::CantActivateNamed
                | RuleKind::CantActivateFiltered
                | RuleKind::CantActivateMana
                | RuleKind::CantCastNamed
                | RuleKind::AbilityCost
        )
    }
}

/// The rule changes the cards of one game name, numbered, and the set of each kind.
#[derive(Clone, Debug)]
pub(crate) struct RuleChanges {
    list: Vec<&'static RuleChange>,
    of_kind: [Rules; RuleKind::COUNT],
    /// Those that govern casting every spell, whatever it is.
    of_every_spell: Rules,
    /// Those of a kind that applies to players ([`RuleKind::of_players`]).
    of_players: Rules,
    /// Both kinds of attack prohibition, so declaring attackers can test one set.
    restricting_attacks: Rules,
    /// Whether any card can change the number of land plays or where lands can be played from.
    changes_land_plays: bool,
    /// All kinds of activation prohibition, so listing activations can test one set.
    prohibiting_activation: Rules,
    /// Those that stop activating the abilities of the permanents of some card types for each
    /// player, as "Activated abilities of artifacts can't be activated." does, and the card
    /// types of each, by number: read without finding the permanents that make them.
    locking_types: Rules,
    locked_types: Vec<vellum_card::Types>,
    /// Whether choosing X can change a spell's total cost or make the cast illegal.
    pub(crate) changes_x_options: bool,
    /// Whether a rule for players lets them look at the top card of their library any time
    /// ([`vellum_card::PlayerRules::LOOK_AT_TOP_OF_LIBRARY`]).
    pub(crate) looks_at_library_top: bool,
    /// For each, the condition of the static ability that makes it for its own permanent,
    /// if it has one ([`RuleChanges::keep_condition`]).
    conditions: Vec<Option<&'static Condition>>,
}

impl Default for RuleChanges {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            of_kind: [Rules::NONE; RuleKind::COUNT],
            of_every_spell: Rules::NONE,
            of_players: Rules::NONE,
            restricting_attacks: Rules::NONE,
            changes_land_plays: false,
            prohibiting_activation: Rules::NONE,
            locking_types: Rules::NONE,
            locked_types: Vec::new(),
            changes_x_options: false,
            looks_at_library_top: false,
            conditions: Vec::new(),
        }
    }
}

impl RuleChanges {
    /// The number of `rule`, a new one if no card before named it, or why the engine
    /// cannot check it. A rule change is the one written at its address: two cards that
    /// say the same words name two.
    pub(crate) fn number(&mut self, rule: &'static RuleChange) -> Result<RuleId, Unchecked> {
        if let Some(id) = self.id(rule) {
            return Ok(id);
        }
        let kind = RuleKind::of(rule)?;
        if self.list.len() == Rules::CAPACITY {
            return Err(Unchecked::Rules);
        }
        let id = RuleId(u8::try_from(self.list.len()).expect("fewer than 64 rule changes"));
        self.list.push(rule);
        self.conditions.push(None);
        self.of_kind[kind.index()] = self.of_kind[kind.index()].with(id);
        if matches!(
            rule.what,
            Governed::SpellCosts {
                spells: Filter::Any,
                change: vellum_card::SpellCost::MoreBy(&vellum_card::Amount::SpellsCast(
                    Players::You
                )),
            }
        ) {
            let taxes = &mut self.of_kind[RuleKind::SpellCountTax.index()];
            *taxes = taxes.with(id);
        }
        if kind == RuleKind::SpellCap {
            let cant_cast = &mut self.of_kind[RuleKind::CantCast.index()];
            *cant_cast = cant_cast.with(id);
        }
        if kind == RuleKind::SpellsCantBeCountered {
            let counter = &mut self.of_kind[RuleKind::CantBeCountered.index()];
            *counter = counter.with(id);
        }
        if matches!(rule.what, Governed::CastSpells(Filter::Any)) {
            self.of_every_spell = self.of_every_spell.with(id);
        }
        if kind.of_players() {
            self.of_players = self.of_players.with(id);
        }
        if matches!(kind, RuleKind::CantAttack | RuleKind::CreaturesCantAttack) {
            self.restricting_attacks = self.restricting_attacks.with(id);
        }
        self.changes_x_options |= kind == RuleKind::SpellCost || rule.limits_cast_mana_value();
        self.looks_at_library_top |= matches!(rule.what, Governed::Player(changes)
            if changes.contains(vellum_card::PlayerRules::LOOK_AT_TOP_OF_LIBRARY));
        self.changes_land_plays |=
            matches!(kind, RuleKind::ExtraLandPlays | RuleKind::PlayLandsFrom);
        if matches!(
            kind,
            RuleKind::CantActivateNamed
                | RuleKind::CantActivateFiltered
                | RuleKind::CantActivateMana
        ) {
            self.prohibiting_activation = self.prohibiting_activation.with(id);
        }
        let types = if let Governed::ActivateAbilities {
            sources: AbilitySources::Matching(Filter::Types(types)),
            ..
        } = rule.what
            && matches!(rule.players, Players::EachPlayer)
        {
            self.locking_types = self.locking_types.with(id);
            types
        } else {
            vellum_card::Types::NONE
        };
        self.locked_types.push(types);
        Ok(id)
    }

    /// Keeps `condition` as the one the static ability that makes `rule` for its own
    /// permanent has, so that a check reads it by the rule change's number and walks no
    /// ability. A rule change is made on one condition: two abilities that name one with
    /// different conditions are refused.
    pub(crate) fn keep_condition(
        &mut self,
        id: RuleId,
        condition: Option<&'static Condition>,
        first: bool,
    ) -> Result<(), Unchecked> {
        let kept = &mut self.conditions[id.index()];
        let same = match (*kept, condition) {
            (None, None) => true,
            (Some(kept), Some(condition)) => std::ptr::eq(kept, condition),
            _ => false,
        };
        if !first && !same {
            return Err(Unchecked::Condition);
        }
        *kept = condition;
        Ok(())
    }

    /// The condition of the static ability that makes the rule change `id` for its own
    /// permanent, if it has one.
    #[inline]
    pub(crate) fn condition(&self, id: RuleId) -> Option<&'static Condition> {
        self.conditions[id.index()]
    }

    /// The number of `rule`, if a card of the game names it.
    #[inline]
    pub(crate) fn id(&self, rule: &'static RuleChange) -> Option<RuleId> {
        let at = self.list.iter().position(|&r| std::ptr::eq(r, rule))?;
        Some(RuleId(
            u8::try_from(at).expect("fewer than 64 rule changes"),
        ))
    }

    /// For each of `defs`, the rule changes the static abilities of its first two faces
    /// make, and those of any of its faces.
    pub(crate) fn of_cards(&self, defs: &[&'static CardDef]) -> (Vec<[Rules; 2]>, Vec<Rules>) {
        let of = |def: &CardDef, i: usize| {
            (def.faces.get(i)).map_or(Rules::NONE, |face| self.of_face(face))
        };
        let faces = defs.iter().map(|def| [of(def, 0), of(def, 1)]).collect();
        let any = defs
            .iter()
            .map(|def| (def.faces.iter()).fold(Rules::NONE, |r, face| r.union(self.of_face(face))))
            .collect();
        (faces, any)
    }

    /// The rule changes the static abilities of `face` that work on the battlefield make, by
    /// their numbers. One that works only on the stack, as affinity does, is read of the spell.
    pub(crate) fn of_face(&self, face: &Face) -> Rules {
        (face.abilities.iter())
            .filter(|ability| {
                ability.kind() == AbilityKind::Static
                    && ability.zones().contains(vellum_card::Zone::Battlefield)
            })
            .filter_map(|ability| self.id(ability.rule()?))
            .fold(Rules::NONE, Rules::with)
    }

    #[inline]
    pub(crate) fn get(&self, id: RuleId) -> &'static RuleChange {
        self.list[id.index()]
    }

    #[inline]
    pub(crate) fn of_kind(&self, kind: RuleKind) -> Rules {
        self.of_kind[kind.index()]
    }

    #[inline]
    pub(crate) fn changes_land_plays(&self) -> bool {
        self.changes_land_plays
    }

    #[inline]
    pub(crate) fn of_every_spell(&self) -> Rules {
        self.of_every_spell
    }

    /// The rule changes that apply to players ([`RuleKind::of_players`]).
    #[inline]
    pub(crate) fn of_players(&self) -> Rules {
        self.of_players
    }

    #[inline]
    pub(crate) fn restricting_attacks(&self) -> Rules {
        self.restricting_attacks
    }

    #[inline]
    pub(crate) fn prohibiting_activation(&self) -> Rules {
        self.prohibiting_activation
    }

    #[inline]
    pub(crate) fn locking_types(&self) -> Rules {
        self.locking_types
    }

    #[inline]
    pub(crate) fn locked_types(&self, id: RuleId) -> vellum_card::Types {
        self.locked_types[id.index()]
    }
}

mod combat;
mod filters;
use combat::of_combat;
use filters::of_a_permanent;

#[cfg(test)]
pub(crate) mod fixtures;

#[cfg(test)]
mod tests;
