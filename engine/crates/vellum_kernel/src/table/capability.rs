//! [`Capability`]: what a game's cards may make the stores keep.
//!
//! Implements: none. Records which game mechanics the current card pool can use.

use vellum_card::Face;

#[cfg(doc)]
use crate::static_ability::Inputs;
#[cfg(doc)]
use vellum_card::{Amount, Condition, Draws, Effect, Modification, Objects};

mod body;
mod face;
mod facts;
mod set;

pub use set::Capabilities;

use crate::event::{EventKind, Listens};
use crate::rule_changes::Rules;

impl super::GameTable {
    /// Whether rules can change the cost or legality of a spell when its caster chooses X.
    #[inline]
    pub fn rules_can_change_x_options(&self) -> bool {
        self.rule_changes.changes_x_options
    }
}

/// Something a game's cards may make the stores keep (architecture §6.4, the crate's
/// contract, "Stores"), found once per game from every face of every card it can contain.
/// What no card of a game can need is not kept in it and costs it one AND.
///
/// The kinds of continuous effect have no bit here: the Effects store knows exactly which
/// are live ([`crate::effects`]), which a table could only bound, since a Rust body is
/// opaque to it. These are what no live entry can say: whether to keep a count nothing has
/// yet read. Whether a static ability changes a rule for players is no capability of the
/// game either: it is a bit of each card's replacement mask ([`crate::event::Replaces::PLAYER_RULE_CHANGE`]),
/// which says it of the permanents on the battlefield now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Capability {
    /// A card reads whether a permanent entered the battlefield this turn, so that is
    /// tracked.
    EnteredThisTurn,
    /// A card has a loyalty ability, so whether one of a permanent's was activated this turn is
    /// tracked (see [CR 606.3]): "A player may activate a loyalty ability of a permanent
    /// they control any time they have priority and the stack is empty during a main phase of their
    /// turn, but only if no player has previously activated a loyalty ability of that permanent
    /// that turn."
    ///
    /// [CR 606.3]: https://yawgatog.com/resources/magic-rules/#R6063
    LoyaltyActivated,
    /// A card reads how many spells a player cast this turn
    /// ([`Amount::SpellsCast`]), so that is counted for each player.
    SpellsCast,
    /// A card reads how many cards a player drew this turn ([`Amount::CardsDrawn`]), so that
    /// is counted for each player.
    CardsDrawn,
    /// A card asks whether a player has drawn the first card of their draw step this turn
    /// ([`Condition::DrewInDrawStep`]), or triggers on or replaces every draw but that one
    /// ([`Draws::ExceptFirstInDrawStep`]). Count each card drawn in a player's own draw step.
    DrewInDrawStep,
    /// A card grants another permanent an ability, so the abilities an object has
    /// ([`crate::State::abilities`]) include those its layer results say it was granted.
    Grants,
    /// A card grants another permanent a static ability with a continuous effect, so the
    /// layers may find an ability in layer 6 whose effect belongs to an earlier layer, and
    /// run once more with it present (`vellum_rules`' `layers`).
    GrantsLayerEffect,
    /// A card's static ability reads as the layers apply something no layer writes
    /// ([`Inputs`]), so the recompute finds what the permanents on the battlefield read.
    LayerInputs,
    /// A card has dredge ([`vellum_card::Replacement::dredge`]), a replacement of draws that
    /// works from a graveyard, so a draw looks there for one.
    Dredge,
    /// A card chooses a value as it enters ([`vellum_card::Replacement::choose_as_enters`]),
    /// may enter as a copy of a permanent it chooses
    /// ([`vellum_card::Replacement::enter_as_copy`]), enters only if its controller pays a
    /// cost ([`vellum_card::Replacement::enters_unless`]), or is an Aura, which chooses what it
    /// enchants as it enters other than as a resolving Aura spell (see CR 303.4f): a choice that
    /// may come up wherever a permanent enters, so every resolution runs where it can pause for
    /// it (`vellum_rules`' `resolve`).
    ChoosesAsEnters,
    /// A card's static ability affects objects in every zone
    /// ([`vellum_card::Objects::Everywhere`]), so the recompute lists such effects for the
    /// reads of characteristics off the battlefield ([`crate::query::zone_characteristics`]).
    ReachesElsewhere,
    /// A card has a mana ability whose mana is restricted ([`vellum_card::Ability::spend`]),
    /// so pools may hold mana that remembers ([`crate::mana_memory`]) and the mana solver
    /// looks for it.
    RemembersMana,
    /// A card has a characteristic-defining ability that defines its power or toughness
    /// ([`vellum_card::Modification::SetPower`], [`vellum_card::Modification::SetPt`]), which
    /// works in every zone, so a read of the power of an object off the battlefield looks for
    /// one ([`crate::query::defined_power`]).
    DefinesPt,
    /// A card has delve, convoke or improvise ([`vellum_card::Keywords::DELVE`],
    /// [`vellum_card::Keywords::CONVOKE`], [`vellum_card::Keywords::IMPROVISE`]), so paying a
    /// spell's mana looks for objects to pay with instead (cards in its caster's graveyard,
    /// creatures or artifacts they control), and whether a spell is castable counts them.
    PaysWithObjects,
    /// A card's copy exception gives a triggered ability ([`vellum_card::CopyChange::Has`]),
    /// which a permanent whose copiable values carry the exception has on no face of its
    /// definition, so trigger matching looks at the exceptions of copies (`vellum_rules`'
    /// `trigger`).
    GivesTriggers,
    /// An ability copies its spell ([`Effect::CopySpell`] of [`Objects::This`]) or reads its
    /// mana value from the stack. A spell that leaves while such an ability waits or is on
    /// the stack keeps the information the ability uses
    /// ([`crate::last_known::DepartedSpell`]).
    ReadsDepartedSpell,
    /// A card has mutate ([`vellum_card::CastingOption::Mutate`]), so a permanent may be made
    /// of several cards, and has the abilities of the faces of the cards under its top one
    /// ([`crate::query::Copiable::merged_faces`]), whose triggered abilities trigger matching
    /// looks for apart (`vellum_rules`' `trigger`).
    Merges,
    /// A card has a mana ability activated only as an instant ([`crate::table::is_instant_mana`]),
    /// so a priority decision looks for one to offer on its own.
    InstantMana,
    /// A card has an activated ability that works in a graveyard or in exile
    /// ([`vellum_card::Ability::in_zones`]), so priority decisions also look in those zones.
    ActivatesFromGraveyardOrExile,
    /// A card can change the sequence of steps or phases in a turn.
    TurnStructure,
    /// A mana ability can ask a question while a spell's costs are paid. Resolutions run
    /// on a copy so that such a question can pause from inside a payment.
    ManaAbilityChoices,
    /// A card can be cast face down for morph.
    Morph,
    /// The game may have a Saga or an ability with a chapter symbol.
    Saga,
    /// An Aura may be attached to a player.
    PlayerAttachments,
    /// An Equipment or a player attachment can become unattached, or a Role can be put into
    /// the graveyard by a later Role of the same player on the same permanent.
    AttachmentStateChecks,
    /// A split card or a self-static ability can change characteristics off the battlefield.
    /// Keep this at the bit the zone queries used for split cards so their masks stay the same.
    OtherZoneCharacteristics,
    /// A card is split ([`Capability::Split`]) or has mutate ([`Capability::Merges`]), so an
    /// object may have the abilities of a face besides its face up, which
    /// [`crate::State::abilities`] looks up out of line. It is one bit so that making that
    /// iterator, which every game does often, tests one bit: two bits that are not adjacent
    /// take one more instruction on ARM64.
    OtherFaceAbilities,
    /// A card has two halves with combined characteristics off the stack.
    Split,
    /// A spell can require moving a permanent as part of its casting cost.
    MovesPermanentToCast,
    /// A card can be cast from its owner's library while they search it.
    CastWhileSearching,
    /// A cast trigger reads the card types of the spell that caused it to trigger.
    ReadsDepartedTriggeringSpell,
    /// A card has banding or "bands with other", so combat can declare attacking bands and
    /// change who assigns damage.
    Banding,
    /// A permanent can enter prepared and make a spell copy in exile.
    Preparation,
    /// A card reads whether a permanent was declared as an attacker this turn.
    AttackedThisTurn,
    /// A card asks whether a permanent was a spell its controller cast
    /// ([`Condition::Cast`]), so a permanent that was remembers it
    /// ([`crate::Memo::Cast`]).
    RemembersCast,
    /// A card's target filter compares with the power of its source
    /// ([`vellum_card::Filter::ManaValueAtMostPower`], [`vellum_card::Filter::PowerLessThanThis`]),
    /// so choosing and checking targets reads
    /// that power.
    ReadsSourcePower,
    /// An activated ability's effect reads the mana spent on its X
    /// ([`Effect::MayCast`] with `within_x`), so paying an ability's cost records it on the
    /// ability's stack entry ([`crate::state::SpentMana`]).
    SpentOnX,
    /// A card has a companion ability ([`vellum_card::Ability::companion`]), so the game asks
    /// before the mulligans whether a player reveals a companion, and offers a revealed
    /// companion's special action at priority.
    Companion,
    /// A card lets its controller cast a spell from their graveyard once each turn
    /// ([`vellum_card::Ability::cast_from_graveyard_each_turn`]), so priority decisions look in
    /// graveyards for spells it permits and the permanents remember using it.
    CastsFromGraveyard,
    /// A card chooses a value as it enters ([`vellum_card::Replacement::choose_as_enters`]),
    /// may enter as a copy of a permanent it chooses
    /// ([`vellum_card::Replacement::enter_as_copy`]) or enters only if its controller pays a
    /// cost ([`vellum_card::Replacement::enters_unless`]). A permanent spell whose face has such a
    /// replacement then asks as it resolves, so `vellum_rules`' `resolve` reads the face of
    /// each resolving permanent spell, and runs those that ask where they can pause. An Aura
    /// alone sets [`Capability::ChoosesAsEnters`] but not this one: a resolving Aura spell
    /// chooses nothing (see CR 303.4f), so only a body that puts a permanent onto the
    /// battlefield may ask.
    ChoosesAsSpellResolves,
    /// A mana ability sacrifices its source without {T}, or a face has both a mana ability
    /// that sacrifices it and one that taps it. The mana solver checks which costs the
    /// permanent can pay now and plans either activation when both are available.
    SacrificeAlternative,
    /// A card asks whether a player declared an attacker this turn
    /// ([`Condition::AttackedThisTurn`]), so each attacker declared is counted for its player.
    AttackersDeclared,
    /// A card has a static ability that changes control ([`Modification::Control`]), as
    /// Control Magic's "You control enchanted creature", so the permanents whose controller
    /// the layers change are found at each state-based action check
    /// ([`crate::State::note_control_changes`]).
    StaticControl,
    /// A card has a priced mana ability ([`crate::table::is_priced`]): one whose cost has mana
    /// or a part that chooses what pays it. The mana solver plans such abilities in sequence,
    /// each paying its price from the mana in the pool as it then stands, on a path of its own
    /// (`vellum_rules`' `mana::rich`).
    PricedMana,
    /// A card changes what a source makes, or has a mana ability whose product one
    /// [`vellum_card::ManaSet`] cannot say: several terms, as "Add {W}{U}.", or an amount that
    /// counts, as "Add {B} for each Swamp you control." ([`vellum_card::Ability::product`]).
    /// The mana solver then plans with what each source makes on the same path as for
    /// [`Capability::PricedMana`].
    ManaChanges,
    /// A card has a state trigger (see CR 603.8) that may begin to hold with nothing that
    /// marks the layer results stale: its condition is not [`crate::static_ability::watched`],
    /// it has an intervening "if" or a designation its condition does not say, or a card
    /// grants it. `vellum_rules`' `match_states` then reads every state trigger at every
    /// state-based check, rather than only after the layer results were stored.
    UnwatchedStateTrigger,
    /// A card has a combat requirement or restriction, or a cost to attack
    /// ([`crate::rule_changes::RuleKind::is_combat`]), as "All creatures able to block this
    /// creature do so." is, so the declarations of attackers and blockers ask which are in
    /// force (`vellum_rules`' `combat_rules_on` and `combat_rules_for`). Menace and the
    /// keywords in [`vellum_card::Keywords::DECLARATION_RULES`] (defender, fear, intimidate,
    /// skulk, horsemanship) set it too, as a face has or grants them. Without it the
    /// declarations ask nothing more than this one test (see [CR 508.1d], see [CR 509.1c]).
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    CombatRequirements,
    /// A card grants another permanent a plain mana ability ([`crate::table::is_simple`]), or
    /// lends it the activated abilities of other cards ([`vellum_card::Modification::Lend`]),
    /// which may be mana abilities, so the layers note when any such row of the table of
    /// grants is in effect for [`crate::State::makes_card_mana`].
    GrantsMana,
    /// A card reads [`vellum_card::Objects::Convoked`], the creatures that convoked a spell
    /// (see [CR 702.51a]). Without it, tapping a creature for convoke writes no memo and
    /// resolving a spell re-points none.
    ///
    /// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
    ReadsConvokers,
    /// A paid casting option creates a delayed ability as its spell becomes a permanent.
    CastResolutionTriggers,
    /// A card grants another permanent a triggered ability
    /// ([`crate::listener::granted_kind`]), so trigger matching also reads, for each
    /// permanent, the rows of the table of grants it has (`vellum_rules`' `trigger`), for the
    /// kinds those abilities listen to ([`super::GameTable::listens_granted`]).
    GrantsTriggers,
    /// A card has a dies, leaves-the-battlefield or leaves-a-graveyard trigger, which is
    /// matched before the objects move (see CR 603.10a).
    LooksBackOnLeaving,
    /// An ability can create a token copy of its own source, so a departing source
    /// keeps its copiable values while that ability is waiting or on the stack
    /// ([`crate::State::record_last_known`]).
    CopiesPermanentSource,
    /// A face, token or ability can give an object deathtouch.
    Deathtouch,
    /// A card can put a keyword counter on an object, so the layers apply its keyword.
    KeywordCounters,
    /// A card gives, counts or spends a player's counters.
    PlayerCounters,
    /// A spell has modes chosen as it is cast (see CR 601.2b).
    ModalSpells,
    /// A face, token or ability can give a permanent shroud.
    Shroud,
    /// An ability has a damage division that can require announcing shares.
    DividesDamage,
    /// A "blocks" ability can trigger or banding can spread blocks after requirements.
    BlockDeclarationRules,
    /// A card may cast itself from a graveyard, including with escape or flashback,
    /// so priority decisions look in graveyards for casts.
    GraveyardCasts,
    /// A face or a copy exception gives an object a characteristic-defining color ability.
    DefinesColor,
    /// A card has an ability that acts from an opening hand
    /// ([`vellum_card::Ability::opening_hand`], see CR 103.6), so the game asks each player
    /// about their opening hand before the first turn.
    OpeningHand,
    /// A card reads which cards were drawn this turn, so a card is marked as it is drawn.
    DrawnMemo,
    /// A card has miracle (see CR 702.94a), so a player's first draw of a turn asks whether
    /// to cast it.
    Miracle,
    /// A card has a mana ability that works from its owner's hand, so the mana solver looks
    /// in the payer's hand for sources.
    HandMana,
    /// A card has Phyrexian mana in a cost, so casting asks how much of it is paid with life.
    Phyrexian,
    /// A card reads the number of colors of mana spent to cast its spell, so a spell
    /// remembers them.
    ColorsSpent,
    /// A card has ninjutsu, or another ability that puts a card onto the battlefield attacking
    /// what the creature its cost returned was attacking, so paying that cost has the card
    /// remember what the creature attacked ([`crate::State::remember_cost_attacked`]).
    Ninjutsu,
    /// A card can put a stun counter on a permanent, so untapping reads stun counters.
    Stun,
    /// A face, token or ability can give a permanent hexproof, so targeting reads it.
    Hexproof,
    /// A card reads the life a player lost this turn, so that count is tracked.
    LifeLost,
    /// A face has protection from a class of source, such as from colored spells, so
    /// protection reads the permanent's printed face.
    ClassProtection,
    /// A card can make a player the monarch, give them the initiative or make them venture,
    /// so the store of what is marked on a player is written.
    PlayerMarks,
    /// A card can make a player venture into a dungeon, so the dungeon's rooms trigger and a
    /// finished dungeon is removed.
    Dungeons,
    /// A card has a static ability that lets players cast spells for an alternative cost,
    /// such as without paying their mana costs, so casting offers that way.
    AlternativeCostRule,
    /// A spell has a rule that reduces its own cost, such as affinity, so casting reads the
    /// spell's own face for it.
    SelfCostReduction,
    /// A card creates an emblem with a static ability, so the layers and player rules read
    /// each player's emblems.
    EmblemStatics,
    /// A cast trigger's spell compares its mana value with an amount
    /// ([`vellum_card::Filter::ManaValueIs`]), as Chalice of the Void's "a spell with mana value
    /// equal to the number of charge counters on this artifact", so matching a cast reads that
    /// amount for the ability's source.
    ManaValueAmount,
    /// A triggered ability names the controller of the object it triggered on ([`vellum_card::Players::ControllerOf`] of
    /// [`vellum_card::Objects::TriggeredOn`]), as the monarch's "its controller becomes the
    /// monarch" does, or reads that object's power or toughness, as evolve's "if that
    /// creature's power is greater" does, so that object keeps its last-known information if
    /// it leaves the battlefield while the ability waits or is on the stack
    /// ([`crate::State::record_last_known`]).
    ReadsTriggeringController,
    /// A filter compares names with another object's ([`vellum_card::Filter::SameNameAs`]) or
    /// with a chosen name ([`vellum_card::Filter::HasChosenName`]), as Surgical Extraction's
    /// "cards with the same name as that card", so the interpreter reads names in a filter.
    SameName,
    /// A card asks whether a player has cast a spell this game, as Once Upon a Time's "If this
    /// spell is the first spell you've cast this game", so the Trackers store keeps a flag of
    /// each player's that the turn does not clear ([`crate::trackers::GameFlag`]).
    SpellsCastThisGame,
    /// A card reads whether a player cast a noncreature spell this turn, as Deafening
    /// Silence's "Each player can't cast more than one noncreature spell each turn", so the
    /// Trackers store keeps a flag of each player's for the turn
    /// ([`crate::trackers::TurnFlag::NoncreatureSpellCast`]).
    NoncreatureSpellsCast,
    /// A card asks whether a permanent a player controlled left the battlefield this turn, as
    /// revolt and Fatal Push do, so the Trackers store keeps a flag of each player's for the
    /// turn ([`crate::trackers::TurnFlag::LeftBattlefield`]).
    LeftBattlefield,
    /// An activated ability can be activated only once each turn, so a permanent remembers
    /// which of its abilities were activated this turn.
    AbilityUsedThisTurn,
    /// A trigger fires once for a batch of cards put into a zone at the same time, as "Whenever
    /// one or more cards are put into exile from your library", so zone moves are gathered
    /// into batches before triggers are matched.
    BatchedZoneTriggers,
    /// A card reads how much mana was spent to cast its spell, so a spell remembers the amount.
    ManaSpent,
    /// A card reads the mana spent on any spell, not only its own, as a trigger on "a spell
    /// cast with mana spent from" a source, so each cast records what paid for it.
    ManaSpentOnAnySpell,
    /// A spell has replicate (see CR 702.56a), so casting asks how many times its replicate
    /// cost is paid, and a cast trigger copies the spell that many times.
    Replicate,
    /// An activated ability costs less to activate by an amount the game reads, or a static
    /// ability makes other sources' activated abilities cost less, so paying an ability's cost
    /// reads that reduction.
    AbilityCostReduction,
    /// A spell forbids spending mana to cast it, so its total cost must be payable
    /// without mana from the caster's pool or sources.
    CantSpendMana,
    /// A face, token or ability can give a creature shadow (see CR 702.28b), so blocking
    /// reads it.
    Shadow,
    /// A card reads the colors of the spells a player cast this turn, as Veil of Summer's "if
    /// an opponent cast a blue or black spell this turn", so the Trackers store keeps the
    /// colors cast by each player for the turn.
    SpellColorsCast,
    /// A card has a static ability that works only while the card is in a zone other than the
    /// battlefield, so the zones off the battlefield are read for such abilities.
    OffBattlefieldSelfStatic,
    /// A spell's modes each have a cost of their own to choose, so casting adds the costs of
    /// the chosen modes to the total cost.
    CostedModes,
    /// A cast restriction compares the spell's mana value with a limit, so the casting
    /// options check that limit for each proposed X.
    DynamicCastLimit,
    /// A card has ascend (see CR 702.131a), so a player who controls ten or more permanents
    /// gets the city's blessing.
    Ascend,
    /// A card reads whether a player gained life this turn, so the Trackers store keeps a flag
    /// of each player's for the turn ([`crate::trackers::TurnFlag::LifeGained`]).
    LifeGained,
    /// A card stops the mana abilities of the permanents a filter accepts, as "Activated
    /// abilities of artifacts can't be activated." does ([`crate::rule_changes::RuleKind::CantActivateMana`]),
    /// so each search for mana sources asks which permanents it stops. Its test is folded into
    /// the one a search makes already, so a game without such a card asks nothing more.
    ManaLocks,
    /// An ability changes or reads a permanent's Class level or solved designation.
    DesignatedAbilities,
    /// Any card reads how many spells were cast this turn or whether a spell was cast.
    TracksSpellCasts,
    /// A mana production event may need its controller to choose a replacement effect.
    ManaReplacementOrder,
    /// A mana change can affect a tap whose original product is one mana.
    ManaChangesOne,
    /// An activated ability can require sacrificing a chosen permanent after mana payment.
    ActivationSacrifice,
    /// State triggers, Ascend, static control changes, completed dungeons, effects that end
    /// on a change of control, day and night, or a player's first speed must be checked before
    /// the usual state-based actions.
    BeforeStateActions,
    /// Gaining life may be prevented by a player rule or tracked for a condition.
    LifeGainRules,
    /// An effect or ability can stop a permanent from untapping in its controller's next
    /// untap step (`vellum_card`'s `Effect::SkipNextUntap`), so the untap step reads the
    /// permanents' marks ([`crate::memos::ObjectMarks::SKIPS_NEXT_UNTAP`]).
    SkipsUntap,
    /// A card can put a shield or finality counter on a permanent, so damage to and
    /// destruction of a permanent read its shield counters, and a permanent going to a
    /// graveyard from the battlefield reads its finality counters.
    CounterReplacements,
    /// A face has or grants infect, wither or toxic, so dealing damage reads those of its
    /// source: damage from a source with infect or wither puts -1/-1 counters on a creature,
    /// damage from one with infect gives a player poison counters, and combat damage from one
    /// with toxic gives poison counters too. A face with infect or wither also sets
    /// [`Capability::CounterAnnihilation`], whose state-based action removes the -1/-1
    /// counters such damage puts on a creature in pairs with its +1/+1 counters (see
    /// CR 704.5q).
    DamageKeywords,
    /// A face has split second, a static ability that works while its spell is on the stack,
    /// so priority and activation read the spells on the stack for it.
    StackStatics,
    /// A face has splice, so casting an Arcane spell looks in its caster's hand for cards
    /// with splice.
    Splice,
    /// A face has echo, so a permanent with echo that enters the battlefield or changes
    /// control is marked as owing its echo cost
    /// ([`crate::memos::ObjectMarks::ECHO_DUE`]).
    Echo,
    /// A card asks whether a player was dealt damage this turn, as bloodthirst does, so damage
    /// to a player sets a flag of theirs for the turn
    /// ([`crate::trackers::TurnFlag::DealtDamage`]).
    DealtDamageThisTurn,
    /// A face has a choice its controller makes as it attacks, as exert does, so declaring
    /// attackers asks it for each attacker with one.
    AttackChoices,
    /// A face has daybound or nightbound, or makes it day or night, so the beginning of each
    /// turn reads and changes day and night, and permanents with daybound or nightbound
    /// transform.
    DayNight,
    /// The game may have a battle, so attack declarations offer battles as what to attack,
    /// damage to a battle removes defense counters, and the battles' state-based actions are
    /// checked.
    Battles,
    /// A face has start your engines, so a player losing life during an opponent's turn can
    /// raise that opponent's speed, which sets a flag of theirs for the turn
    /// ([`crate::trackers::TurnFlag::SpeedIncreased`]).
    Speed,
    /// A face places -1/-1 counters, as persist and wither do, so a permanent may hold both
    /// +1/+1 and -1/-1 counters, and the state-based action that removes them in pairs is
    /// checked (see CR 704.5q).
    CounterAnnihilation,
    /// A face lets a player look at the top card of their library any time, play lands from
    /// it or cast spells from it, so the engine marks that card known as decisions are built
    /// and the land plays and casts at priority look at it.
    LibraryTop,
    /// An effect lasts until its controller loses control of the spell or the permanent it
    /// becomes, as suspend's haste does (`vellum_card`'s `Duration::WhileControlled`), so the
    /// state-based checks end such an effect once its object's controller changes
    /// ([`crate::State::end_lost_control`]). A card that makes the Ring tempt a player sets it
    /// too, for a Ring-bearer stops being one in the same way
    /// ([`crate::State::end_lost_ring_bearers`]).
    EndsOnLostControl,
    /// A face has soulbond, so creatures can be paired, and the state-based checks end a pair
    /// that is broken ([`crate::State::end_broken_pairs`]).
    Soulbond,
    /// A cost has a choice of costs ([`vellum_card::CostPart::OneOf`]), as "blight 2 or pay
    /// {1}" and forage are, so casting and activating ask which alternative is paid before the
    /// total cost is found.
    CostChoices,
    /// An activated ability's effect reads what its cost took (`vellum_card`'s
    /// `Objects::Paid`), as station's "the tapped creature's power" and "the sacrificed
    /// creature's toughness" do, so a permanent such an ability's stack entry names keeps its
    /// last-known information as it leaves the battlefield.
    ReadsPaid,
    /// An ability asks whether a permanent is saddled (`vellum_card`'s `Filter::Saddled`), as
    /// Caustic Bronco's attack trigger does of itself, so a saddled permanent that an ability
    /// waiting or on the stack has as its source keeps its last-known information as it leaves
    /// the battlefield.
    ReadsSaddled,
}

const _: () = assert!((Capability::ReadsSaddled as u32) < Capabilities::BITS);

pub(super) fn before_state_actions(capabilities: Capabilities, listens: Listens) -> Capabilities {
    let special = Capability::Ascend.bit()
        | Capability::StaticControl.bit()
        | Capability::Dungeons.bit()
        | Capability::CounterAnnihilation.bit()
        | Capability::EndsOnLostControl.bit()
        | Capability::Soulbond.bit()
        | Capability::DayNight.bit()
        | Capability::Speed.bit();
    Capabilities::when(
        listens.hears(EventKind::State) || capabilities.intersects(special),
        Capability::BeforeStateActions,
    )
}

pub(super) fn life_gain_rules(capabilities: Capabilities, player_rules: Rules) -> Capabilities {
    Capabilities::when(
        capabilities.contains(Capability::LifeGained) || !player_rules.is_empty(),
        Capability::LifeGainRules,
    )
}

impl super::GameTable {
    /// Whether a card of the game has any of these capabilities, in one AND.
    #[inline]
    pub fn can_any<const N: usize>(&self, capabilities: [Capability; N]) -> bool {
        let mask = capabilities
            .into_iter()
            .fold(Capabilities::NONE, |mask, capability| {
                mask | capability.bit()
            });
        self.capabilities.intersects(mask)
    }
}

/// Whether the `i`th grant of `face` is a triggered ability a continuous effect grants and
/// the engine matches from the table of grants ([`crate::listener::granted_kind`]). One that
/// only a copy exception gives is matched from the copy's copiable values instead
/// ([`Capability::GivesTriggers`]).
pub(super) fn granted_trigger(face: &Face, i: usize) -> bool {
    crate::listener::granted_kind(&face.grants[i]).is_some()
        && !crate::listener::given_by_exception(face, i)
}

/// The event kinds trigger matching looks for away from the faces of the battlefield's
/// definitions: `away`, and in a game with mutate (`capabilities` has
/// [`Capability::Merges`]) every kind a permanent's ability listens to, `here`. A card of any
/// face may be under a merged permanent, where the table's listeners of the permanent's
/// definition do not find its triggered abilities, so trigger matching looks for them apart.
pub(super) fn merged_listen_away(
    capabilities: Capabilities,
    away: Listens,
    here: Listens,
) -> Listens {
    if capabilities.contains(Capability::Merges) {
        away | here
    } else {
        away
    }
}

/// The bits needed to read and apply a change to mana production.
fn mana_change_capabilities(change: &vellum_card::ManaChange) -> Capabilities {
    use vellum_card::ManaChange;
    let mut found = Capability::ManaChanges.bit();
    if let ManaChange::ReplaceIfAtLeast { min_amount, .. } = change {
        found |= Capability::ManaReplacementOrder.bit();
        if *min_amount <= 1 {
            found |= Capability::ManaChangesOne.bit();
        }
    } else {
        found |= Capability::ManaChangesOne.bit();
    }
    found
}
