//! [`Capability`]: what a game's cards may make the stores keep.
//!
//! Implements: none. Records which game mechanics the current card pool can use.

use beryl_card::definition::Shape;
use beryl_card::{
    Ability, AbilityKind, Behavior, CardDef, CostPart, CounterKind, Designation, Draws, FACE_DOWN,
    Face, Keywords, Modification, Replaced, Replacement, Rewrite, Subtype, Words, Zone,
};

#[cfg(doc)]
use beryl_card::{Amount, Condition};

mod body;
mod facts;
mod set;

pub use set::Capabilities;

use crate::event::Listens;
use crate::rule_changes::RuleKind;
use crate::static_ability::Inputs;
use crate::subtypes::SubtypeNumbers;
use body::body_capabilities;
use facts::{facts_read_by, facts_read_by_rule, is_counter_payment};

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
    /// run once more with it present (`beryl_rules`' `layers`).
    GrantsLayerEffect,
    /// A card's static ability reads as the layers apply something no layer writes
    /// ([`Inputs`]), so the recompute finds what the permanents on the battlefield read.
    LayerInputs,
    /// A card has dredge ([`beryl_card::Replacement::dredge`]), a replacement of draws that
    /// works from a graveyard, so a draw looks there for one.
    Dredge,
    /// A card chooses a value as it enters ([`beryl_card::Replacement::choose_as_enters`]),
    /// may enter as a copy of a permanent it chooses
    /// ([`beryl_card::Replacement::enter_as_copy`]), enters only if its controller pays a
    /// cost ([`beryl_card::Replacement::enters_unless`]), or is an Aura, which chooses what it
    /// enchants as it enters other than as a resolving Aura spell (see CR 303.4f): a choice that
    /// may come up wherever a permanent enters, so every resolution runs where it can pause for
    /// it (`beryl_rules`' `resolve`).
    ChoosesAsEnters,
    /// A card's static ability affects objects in every zone
    /// ([`beryl_card::Objects::Everywhere`]), so the recompute lists such effects for the
    /// reads of characteristics off the battlefield ([`crate::query::zone_characteristics`]).
    ReachesElsewhere,
    /// A card has a mana ability whose mana is restricted ([`beryl_card::Ability::spend`]),
    /// so pools may hold mana that remembers ([`crate::mana_memory`]) and the mana solver
    /// looks for it.
    RemembersMana,
    /// A card has a characteristic-defining ability that defines its power or toughness
    /// ([`beryl_card::Modification::SetPower`], [`beryl_card::Modification::SetPt`]), which
    /// works in every zone, so a read of the power of an object off the battlefield looks for
    /// one ([`crate::query::defined_power`]).
    DefinesPt,
    /// A card has delve, convoke or improvise ([`beryl_card::Keywords::DELVE`],
    /// [`beryl_card::Keywords::CONVOKE`], [`beryl_card::Keywords::IMPROVISE`]), so paying a
    /// spell's mana looks for objects to pay with instead (cards in its caster's graveyard,
    /// creatures or artifacts they control), and whether a spell is castable counts them.
    PaysWithObjects,
    /// A card's copy exception gives a triggered ability ([`beryl_card::CopyChange::Has`]),
    /// which a permanent whose copiable values carry the exception has on no face of its
    /// definition, so trigger matching looks at the exceptions of copies (`beryl_rules`'
    /// `trigger`).
    GivesTriggers,
    /// An ability copies its spell ([`Effect::CopySpell`] of [`Objects::This`]) or reads its
    /// mana value from the stack. A spell that leaves while such an ability waits or is on
    /// the stack keeps the information the ability uses
    /// ([`crate::last_known::DepartedSpell`]).
    ReadsDepartedSpell,
    /// A card has mutate ([`beryl_card::CastingOption::Mutate`]), so a permanent may be made
    /// of several cards, and has the abilities of the faces of the cards under its top one
    /// ([`crate::query::Copiable::merged_faces`]), whose triggered abilities trigger matching
    /// looks for apart (`beryl_rules`' `trigger`).
    Merges,
    /// A card has a mana ability activated only as an instant ([`crate::table::is_instant_mana`]),
    /// so a priority decision looks for one to offer on its own.
    InstantMana,
    /// A card has an activated ability that works in a graveyard or in exile
    /// ([`beryl_card::Ability::in_zones`]), so priority decisions also look in those zones.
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
    /// An Equipment or a player attachment can become unattached.
    AttachmentStateChecks,
    /// A card has two halves with combined characteristics off the stack.
    Split,
    /// A card is split ([`Capability::Split`]) or has mutate ([`Capability::Merges`]), so an
    /// object may have the abilities of a face besides its face up, which
    /// [`crate::State::abilities`] looks up out of line. It is one bit so that making that
    /// iterator, which every game does often, tests one bit: two bits that are not adjacent
    /// take one more instruction on ARM64.
    OtherFaceAbilities,
    /// An ability depends on its permanent's Class level or solved designation.
    DesignatedAbilities,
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
    /// ([`beryl_card::Filter::ManaValueAtMostPower`]), so choosing and checking targets reads
    /// that power.
    ReadsSourcePower,
    /// An activated ability's effect reads the mana spent on its X
    /// ([`Effect::MayCast`] with `within_x`), so paying an ability's cost records it on the
    /// ability's stack entry ([`crate::state::SpentMana`]).
    SpentOnX,
    /// A card has a companion ability ([`beryl_card::Ability::companion`]), so the game asks
    /// before the mulligans whether a player reveals a companion, and offers a revealed
    /// companion's special action at priority.
    Companion,
    /// A card lets its controller cast a spell from their graveyard once each turn
    /// ([`beryl_card::Ability::cast_from_graveyard_each_turn`]), so priority decisions look in
    /// graveyards for spells it permits and the permanents remember using it.
    CastsFromGraveyard,
    /// A card chooses a value as it enters ([`beryl_card::Replacement::choose_as_enters`]),
    /// may enter as a copy of a permanent it chooses
    /// ([`beryl_card::Replacement::enter_as_copy`]) or enters only if its controller pays a
    /// cost ([`beryl_card::Replacement::enters_unless`]). A permanent spell whose face has such a
    /// replacement then asks as it resolves, so `beryl_rules`' `resolve` reads the face of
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
    /// (`beryl_rules`' `mana::rich`).
    PricedMana,
    /// A card changes what a source makes, or has a mana ability whose product one
    /// [`beryl_card::ManaSet`] cannot say: several terms, as "Add {W}{U}.", or an amount that
    /// counts, as "Add {B} for each Swamp you control." ([`beryl_card::Ability::product`]).
    /// The mana solver then plans with what each source makes on the same path as for
    /// [`Capability::PricedMana`].
    ManaChanges,
    /// A card has a state trigger (see CR 603.8) that may begin to hold with nothing that
    /// marks the layer results stale: its condition is not [`crate::static_ability::watched`],
    /// it has an intervening "if" or a designation its condition does not say, or a card
    /// grants it. `beryl_rules`' `match_states` then reads every state trigger at every
    /// state-based check, rather than only after the layer results were stored.
    UnwatchedStateTrigger,
    /// A card has a combat requirement or restriction, or a cost to attack
    /// ([`crate::rule_changes::RuleKind::is_combat`]), as "All creatures able to block this
    /// creature do so." is, so the declarations of attackers and blockers ask which are in
    /// force (`beryl_rules`' `combat_rules_on` and `combat_rules_for`). Without it they ask
    /// nothing more than this one test (see [CR 508.1d], see [CR 509.1c]).
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    CombatRequirements,
    /// A card grants another permanent a plain mana ability ([`crate::table::is_simple`]), or
    /// lends it the activated abilities of other cards ([`beryl_card::Modification::Lend`]),
    /// which may be mana abilities, so the layers note when any such row of the table of
    /// grants is in effect for [`crate::State::makes_card_mana`].
    GrantsMana,
    /// A card reads [`beryl_card::Objects::Convoked`], the creatures that convoked a spell
    /// (see [CR 702.51a]). Without it, tapping a creature for convoke writes no memo and
    /// resolving a spell re-points none.
    ///
    /// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
    ReadsConvokers,
    /// A paid casting option creates a delayed ability as its spell becomes a permanent.
    CastResolutionTriggers,
    /// A card grants another permanent a triggered ability
    /// ([`crate::listener::granted_kind`]), so trigger matching also reads, for each
    /// permanent, the rows of the table of grants it has (`beryl_rules`' `trigger`), for the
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
    /// A card has a printed escape or flashback cost, so priority decisions look in
    /// graveyards for casts.
    GraveyardCasts,
    /// A face or a copy exception gives an object a characteristic-defining color ability.
    DefinesColor,
    /// A card has an ability that acts from an opening hand
    /// ([`beryl_card::Ability::opening_hand`], see CR 103.6), so the game asks each player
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
    /// ([`beryl_card::Filter::ManaValueIs`]), as Chalice of the Void's "a spell with mana value
    /// equal to the number of charge counters on this artifact", so matching a cast reads that
    /// amount for the ability's source.
    ManaValueAmount,
    /// A filter compares names with another object's ([`beryl_card::Filter::SameNameAs`]) or
    /// with a chosen name ([`beryl_card::Filter::HasChosenName`]), as Surgical Extraction's
    /// "cards with the same name as that card", so the interpreter reads names in a filter.
    SameName,
}

const _: () = assert!((Capability::SameName as u32) < Capabilities::BITS);

impl Capability {
    /// The capabilities of every face and subtype the game can contain.
    #[inline]
    pub(super) fn of_game(defs: &[&CardDef], subtypes: &SubtypeNumbers) -> Capabilities {
        let mut capabilities = defs
            .iter()
            .flat_map(|d| d.faces)
            .fold(Self::of(&FACE_DOWN), |c, f| c | Self::of(f));
        if subtypes.has(Subtype::Saga).possible() {
            capabilities |= Self::Saga.bit();
        }
        if subtypes.has(Subtype::Equipment).possible()
            || capabilities.contains(Self::PlayerAttachments)
        {
            capabilities |= Self::AttachmentStateChecks.bit();
        }
        if defs
            .iter()
            .any(|def| matches!(def.shape, Shape::Split { .. }))
        {
            capabilities |= Self::Split.bit();
        }
        if capabilities.intersects(Self::Split.bit() | Self::Merges.bit()) {
            capabilities |= Self::OtherFaceAbilities.bit();
        }
        if defs.iter().any(|def| def.shape == Shape::Prepared) {
            capabilities |= Self::Preparation.bit();
        }
        if defs
            .iter()
            .any(|def| matches!(def.shape, Shape::Designation(_)))
        {
            capabilities |= Self::PlayerMarks.bit();
        }
        // A dungeon comes into the game only as a player ventures (see CR 309.2), and a
        // player's place in it is marked on them.
        if defs.iter().any(|def| super::dungeons::is_dungeon(def)) {
            capabilities |= Self::Dungeons.bit() | Self::PlayerMarks.bit();
        }
        if defs.iter().any(|def| gives_static_emblem(def)) {
            capabilities |= Self::EmblemStatics.bit();
        }
        capabilities
    }

    /// The capabilities a face gives a game that can contain it.
    #[allow(clippy::too_many_lines)]
    fn of(face: &Face) -> Capabilities {
        let mut found = casting_capabilities(face) | keyword_capabilities(face.keywords);
        for change in face.excepts.iter().flat_map(|exception| exception.0) {
            if let beryl_card::CopyChange::AddKeywords(keywords) = *change {
                found |= keyword_capabilities(keywords);
            }
        }
        if Inputs::of(face) != Inputs::NONE {
            found |= Capability::LayerInputs.bit();
        }
        found |= Capabilities::when(
            unwatched_state_trigger(face),
            Capability::UnwatchedStateTrigger,
        );
        if !face.grants.is_empty() {
            found |= Capability::Grants.bit();
        }
        let gives_triggers = (0..face.grants.len()).any(|i| {
            face.grants[i].trigger().is_some() && crate::listener::given_by_exception(face, i)
        });
        if gives_triggers {
            found |= Capability::GivesTriggers.bit();
        }
        if (0..face.grants.len()).any(|i| granted_trigger(face, i)) {
            found |= Capability::GrantsTriggers.bit();
        }
        if face.subtypes.read(&Words::NONE).contains(Subtype::Aura) {
            found |= Capability::ChoosesAsEnters.bit();
            if face.abilities.iter().chain(face.grants).any(|ability| {
                ability.kind() == AbilityKind::Spell
                    && ability.targets().iter().any(|target| {
                        matches!(
                            target.kind,
                            beryl_card::TargetKind::Player
                                | beryl_card::TargetKind::PermanentOrPlayer
                        )
                    })
            }) {
                found |= Capability::PlayerAttachments.bit();
            }
        }
        if face.abilities.iter().any(crate::table::is_sacrificed)
            && (face.types.intersects(beryl_card::Types::LAND)
                || face.abilities.iter().any(crate::table::is_simple))
        {
            found |= Capability::SacrificeAlternative.bit();
        }
        if face.abilities.iter().chain(face.grants).any(|a| {
            a.layer()
                .is_some_and(|spec| spec.modifications.contains(&Modification::Control))
        }) {
            found |= Capability::StaticControl.bit();
        }
        // An ability a permanent is granted reads what one of its own does.
        if face.grants.iter().any(|a| a.layer().is_some()) {
            found |= Capability::GrantsLayerEffect.bit();
        }
        if face
            .grants
            .iter()
            .any(|a| crate::table::is_simple(a) || crate::table::is_sacrificed(a))
        {
            found |= Capability::GrantsMana.bit();
        }
        for a in face.abilities.iter().chain(face.grants) {
            if a.chapter_numbers().is_some() {
                found |= Capability::Saga.bit();
            }
            if let Some(replacement) = a.replacement() {
                found |= replacement_capabilities(replacement);
            }
            if let Some(spec) = a.layer() {
                if matches!(spec.affected, beryl_card::Objects::Everywhere(_)) {
                    found |= Capability::ReachesElsewhere.bit();
                }
                if (spec.modifications.iter())
                    .any(|m| matches!(m, Modification::SetPower(_) | Modification::SetPt(..)))
                {
                    found |= Capability::DefinesPt.bit();
                }
                if (spec.modifications.iter()).any(|m| matches!(m, Modification::Lend(_))) {
                    found |= Capability::Grants.bit() | Capability::GrantsMana.bit();
                }
                found |= keyword_grants(spec.modifications);
            }
            if a.spend().is_some() {
                found |= Capability::RemembersMana.bit();
            }
            if a.companion_condition().is_some() {
                found |= Capability::Companion.bit();
            }
            if a.opening_hand_action().is_some() {
                found |= Capability::OpeningHand.bit();
            }
            if a.graveyard_cast().is_some() {
                found |= Capability::CastsFromGraveyard.bit();
            }
            found |= a
                .bands_with()
                .map_or(Capabilities::NONE, |_| Capability::Banding.bit());
            if a.rule()
                .is_some_and(|rule| matches!(rule.what, beryl_card::Governed::TakeStep(_)))
            {
                found |= Capability::TurnStructure.bit();
            }
            if a.kind() == AbilityKind::Static
                && a.zones().contains(beryl_card::Zone::Stack)
                && a.rule().is_some_and(|rule| {
                    matches!(rule.what, beryl_card::Governed::SpellCosts { .. })
                })
            {
                found |= Capability::SelfCostReduction.bit();
            }
            if a.rule().is_some_and(|rule| {
                matches!(rule.what, beryl_card::Governed::AlternativeCost { .. })
            }) {
                found |= Capability::AlternativeCostRule.bit();
            }
            if a.rule()
                .is_some_and(|rule| RuleKind::of(rule).is_ok_and(RuleKind::is_combat))
            {
                found |= Capability::CombatRequirements.bit();
            }
            found |= a.rule().map_or(Capabilities::NONE, facts_read_by_rule);
            if matches!(
                a.designation(),
                Designation::LevelUp(_) | Designation::AtLevel(_) | Designation::Solved
            ) {
                found |= Capability::DesignatedAbilities.bit();
            }
            found |= body_capabilities(a.body());
            if let Some(modal) = a.modes() {
                found |= Capability::ModalSpells.bit();
                for mode in modal.modes {
                    found |= body_capabilities(Behavior::Data(mode.effect));
                }
            }
            if a.cost().is_loyalty() {
                found |= Capability::LoyaltyActivated.bit();
            }
            found |= mana_capabilities(a);
            if a.kind() == AbilityKind::ManaChange {
                found |= Capability::ManaChanges.bit();
            }
            if a.kind() == AbilityKind::Activated
                && (a.zones().contains(Zone::Graveyard) || a.zones().contains(Zone::Exile))
            {
                found |= Capability::ActivatesFromGraveyardOrExile.bit();
            }
            found |= facts_read_by(a);
        }
        found
    }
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

    /// This table with its capabilities found again as if the cards at `without` were in no
    /// deck: the same cards under the same indices, so a state of this table is a state of
    /// the copy. Everything else the table found from those cards stays, such as their
    /// listeners and rule changes. The present-cost benchmark measures a family of cards
    /// against a copy without the paths their capabilities switch on (`beryl_bench`'s
    /// `family`).
    #[must_use]
    pub fn without_capabilities_of(&self, without: &[crate::ids::CardIx]) -> super::GameTable {
        let kept: Vec<&CardDef> = (self.defs.iter().enumerate())
            .filter(|&(i, _)| !without.iter().any(|card| card.index() == i))
            .map(|(_, &def)| def)
            .collect();
        let capabilities = Capability::of_game(&kept, &self.subtypes);
        super::GameTable {
            capabilities,
            ..self.clone()
        }
    }
}

/// Whether `def` gives a player an emblem with a static ability ([`Capability::EmblemStatics`]).
fn gives_static_emblem(def: &CardDef) -> bool {
    let mut found = false;
    def.emblems(&mut |emblem| found |= crate::static_ability::emblem_has_static(emblem));
    found
}

/// The capabilities a mana ability gives a game: none for any other ability.
fn mana_capabilities(a: &Ability) -> Capabilities {
    if a.kind() != AbilityKind::Mana {
        return Capabilities::NONE;
    }
    let mut found = Capabilities::NONE;
    if a.asks() {
        found |= Capability::ManaAbilityChoices.bit();
    }
    if crate::table::is_instant_mana(a) {
        found |= Capability::InstantMana.bit();
    }
    if crate::table::is_hand_mana(a) {
        found |= Capability::HandMana.bit();
    }
    if crate::table::is_priced(a) {
        found |= Capability::PricedMana.bit();
    }
    if super::mana_abilities::is_sacrifice_only(a) {
        found |= Capability::SacrificeAlternative.bit();
    }
    // Only an ability `Ability::mana_of` makes has a product no set says. A mana ability with
    // a condition ("Activate only if ...") is planned on the same path, which reads it.
    if a.produces() == beryl_card::ManaSet::NONE || a.condition().is_some() {
        found |= Capability::ManaChanges.bit();
    }
    found
}

/// Whether `face` has a state trigger that [`Capability::UnwatchedStateTrigger`] describes. A
/// granted ability's inputs are those of no face on the battlefield ([`Inputs::of`]), so a
/// granted state trigger is never watched.
fn unwatched_state_trigger(face: &Face) -> bool {
    let unwatched = |a: &Ability| {
        crate::static_ability::state_condition(a).is_some_and(|condition| {
            !crate::static_ability::watched(condition)
                || a.condition().is_some()
                || a.designation() != Designation::None
        })
    };
    face.abilities.iter().any(unwatched)
        || (face.grants.iter()).any(|a| crate::static_ability::state_condition(a).is_some())
}

/// The capabilities a replacement effect gives a game. Each test reads a different field of the
/// replacement, so they are separate tests: as arms of one match, the first to accept a
/// replacement would hide the others.
fn replacement_capabilities(replacement: &Replacement) -> Capabilities {
    let mut found = Capabilities::NONE;
    if matches!(replacement.rewrite, Rewrite::Dredge(_)) {
        found |= Capability::Dredge.bit();
    }
    if matches!(
        replacement.replaces,
        Replaced::Draw(_, Draws::ExceptFirstInDrawStep)
    ) {
        found |= Capability::DrewInDrawStep.bit();
    }
    if matches!(replacement.replaces, Replaced::Draw(_, Draws::Nth(_))) {
        found |= Capability::CardsDrawn.bit();
    }
    if matches!(
        replacement.rewrite,
        Rewrite::Choose(_) | Rewrite::EnterAsCopy { .. } | Rewrite::EntersUnless { .. }
    ) {
        found |= Capability::ChoosesAsEnters.bit() | Capability::ChoosesAsSpellResolves.bit();
    }
    if let Rewrite::EntersWithCounters(kind, _) = replacement.rewrite {
        found |= counter_capabilities(kind);
    }
    found
}

/// A counter can add a keyword that itself switches on a rules path, such as menace, and a
/// stun counter changes how its permanent untaps.
fn counter_capabilities(kind: CounterKind) -> Capabilities {
    let stun = Capabilities::when(kind == CounterKind::Stun, Capability::Stun);
    let keywords = kind.keywords();
    if keywords == Keywords::NONE {
        return stun;
    }
    stun | Capability::KeywordCounters.bit()
        | Capability::LayerInputs.bit()
        | keyword_capabilities(keywords)
}

/// The capabilities that come from a face's keyword abilities.
fn keyword_capabilities(keywords: Keywords) -> Capabilities {
    let mut found = Capabilities::NONE;
    if keywords.intersects(
        Keywords::DELVE
            .union(Keywords::CONVOKE)
            .union(Keywords::IMPROVISE),
    ) {
        found |= Capability::PaysWithObjects.bit();
    }
    if keywords.contains(Keywords::BANDING) {
        found |= Capability::Banding.bit();
    }
    if keywords.color_definition().is_some() {
        found |= Capability::DefinesColor.bit();
    }
    found | granted_keyword_capabilities(keywords)
}

fn granted_keyword_capabilities(keywords: Keywords) -> Capabilities {
    let mut found = Capabilities::NONE;
    if keywords.contains(Keywords::MENACE) {
        found |= Capability::CombatRequirements.bit();
    }
    if keywords.contains(Keywords::DEATHTOUCH) {
        found |= Capability::Deathtouch.bit();
    }
    if keywords.contains(Keywords::SHROUD) {
        found |= Capability::Shroud.bit();
    }
    if keywords.contains(Keywords::HEXPROOF) {
        found |= Capability::Hexproof.bit();
    }
    found
}

/// The capabilities of the keywords and the protection a continuous effect gives.
fn keyword_grants(modifications: &[Modification]) -> Capabilities {
    modifications
        .iter()
        .fold(Capabilities::NONE, |found, modification| {
            if let Modification::AddKeywords(keywords) = modification {
                found | granted_keyword_capabilities(*keywords)
            } else if let Modification::AddProtection(beryl_card::Protection::From(_)) =
                modification
            {
                found | Capability::ClassProtection.bit()
            } else {
                found
            }
        })
}

/// The capabilities that come from a face's casting options, costs and permissions.
fn casting_capabilities(face: &Face) -> Capabilities {
    use beryl_card::CastingOption;

    let mut found = if face.permits_cast_while_searching() {
        Capability::CastWhileSearching.bit()
    } else {
        Capabilities::NONE
    };
    if face
        .additional_cost
        .iter()
        .chain(face.casting.iter().flat_map(|option| option.parts()))
        .any(CostPart::moves_permanent)
    {
        found |= Capability::MovesPermanentToCast.bit();
    }
    if face
        .additional_cost
        .iter()
        .chain(face.casting.iter().flat_map(|option| option.parts()))
        .any(is_counter_payment)
    {
        found |= Capability::PlayerCounters.bit();
    }
    // A Phyrexian symbol in the mana cost, an alternative or additional cost or an ability's
    // cost has casting ask how many of them are paid with life.
    if face.cost.phyrexian() > 0
        || face
            .casting
            .iter()
            .any(|option| option.cost().phyrexian() > 0)
        || (face.abilities.iter().chain(face.grants)).any(|a| a.cost().mana.phyrexian() > 0)
    {
        found |= Capability::Phyrexian.bit();
    }
    face.casting.iter().fold(found, |found, option| {
        found
            | match option {
                CastingOption::Mutate { .. } => Capability::Merges.bit(),
                CastingOption::Morph(_) => Capability::Morph.bit(),
                CastingOption::Escape { .. } | CastingOption::Flashback { .. } => {
                    Capability::GraveyardCasts.bit()
                }
                // Miracle asks only of the first card a player draws each turn, so the cards
                // each player drew this turn are counted.
                CastingOption::Miracle(_) => {
                    Capability::Miracle.bit() | Capability::CardsDrawn.bit()
                }
                CastingOption::Kicker { .. }
                | CastingOption::Offspring(_)
                | CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Alternative { .. }
                | CastingOption::Fuse
                | CastingOption::Prototype { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_) => Capabilities::NONE,
            }
            | option
                .resolution_trigger()
                .map_or(Capabilities::NONE, |ability| {
                    Capability::CastResolutionTriggers.bit()
                        | body_capabilities(ability.body())
                        | facts_read_by(ability)
                })
    })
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
