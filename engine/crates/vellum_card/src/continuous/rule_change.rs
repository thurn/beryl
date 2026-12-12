//! Changes to the rules of the game rather than to objects' characteristics ([`RuleChange`]).

use crate::ZoneSet;
use crate::characteristics::Types;
use crate::effect::{Amount, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::mana::ManaCost;

use super::PlayerRules;

mod words;
use words::{combat_words, cost_words, player_words, spells};

/// A change to a rule of the game rather than to an object's characteristics
/// ([CR 613.11](https://yawgatog.com/resources/magic-rules/#R61311)): "Some continuous
/// effects affect game rules rather than objects." A static ability makes one all the time
/// ([CR 604.1](https://yawgatog.com/resources/magic-rules/#R6041): "Static abilities do
/// something all the time rather than being activated or triggered."), a resolved spell or
/// ability for as long as it says.
///
/// It says who may or may not do what, and when: "Each opponent can cast spells only any
/// time they could cast a sorcery." is each opponent, casting spells, only as a sorcery. A
/// static ability's "as long as" is its [`condition`](crate::Ability::condition), and how
/// long a resolved one lasts is its effect's duration.
#[derive(Clone, Copy, Debug)]
pub struct RuleChange {
    /// Who it applies to, read for the controller of the ability that makes it: of a static
    /// ability, whoever that is now, and of a resolving one, as it resolves.
    pub players: Players,
    /// What they do that it governs.
    pub what: Governed,
    /// When they may do it, or may only.
    pub when: When,
}

/// The rule change [`crate::Effect::Goad`] starts on each creature it goads ([`Governed::Goaded`]).
/// The game numbers it as any rule change an ability names, by its address.
pub static GOADED: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Goaded,
    when: When::AsUsual,
};

/// What a [`RuleChange`] governs the timing of.
#[derive(Clone, Copy, Debug)]
pub enum Governed {
    /// Casting the spells a filter accepts, read of each spell's own characteristics.
    CastSpells(Filter),
    /// Each affected player may cast at most `limit` matching spells per turn.
    SpellCap { spells: Filter, limit: u8 },
    /// Casting the spells with the card name the permanent with the ability chose as it
    /// entered, as Meddling Mage's "Spells with the chosen name can't be cast." and
    /// Nevermore's say ([CR 601.3]): "A player can begin to cast a spell only if a rule or
    /// effect allows that player to cast it and no rule or effect prohibits that player from
    /// casting it." The name is read of the face being cast.
    ///
    /// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
    CastNamed(Named),
    /// Taking a named step. With [`When::Never`], each affected player skips that step.
    TakeStep(crate::TurnStep),
    /// Activating the loyalty abilities of these permanents.
    ActivateLoyaltyAbilities(Objects),
    /// Blocking with these creatures, as "This creature can't block." says
    /// ([CR 509.1a]): "The defending player chooses which creatures they control, if any,
    /// will block." The players are those who would declare the block: "you", the
    /// creatures' controller.
    ///
    /// [CR 509.1a]: https://yawgatog.com/resources/magic-rules/#R5091a
    Block(Objects),
    /// Untapping these permanents during their controller's untap step.
    UntapInUntapStep(Objects),
    /// The creature may block any number of attackers. This changes the limit of one in
    /// [CR 509.1a], which says "For each of the chosen creatures, the defending player chooses one
    /// creature for it to block". Use with [`When::AsUsual`] and read it during declaration.
    ///
    /// [CR 509.1a]: https://yawgatog.com/resources/magic-rules/#R5091a
    BlockAnyNumber(Objects),
    /// Attacking with these creatures, as "This creature can't attack." says, or with
    /// `unless_defender_controls`, "This creature can't attack unless defending player
    /// controls an Island." ([CR 508.1c]): "The active player checks each creature they
    /// control to see whether it's affected by any restrictions (effects that say a creature
    /// can't attack, or that it can't attack unless some condition is met)." The filter is
    /// the permanents the defending player must control one of, read for each player the
    /// creature could attack, through the words of the text of the permanent with the
    /// ability: when a text change makes Dandân's "Island" read as "Swamp", it asks for a
    /// Swamp. The players are those who would declare the attack: "you", the creatures'
    /// controller.
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    Attack {
        attackers: Objects,
        unless_defender_controls: Option<Filter>,
    },
    /// Activating the activated abilities of the sources these name, as "Activated
    /// abilities of sources with the chosen name can't be activated unless they're mana
    /// abilities." and "Activated abilities of artifacts can't be activated." say
    /// ([CR 602.5]): "A player can't begin to activate an ability that's prohibited from
    /// being activated." With `mana_abilities` false, mana abilities are the exception; with
    /// it true, they are stopped too.
    ///
    /// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
    ActivateAbilities {
        sources: AbilitySources,
        mana_abilities: bool,
    },
    /// Countering these spells ([CR 701.6a]): "To counter a spell or ability means to cancel
    /// it, removing it from the stack." With [`When::Never`], "that spell can't be
    /// countered". With [`Objects::This`], the rule applies to counter attempts by any
    /// player. With [`Objects::All`] on the stack, the named players control the protected
    /// spells. A spell or ability may still target a protected spell.
    ///
    /// [CR 701.6a]: https://yawgatog.com/resources/magic-rules/#R7016a
    Counter(Objects),
    /// Preventing damage. With `When::Never` for each player, "Damage can't be prevented"
    /// (see [CR 615.12]). This also stops protection from preventing damage. Protection's
    /// targeting restrictions still apply (see [CR 702.16b]).
    ///
    /// [CR 615.12]: https://yawgatog.com/resources/magic-rules/#R61512
    /// [CR 702.16b]: https://yawgatog.com/resources/magic-rules/#R70216b
    PreventDamage,
    /// What casting the spells a filter accepts costs, read of each spell's own
    /// characteristics, as "Noncreature spells cost {1} more to cast." says. It changes the
    /// total cost ([CR 601.2f]): "The total cost is the mana cost or alternative cost (as
    /// determined in rule 601.2b), plus all additional costs and cost increases, and minus
    /// all cost reductions." Made with [`When::AsUsual`]: the spells are cast when they
    /// always may be.
    ///
    /// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
    SpellCosts { spells: Filter, change: SpellCost },
    /// What activating the activated abilities of some sources costs, as "Enchanted
    /// artifact's activated abilities cost {2} less to activate." says
    /// ([`super::AbilityCost`]). Made with [`When::AsUsual`].
    AbilityCosts(super::AbilityCost),
    /// Casting the spells a filter accepts from `from`, or from any zone where it is `None`,
    /// for `cost` rather than their mana costs, as "You may cast spells from your hand without
    /// paying their mana costs." says: an alternative cost ([CR 118.9]): "Some spells have
    /// alternative costs. An alternative cost is a cost listed in a spell's text, or applied to
    /// it from another effect, that its controller may pay rather than paying the spell's mana
    /// cost." So X is 0 (see CR 107.3b), and it is never paid with another alternative cost
    /// (see CR 118.9a). Additional costs and cost increases are still paid. Made with
    /// [`When::AsUsual`] for normal timing, as with Omniscience and Rooftop Storm.
    /// [`When::AsInstant`] allows the cast as though the spell had flash when this
    /// alternative cost is used, as with Aluren.
    ///
    /// [CR 118.9]: https://yawgatog.com/resources/magic-rules/#R1189
    AlternativeCost {
        spells: Filter,
        from: Option<crate::ids::Zone>,
        cost: ManaCost,
    },
    /// The players themselves: what [`PlayerRules`] names, as "your life total can't change and
    /// you gain protection from everything" says. Made with [`When::AsUsual`]: the change is to
    /// the players, not to when they do something.
    Player(PlayerRules),
    /// Spending mana as though it were mana of any color to activate abilities of the
    /// permanents a filter accepts, as "You may spend mana as though it were mana of any color
    /// to activate abilities of creatures you control." says. Made with [`When::AsUsual`]:
    /// colored and hybrid symbols in those activation costs may be paid with mana of any type,
    /// while `{C}` symbols still require colorless mana (see [CR 107.4c]).
    ///
    /// [CR 107.4c]: https://yawgatog.com/resources/magic-rules/#R1074c
    SpendAsAnyColor(Filter),
    /// "All creatures able to block [objects] do so.": each creature able to block one of
    /// these attackers has, for each of them, a requirement to block it ([CR 509.1c]): "The
    /// defending player checks each creature they control to see whether it's affected by
    /// any requirements (effects that say a creature must block, or that it must block if
    /// some condition is met)." Made with [`When::AsUsual`]. Of the creature with the
    /// ability ([`Objects::This`]) or the one its Aura or Equipment is attached to
    /// ([`Objects::AttachedTo`]).
    ///
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    MustBlock(Objects),
    /// "[Objects] must be blocked if able": one requirement for each of these attackers,
    /// obeyed when one or more creatures block it ([CR 509.1c]): "If the number of
    /// requirements that are being obeyed is fewer than the maximum possible number of
    /// requirements that could be obeyed without disobeying any restrictions, the
    /// declaration of blockers is illegal." Made with [`When::AsUsual`], usually by an effect
    /// about its target for a turn.
    ///
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    MustBeBlocked(Objects),
    /// These attackers can be left unblocked or blocked by at least this many creatures
    /// ([CR 509.1b]). Made with [`When::AsUsual`].
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BlockedByAtLeast { attackers: Objects, blockers: u8 },
    /// These blockers can block only attackers accepted by the filter ([CR 509.1b]).
    /// Made with [`When::AsUsual`].
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BlocksOnly {
        blockers: Objects,
        attackers: &'static Filter,
    },
    /// "[Objects] attacks each combat if able": a requirement of each of these creatures
    /// ([CR 508.1d]): "The active player checks each creature they control to see whether
    /// it's affected by any requirements (effects that say a creature attacks if able, or
    /// that it attacks if some condition is met)." Made with [`When::AsUsual`].
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    MustAttack(Objects),
    /// The creature an effect goaded ([CR 701.15b]): "A goaded creature attacks each combat
    /// if able and attacks a player other than the controller of the permanent, spell, or
    /// ability that caused it to be goaded if able." Only [`crate::Effect::Goad`] starts it,
    /// as [`GOADED`], on each creature it goads until the goading player's next turn, so it
    /// names no objects: each effect that started it is about one creature and was made by
    /// one player.
    ///
    /// [CR 701.15b]: https://yawgatog.com/resources/magic-rules/#R70115b
    Goaded,
    /// "[Creatures] can't attack or block alone": a restriction on each of these creatures
    /// as an attacker if `attack`, and as a blocker if `block`, broken when it is the only
    /// creature declared ([CR 508.1c]): "The active player checks each creature they control
    /// to see whether it's affected by any restrictions (effects that say a creature can't
    /// attack, or that it can't attack unless some condition is met)." And blocking
    /// ([CR 509.1b]): "If any restrictions are being disobeyed, the declaration of blockers
    /// is illegal." Made with [`When::AsUsual`].
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    Alone {
        attack: bool,
        block: bool,
        creatures: Objects,
    },
    /// "No more than [n] creatures can attack each combat", and the same of blocking: a
    /// restriction on the declaration as a whole ([CR 508.1c], [CR 509.1b]), at most
    /// `attackers` attackers and at most `blockers` blockers where each is given. Made with
    /// [`When::AsUsual`] for each player.
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    CombatLimit {
        attackers: Option<u8>,
        blockers: Option<u8>,
    },
    /// "Creatures can't attack you unless their controller pays [cost] for each creature they
    /// control that's attacking you": a cost to attack the players it applies to, paid once
    /// for each creature attacking them ([CR 508.1h]): "If any of the chosen creatures require
    /// paying costs to attack, or if any optional costs to attack were chosen, the active
    /// player determines the total cost to attack." A requirement to attack that only paying
    /// it could obey need not be ([CR 508.1d]): "If a creature can't attack unless a player
    /// pays a cost, that player is not required to pay that cost". Made with
    /// [`When::AsUsual`] for "you".
    ///
    /// [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    AttackCost(ManaCost),
    /// "You may play [n] additional lands on each of your turns": more land plays each turn
    /// for the players it applies to ([CR 305.2]): "A player can normally play one land during
    /// their turn; however, continuous effects may increase this number." Each permanent that
    /// makes one adds its `n`, so two that each add one let a player play three lands. Made
    /// with [`When::AsUsual`] for "you", as Exploration, Azusa, Lost but Seeking and Oracle of
    /// Mul Daya say it.
    ///
    /// [CR 305.2]: https://yawgatog.com/resources/magic-rules/#R3052
    ExtraLandPlays(u8),
    /// "You may play lands from your graveyard": lets the players it applies to play land
    /// cards from the named zone using their normal land plays and timing ([CR 116.2a]): "To
    /// play a land, a player puts that land onto the battlefield from the zone it was in
    /// (usually that player's hand)." Made with [`When::AsUsual`] for [`Zone::Graveyard`], as
    /// Crucible of Worlds, Ramunap Excavator, and Icetill Explorer say it, or for
    /// [`Zone::Library`], which means the top card of the library: "You may play lands from
    /// the top of your library", as Augur of Autumn and Courser of Kruphix say it.
    ///
    /// [CR 116.2a]: https://yawgatog.com/resources/magic-rules/#R1162a
    PlayLandsFrom(Zone),
    /// Matching spells can't be cast from these zones (see CR 601.3).
    CastFromZone { zones: ZoneSet, spells: Filter },
    /// Matching cards in these zones can't enter the battlefield (see CR 101.2).
    EnterFromZone { objects: Filter, from: ZoneSet },
    /// "[Objects] attacks [player] this turn if able": a requirement of each of these creatures
    /// ([CR 508.1d]): "The active player checks each creature they control to see whether
    /// it's affected by any requirements (effects that say a creature attacks if able, or
    /// that it attacks if some condition is met)." It is obeyed only by attacking one of the
    /// rule change's `players`, read for the creature's owner as "you": the player who made a
    /// token is its owner ([CR 111.2]), so the copies encore makes must attack an opponent of
    /// the player who activated it (Trove Tracker, Briarblade Adept). Made with
    /// [`When::AsUsual`] by a resolving effect about the creatures it names.
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    /// [CR 111.2]: https://yawgatog.com/resources/magic-rules/#R1112
    AttacksPlayerIfAble(Objects),
    /// "You may cast [filter] spells from the top of your library": the top card of the
    /// library of each player it applies to may be cast if the filter accepts it, with its
    /// normal timing and costs (see CR 601.3). The filter reads the spell's own
    /// characteristics. Made with [`When::AsUsual`], as Augur of Autumn and Vizier of the
    /// Menagerie (creature spells) and Mystic Forge (artifact and colorless nonland spells)
    /// say it.
    CastFromLibraryTop(Filter),
    /// Blocking these attacking creatures, as "This creature can't be blocked." and Kappa
    /// Cannoneer's "It can't be blocked this turn." say ([CR 509.1b]): "The defending player
    /// checks each creature they control to see whether it's affected by any restrictions
    /// (effects that say a creature can't block, or that it can't block unless some condition
    /// is met)." Made with [`When::AsUsual`], as the other combat restrictions are. The players
    /// are the attackers' controller: "you".
    /// Phantom Warrior and Slither Blade have it as a static ability.
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    BeBlocked(Objects),
    /// "[Objects] can't be blocked by creatures with greater power": a restriction on each
    /// creature that would block one of these attackers, compared as blockers are declared
    /// ([CR 509.1b]): "The defending player checks each creature they control to see whether
    /// it's affected by any restrictions". Made with [`When::AsUsual`]. The Ring's emblem says
    /// it of its holder's Ring-bearer, and Prehistoric Pet and Locke, Treasure Hunter of
    /// themselves. Skulk is a keyword with its own check.
    ///
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    NotBlockedByGreaterPower(Objects),
}

impl Governed {
    /// The objects this is about, if it names some: "this creature" of "This creature can't
    /// block.", "target creature" of "Target creature must be blocked this turn if able."
    pub const fn about(&self) -> Option<Objects> {
        match *self {
            Governed::ActivateLoyaltyAbilities(objects)
            | Governed::Block(objects)
            | Governed::UntapInUntapStep(objects)
            | Governed::BlockAnyNumber(objects)
            | Governed::Attack {
                attackers: objects, ..
            }
            | Governed::Counter(objects)
            | Governed::MustBlock(objects)
            | Governed::MustBeBlocked(objects)
            | Governed::BeBlocked(objects)
            | Governed::NotBlockedByGreaterPower(objects)
            | Governed::BlockedByAtLeast {
                attackers: objects, ..
            }
            | Governed::BlocksOnly {
                blockers: objects, ..
            }
            | Governed::MustAttack(objects)
            | Governed::AttacksPlayerIfAble(objects)
            | Governed::Alone {
                creatures: objects, ..
            } => Some(objects),
            Governed::CastSpells(_)
            | Governed::SpellCap { .. }
            | Governed::CastNamed(_)
            | Governed::CastFromZone { .. }
            | Governed::EnterFromZone { .. }
            | Governed::TakeStep(_)
            | Governed::ActivateAbilities { .. }
            | Governed::PreventDamage
            | Governed::SpellCosts { .. }
            | Governed::AbilityCosts(_)
            | Governed::AlternativeCost { .. }
            | Governed::Player(_)
            | Governed::Goaded
            | Governed::CombatLimit { .. }
            | Governed::AttackCost(_)
            | Governed::ExtraLandPlays(_)
            | Governed::PlayLandsFrom(_)
            | Governed::CastFromLibraryTop(_)
            | Governed::SpendAsAnyColor(_) => None,
        }
    }
}

/// How a [`Governed::SpellCosts`] changes a spell's total cost ([CR 601.2f]).
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpellCost {
    /// "Cost {N} more to cast": a cost increase of N generic mana.
    More(u8),
    /// Raises the generic cost by the amount evaluated as the total cost is determined.
    MoreBy(&'static Amount),
    /// "Cost {N} less to cast": a cost reduction, which reduces only generic mana and never
    /// below none ([CR 601.2f]): "If the mana component of the total cost is reduced to
    /// nothing by cost reduction effects, it is considered to be {0}. It can't be reduced to
    /// less than {0}."
    ///
    /// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
    Less(u8),
    /// "Cost {1} less to cast for each [object]": a cost reduction of as much generic mana as
    /// the amount is as the total cost is determined, with the same limits as [`Less`]
    /// ([CR 601.2f]). Read with the object with the ability as "this" and its controller as
    /// "you": of a spell's own ability ([`crate::Ability::affinity`]), the spell and its
    /// caster. Affinity for artifacts, "This spell costs {1} less to cast for each creature on
    /// the battlefield.", and "Creature spells you cast cost {1} less to cast for each +1/+1
    /// counter on this creature." say it.
    ///
    /// [`Less`]: SpellCost::Less
    /// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
    LessBy(&'static Amount),
    /// "Each spell that would cost less than N mana to cast costs N mana to cast": a floor on
    /// the total mana, X counted at its value, applied after every increase and reduction,
    /// as an effect that directly affects the total cost ([CR 601.2f]): "Once the total
    /// cost is determined, any effects that directly affect the total cost are applied."
    /// The difference is generic mana, which any type of mana pays.
    ///
    /// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
    AtLeast(u8),
}

/// Affinity for artifacts ([`crate::Ability::affinity`]): "This spell costs {1} less to cast
/// for each artifact you control."
pub static AFFINITY_FOR_ARTIFACTS: RuleChange =
    RuleChange::costs_less_for_each(&Amount::Count(&Objects::All {
        zone: crate::ids::Zone::Battlefield,
        filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
    }));

/// The sources whose activated abilities a [`Governed::ActivateAbilities`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbilitySources {
    /// Those with a name, wherever they are, as "sources with the chosen name" says.
    Named(Named),
    /// The permanents a filter accepts, read for the controller of the permanent that makes
    /// the change, as "artifacts" in "Activated abilities of artifacts can't be activated."
    /// says. A filter that names a card type without "card", "spell" or "source" means only
    /// permanents ([CR 109.2](https://yawgatog.com/resources/magic-rules/#R1092)): "If a spell
    /// or ability uses a description of an object that includes a card type or subtype, but
    /// doesn't refer to a specific zone or include the word 'card,' 'spell,' 'source,' or
    /// 'scheme,' it means a permanent of that card type or subtype on the battlefield." So an
    /// artifact card's cycling in a hand is not stopped.
    Matching(Filter),
    /// The permanent the Aura or Equipment with the ability is attached to, as "enchanted
    /// artifact" says.
    AttachedTo,
    /// Every source, wherever it is, as "Abilities you activate" says.
    Any,
}

impl AbilitySources {
    /// The sources in words, as a description of a game names them.
    const fn words(self) -> &'static str {
        match self {
            AbilitySources::Named(_) => "sources with a chosen name",
            AbilitySources::Matching(_) => "some permanents",
            AbilitySources::AttachedTo => "the permanent it is attached to",
            AbilitySources::Any => "any source",
        }
    }
}

/// The sources a [`Governed::ActivateAbilities`] or [`Governed::CastNamed`] names, by their
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Named {
    /// Those with the card name the permanent with the ability chose as it entered
    /// ([`Replacement::choose_as_enters`]), read from each source's copiable values: a copy
    /// of a card of that name has it, and a face-down permanent has no name
    /// ([CR 708.2a](https://yawgatog.com/resources/magic-rules/#R7082a)): it "becomes a 2/2
    /// face-down creature with no text, no name, no subtypes, and no mana cost."
    Chosen,
}

/// When a [`RuleChange`] has what it governs done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    /// "Only any time they could cast a sorcery": a restriction, which beats a permission
    /// ([CR 101.2](https://yawgatog.com/resources/magic-rules/#R1012)): "When a rule or
    /// effect allows or directs something to happen, and another effect states that it
    /// can't happen, the 'can't' effect takes precedence."
    OnlyAsSorcery,
    /// "Any time they could cast an instant", "as though it had flash"
    /// ([CR 702.8a](https://yawgatog.com/resources/magic-rules/#R7028a)): "'Flash' means
    /// 'You may play this card any time you could cast an instant.'" A permission.
    AsInstant,
    /// "Can't": never, a restriction that beats any permission (CR 101.2), as "This
    /// creature can't block." is.
    Never,
    /// When the rules already have it done: the change is to something else about it, as a
    /// [`Governed::SpellCosts`] is to what a spell costs.
    AsUsual,
}

impl RuleChange {
    /// The rule can change which X values are legal by capping the spell's mana value.
    pub fn limits_cast_mana_value(&self) -> bool {
        self.when == When::Never
            && matches!(self.what, Governed::CastSpells(filter) if filter.has_cast_mana_value_limit())
    }

    /// "[Spells] [players] cast cost ...": a change to what casting the spells `spells`
    /// accepts costs `players` ([`Governed::SpellCosts`]).
    pub const fn spell_costs(players: Players, spells: Filter, change: SpellCost) -> RuleChange {
        RuleChange {
            players,
            what: Governed::SpellCosts { spells, change },
            when: When::AsUsual,
        }
    }

    /// "[Players] may cast [spells] from [zone] without paying their mana costs": the
    /// alternative cost of no mana a rule gives ([`Governed::AlternativeCost`]), as
    /// Omniscience's "You may cast spells from your hand without paying their mana costs."
    pub const fn cast_without_paying(
        players: Players,
        spells: Filter,
        from: Option<crate::ids::Zone>,
    ) -> RuleChange {
        RuleChange {
            players,
            what: Governed::AlternativeCost {
                spells,
                from,
                cost: ManaCost::NONE,
            },
            when: When::AsUsual,
        }
    }

    /// Lets players cast matching spells as though they had flash when they use this
    /// rule's free alternative cost.
    pub const fn cast_without_paying_as_instant(
        players: Players,
        spells: Filter,
        from: Option<crate::ids::Zone>,
    ) -> RuleChange {
        RuleChange {
            when: When::AsInstant,
            ..Self::cast_without_paying(players, spells, from)
        }
    }

    /// "This spell costs {1} less to cast for each [`count`]": a change to what casting a spell
    /// costs its caster, made by a static ability of the spell itself that works on the stack,
    /// as [`crate::Ability::affinity`] or [`crate::Ability::on_the_stack`] say. Its filter
    /// accepts every spell, since only the spell with the ability reads it.
    pub const fn costs_less_for_each(count: &'static Amount) -> RuleChange {
        RuleChange::spell_costs(Players::You, Filter::Any, SpellCost::LessBy(count))
    }

    /// The change in words, said of who it applies to, as in "player 1 casting sorceries
    /// as though they had flash": how a description of a game names it, as a save's record
    /// of what a checkpoint would lose does.
    #[allow(clippy::too_many_lines)] // One arm per rule a card may change.
    pub fn words(&self) -> String {
        match (self.what, self.when) {
            (
                Governed::SpellCap {
                    spells: filter,
                    limit,
                },
                _,
            ) => {
                format!("casting at most {limit} {} each turn", spells(filter))
            }
            (Governed::CastSpells(filter), When::OnlyAsSorcery) => {
                format!(
                    "casting {} only when they could cast a sorcery",
                    spells(filter)
                )
            }
            (Governed::CastSpells(filter), When::AsInstant) => {
                format!("casting {} as though they had flash", spells(filter))
            }
            (Governed::ActivateLoyaltyAbilities(_), When::OnlyAsSorcery) => {
                "with loyalty abilities to activate only as a sorcery".to_owned()
            }
            (Governed::ActivateLoyaltyAbilities(_), When::AsInstant) => {
                "with loyalty abilities to activate at instant speed".to_owned()
            }
            (Governed::CastSpells(filter), When::Never) => {
                format!("unable to cast {}", spells(filter))
            }
            (Governed::ActivateLoyaltyAbilities(_), When::Never) => {
                "with loyalty abilities that can't be activated".to_owned()
            }
            (Governed::UntapInUntapStep(_), _) => {
                "with permanents that don't untap during their untap step".to_owned()
            }
            (Governed::BlockAnyNumber(_), _) => {
                "with creatures that can block any number of creatures".to_owned()
            }
            (Governed::Block(_), When::Never) => "with creatures that can't block".to_owned(),
            (Governed::Block(_), When::OnlyAsSorcery | When::AsInstant) => {
                "with creatures that block at a changed time".to_owned()
            }
            (Governed::Attack { .. }, When::Never) => {
                "with creatures that can't attack, or only some players".to_owned()
            }
            (Governed::Attack { .. }, When::OnlyAsSorcery | When::AsInstant) => {
                "with creatures that attack at a changed time".to_owned()
            }
            (Governed::ActivateAbilities { sources, .. }, When::Never) => {
                format!("unable to activate the abilities of {}", sources.words())
            }
            (Governed::ActivateAbilities { .. }, When::OnlyAsSorcery | When::AsInstant) => {
                "with abilities of named sources to activate at a changed time".to_owned()
            }
            (Governed::CastFromZone { spells: filter, .. }, _) => {
                format!("unable to cast {} from certain zones", spells(filter))
            }
            (Governed::EnterFromZone { .. }, _) => {
                "with cards that can't enter the battlefield from certain zones".to_owned()
            }
            (Governed::CastNamed(_), When::Never | When::OnlyAsSorcery | When::AsInstant) => {
                "restricted in casting spells with a chosen name".to_owned()
            }
            (Governed::Counter(_), When::Never) => {
                "with a spell that can't be countered".to_owned()
            }
            (Governed::Counter(_), When::OnlyAsSorcery | When::AsInstant) => {
                "with a spell countered at a changed time".to_owned()
            }
            (
                Governed::SpellCosts {
                    spells: filter,
                    change,
                },
                _,
            ) => cost_words(spells(filter), change),
            (Governed::AbilityCosts(cost), _) => format!(
                "paying {} less to activate the abilities of {}",
                cost.less,
                cost.sources.words()
            ),
            (Governed::AlternativeCost { spells: filter, .. }, _) => {
                format!("casting {} for an alternative cost", spells(filter))
            }
            (Governed::PreventDamage, _) => "unable to prevent damage".to_owned(),
            (Governed::Player(changes), _) => player_words(changes),
            (
                what @ (Governed::MustBlock(_)
                | Governed::MustBeBlocked(_)
                | Governed::BeBlocked(_)
                | Governed::NotBlockedByGreaterPower(_)
                | Governed::BlockedByAtLeast { .. }
                | Governed::BlocksOnly { .. }
                | Governed::MustAttack(_)
                | Governed::AttacksPlayerIfAble(_)
                | Governed::Goaded
                | Governed::Alone { .. }
                | Governed::CombatLimit { .. }
                | Governed::AttackCost(_)),
                _,
            ) => combat_words(what),
            (Governed::TakeStep(step), When::Never) => format!("skipping their {step:?} steps"),
            (Governed::TakeStep(step), When::OnlyAsSorcery | When::AsInstant) => {
                format!("taking their {step:?} steps at a changed time")
            }
            (Governed::ExtraLandPlays(n), _) => {
                format!("able to play {n} additional lands each turn")
            }
            (Governed::PlayLandsFrom(zone), _) => {
                format!("able to play lands from their {zone:?}")
            }
            (Governed::CastFromLibraryTop(filter), _) => {
                format!(
                    "able to cast {} from the top of their library",
                    spells(filter)
                )
            }
            (Governed::SpendAsAnyColor(_), _) => {
                "spending mana as though it were mana of any color to activate some abilities"
                    .to_owned()
            }
            (_, When::AsUsual) => "with a rule changed in no way".to_owned(),
        }
    }
}

fn cost_words(spells: &str, change: SpellCost) -> String {
    match change {
        SpellCost::More(n) => format!("paying {n} more for {spells}"),
        SpellCost::Less(n) => format!("paying {n} less for {spells}"),
        SpellCost::MoreBy(_) => format!("paying more for {spells} by a count"),
        SpellCost::LessBy(_) => format!("paying less for {spells} by a count"),
        SpellCost::AtLeast(n) => format!("paying at least {n} for {spells}"),
    }
}

/// [`RuleChange::words`] of the rules that apply to the player directly.
fn player_words(changes: PlayerRules) -> String {
    if changes == PlayerRules::ONE_DRAW_EACH_TURN {
        return "unable to draw more than one card each turn".to_owned();
    }
    let mut rules = Vec::new();
    for (rule, words) in [
        (PlayerRules::NO_MAXIMUM_HAND_SIZE, "no maximum hand size"),
        (
            PlayerRules::ONE_DRAW_EACH_TURN,
            "a limit of one draw each turn",
        ),
        (
            PlayerRules::LIFE_CANT_CHANGE,
            "a life total that can't change",
        ),
        (
            PlayerRules::PROTECTION_FROM_EVERYTHING,
            "protection from everything",
        ),
        (PlayerRules::HEXPROOF, "hexproof"),
    ] {
        if changes.contains(rule) {
            rules.push(words.to_owned());
        }
    }
    let colors = changes.hexproof_colors();
    if !colors.is_empty() {
        rules.push(crate::render::words::hexproof_from(colors));
    }
    if rules.is_empty() {
        "with no change to themselves".to_owned()
    } else {
        format!("with {}", crate::render::words::list(&rules, "and"))
    }
}

/// [`RuleChange::words`] of a combat requirement, restriction or cost to attack.
fn combat_words(what: Governed) -> String {
    match what {
        Governed::MustBlock(_) => {
            "with creatures that all creatures able to block must block".to_owned()
        }
        Governed::MustBeBlocked(_) => "with creatures that must be blocked if able".to_owned(),
        Governed::BeBlocked(_) => "with creatures that can't be blocked".to_owned(),
        Governed::BlockedByAtLeast { blockers, .. } => {
            format!("with creatures that can't be blocked by fewer than {blockers} creatures")
        }
        Governed::BlocksOnly { .. } => {
            "with creatures restricted in what they can block".to_owned()
        }
        Governed::MustAttack(_) => "with creatures that attack each combat if able".to_owned(),
        Governed::AttacksPlayerIfAble(_) => {
            "with creatures that attack a player this turn if able".to_owned()
        }
        Governed::Goaded => "with goaded creatures".to_owned(),
        Governed::Alone { .. } => "with creatures that can't attack or block alone".to_owned(),
        Governed::CombatLimit {
            attackers,
            blockers,
        } => {
            let limit = |n: Option<u8>, verb| n.map(|n| format!("at most {n} {verb}")).into_iter();
            let limits: Vec<String> = limit(attackers, "attacking")
                .chain(limit(blockers, "blocking"))
                .collect();
            format!("with {} creatures each combat", limits.join(" and "))
        }
        Governed::AttackCost(cost) => {
            format!("attacked only by creatures whose controller pays {cost:?} for each")
        }
        Governed::CastSpells(_)
        | Governed::SpellCap { .. }
        | Governed::CastNamed(_)
        | Governed::CastFromZone { .. }
        | Governed::EnterFromZone { .. }
        | Governed::TakeStep(_)
        | Governed::ActivateLoyaltyAbilities(_)
        | Governed::Block(_)
        | Governed::UntapInUntapStep(_)
        | Governed::BlockAnyNumber(_)
        | Governed::Attack { .. }
        | Governed::ActivateAbilities { .. }
        | Governed::Counter(_)
        | Governed::PreventDamage
        | Governed::SpellCosts { .. }
        | Governed::AbilityCosts(_)
        | Governed::AlternativeCost { .. }
        | Governed::Player(_)
        | Governed::ExtraLandPlays(_)
        | Governed::PlayLandsFrom(_)
        | Governed::CastFromLibraryTop(_)
        | Governed::SpendAsAnyColor(_) => unreachable!("a combat rule"),
    }
}

/// The spells a filter accepts, in a word or two.
fn spells(filter: Filter) -> &'static str {
    match filter {
        Filter::Any => "spells",
        Filter::Types(types) if types == Types::SORCERY => "sorceries",
        Filter::Types(types) if types == Types::INSTANT => "instants",
        Filter::Types(types) if types == Types::CREATURE => "creature spells",
        Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::All(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_) => "some spells",
    }
}
