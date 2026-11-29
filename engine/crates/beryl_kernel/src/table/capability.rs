//! [`Capability`]: what a game's cards may make the stores keep.
//!
//! Implements: none. Records which game mechanics the current card pool can use.

use beryl_card::definition::Shape;
use beryl_card::{
    Ability, AbilityKind, Amount, Behavior, CardDef, Condition, CostAction, CostPart, CounterKind,
    Designation, Draws, Effect, FACE_DOWN, Face, Filter, Keywords, Modification, Node, Objects,
    Replaced, Replacement, Rewrite, Subtype, Words, Zone,
};

use crate::event::Listens;
use crate::rule_changes::RuleKind;
use crate::static_ability::Inputs;
use crate::subtypes::SubtypeNumbers;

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
    /// ([`Condition::DrewInDrawStep`]), or replaces every draw but that one
    /// ([`Draws::ExceptFirstInDrawStep`]), so the cards each player draws in their own draw
    /// step are counted.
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
    /// ([`beryl_card::Replacement::enter_as_copy`]), or is an Aura, which chooses what it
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
    /// A spell can require sacrificing a permanent as part of its casting cost.
    SacrificeToCast,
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
    /// A card chooses a value as it enters ([`beryl_card::Replacement::choose_as_enters`]) or
    /// may enter as a copy of a permanent it chooses
    /// ([`beryl_card::Replacement::enter_as_copy`]). A permanent spell whose face has such a
    /// replacement then asks as it resolves, so `beryl_rules`' `resolve` reads the face of
    /// each resolving permanent spell, and runs those that ask where they can pause. An Aura
    /// alone sets [`Capability::ChoosesAsEnters`] but not this one: a resolving Aura spell
    /// chooses nothing (see CR 303.4f), so only a body that puts a permanent onto the
    /// battlefield may ask.
    ChoosesAsSpellResolves,
    /// A card has a mana ability that costs {T} and sacrificing its source
    /// ([`crate::table::is_sacrificed`]) on a face that also makes mana for {T} alone, as
    /// "{T}: Add {U}." and "{T}, Sacrifice this land: Add {U}{U}." do, so the mana solver
    /// looks at each source it may tap for a second way to make mana
    /// (`beryl_rules`' `mana::sources`).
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
    /// A card grants another permanent a triggered ability
    /// ([`crate::listener::granted_kind`]), so trigger matching also reads, for each
    /// permanent, the rows of the table of grants it has (`beryl_rules`' `trigger`), for the
    /// kinds those abilities listen to ([`super::GameTable::listens_granted`]).
    GrantsTriggers,
    /// A card has a dies or leaves-the-battlefield trigger, which is matched before
    /// the permanents move (see CR 603.10a).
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
}

// The game keeps its capabilities in a `u64`.
const _: () = assert!((Capability::ModalSpells as u32) < u64::BITS);

impl Capability {
    /// The capabilities of every face and subtype the game can contain.
    #[inline]
    pub(super) fn of_game(defs: &[&CardDef], subtypes: &SubtypeNumbers) -> u64 {
        let mut capabilities = defs
            .iter()
            .flat_map(|d| d.faces)
            .fold(Self::of(&FACE_DOWN), |c, f| c | Self::of(f));
        if subtypes.has(Subtype::Saga).possible() {
            capabilities |= Self::Saga.bit();
        }
        if subtypes.has(Subtype::Equipment).possible()
            || capabilities & Self::PlayerAttachments.bit() != 0
        {
            capabilities |= Self::AttachmentStateChecks.bit();
        }
        if defs
            .iter()
            .any(|def| matches!(def.shape, Shape::Split { .. }))
        {
            capabilities |= Self::Split.bit();
        }
        if capabilities & (Self::Split.bit() | Self::Merges.bit()) != 0 {
            capabilities |= Self::OtherFaceAbilities.bit();
        }
        if defs.iter().any(|def| def.shape == Shape::Prepared) {
            capabilities |= Self::Preparation.bit();
        }
        capabilities
    }

    /// The capabilities a face gives a game that can contain it.
    #[allow(clippy::too_many_lines)]
    fn of(face: &Face) -> u64 {
        let mut found = casting_capabilities(face) | keyword_capabilities(face.keywords);
        if Inputs::of(face) != Inputs::NONE {
            found |= Capability::LayerInputs.bit();
        }
        found |= u64::from(unwatched_state_trigger(face)) * Capability::UnwatchedStateTrigger.bit();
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
        if face.grants.iter().any(crate::table::is_simple) {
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
            if a.graveyard_cast().is_some() {
                found |= Capability::CastsFromGraveyard.bit();
            }
            found |= a.bands_with().map_or(0, |_| Capability::Banding.bit());
            if a.rule()
                .is_some_and(|rule| matches!(rule.what, beryl_card::Governed::TakeStep(_)))
            {
                found |= Capability::TurnStructure.bit();
            }
            if a.rule()
                .is_some_and(|rule| RuleKind::of(rule).is_ok_and(RuleKind::is_combat))
            {
                found |= Capability::CombatRequirements.bit();
            }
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

    #[inline]
    pub(super) const fn bit(self) -> u64 {
        1 << (self as u64)
    }
}

impl super::GameTable {
    /// Whether a card of the game has any of these capabilities, in one AND.
    #[inline]
    pub fn can_any<const N: usize>(&self, capabilities: [Capability; N]) -> bool {
        let mask = capabilities
            .into_iter()
            .fold(0, |mask, capability| mask | capability.bit());
        self.capabilities & mask != 0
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

/// The capabilities a mana ability gives a game: none for any other ability.
fn mana_capabilities(a: &Ability) -> u64 {
    if a.kind() != AbilityKind::Mana {
        return 0;
    }
    let mut found = 0;
    if a.asks() {
        found |= Capability::ManaAbilityChoices.bit();
    }
    if crate::table::is_instant_mana(a) {
        found |= Capability::InstantMana.bit();
    }
    if crate::table::is_priced(a) {
        found |= Capability::PricedMana.bit();
    }
    // Only an ability `Ability::mana_of` makes has a product no set says.
    if a.produces() == beryl_card::ManaSet::NONE {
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
fn replacement_capabilities(replacement: &Replacement) -> u64 {
    let mut found = 0;
    if matches!(replacement.rewrite, Rewrite::Dredge(_)) {
        found |= Capability::Dredge.bit();
    }
    if matches!(
        replacement.replaces,
        Replaced::Draw(_, Draws::ExceptFirstInDrawStep)
    ) {
        found |= Capability::DrewInDrawStep.bit();
    }
    if matches!(
        replacement.rewrite,
        Rewrite::Choose(_) | Rewrite::EnterAsCopy { .. }
    ) {
        found |= Capability::ChoosesAsEnters.bit() | Capability::ChoosesAsSpellResolves.bit();
    }
    if let Rewrite::EntersWithCounters(kind, _) = replacement.rewrite {
        found |= counter_capabilities(kind);
    }
    found
}

/// A counter can add a keyword that itself switches on a rules path, such as menace.
fn counter_capabilities(kind: CounterKind) -> u64 {
    let keywords = kind.keywords();
    if keywords == Keywords::NONE {
        return 0;
    }
    Capability::KeywordCounters.bit()
        | Capability::LayerInputs.bit()
        | keyword_capabilities(keywords)
}

/// The capabilities that come from a face's keyword abilities.
fn keyword_capabilities(keywords: Keywords) -> u64 {
    let mut found = 0;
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
    found | granted_keyword_capabilities(keywords)
}

fn granted_keyword_capabilities(keywords: Keywords) -> u64 {
    let mut found = 0;
    if keywords.contains(Keywords::MENACE) {
        found |= Capability::CombatRequirements.bit();
    }
    if keywords.contains(Keywords::DEATHTOUCH) {
        found |= Capability::Deathtouch.bit();
    }
    found
}

fn keyword_grants(modifications: &[Modification]) -> u64 {
    modifications.iter().fold(0, |found, modification| {
        if let Modification::AddKeywords(keywords) = modification {
            found | granted_keyword_capabilities(*keywords)
        } else {
            found
        }
    })
}

/// The capabilities that come from a face's casting options, costs and permissions.
fn casting_capabilities(face: &Face) -> u64 {
    use beryl_card::CastingOption;

    let mut found = if face.permits_cast_while_searching() {
        Capability::CastWhileSearching.bit()
    } else {
        0
    };
    if face
        .additional_cost
        .iter()
        .chain(face.casting.iter().flat_map(|option| option.parts()))
        .any(|part| matches!(part, CostPart::Chosen(CostAction::Sacrifice, _)))
    {
        found |= Capability::SacrificeToCast.bit();
    }
    if face
        .additional_cost
        .iter()
        .chain(face.casting.iter().flat_map(|option| option.parts()))
        .any(is_counter_payment)
    {
        found |= Capability::PlayerCounters.bit();
    }
    face.casting.iter().fold(found, |found, option| {
        found
            | match option {
                CastingOption::Mutate { .. } => Capability::Merges.bit(),
                CastingOption::Morph(_) => Capability::Morph.bit(),
                CastingOption::Kicker { .. }
                | CastingOption::Offspring(_)
                | CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Alternative { .. }
                | CastingOption::Escape { .. }
                | CastingOption::Fuse
                | CastingOption::Prototype { .. } => 0,
            }
    })
}

fn is_counter_payment(part: &CostPart) -> bool {
    matches!(part, CostPart::PayCounters(..))
}

/// The capabilities needed by the instructions a spell or ability can carry out.
fn body_capabilities(body: Behavior) -> u64 {
    match body {
        Behavior::Data(effect) => {
            let mut found = 0;
            if effect.any(&|instruction| {
                matches!(instruction, Effect::AddCounters { kind, .. }
                    if kind.keywords() != Keywords::NONE)
            }) {
                found |= Capability::KeywordCounters.bit() | Capability::LayerInputs.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::ExileUntil {
                        matching: beryl_card::ExileMatch::SharesTypeWithTriggeringSpell,
                        ..
                    }
                )
            }) {
                found |= Capability::ReadsDepartedTriggeringSpell.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::AddPlayerCounters { .. } | Effect::MayPayCounters { .. }
                )
            }) {
                found |= Capability::PlayerCounters.bit();
            }
            if copies_itself(effect) {
                found |= Capability::ReadsDepartedSpell.bit();
            }
            // A card cast face down is turned face up as a morph is, and is told apart from
            // other face-down objects the same way.
            if effect.any(&|instruction| {
                matches!(instruction, Effect::MayCast { face, .. } if *face != beryl_card::CastFace::Up)
            }) {
                found |= Capability::Morph.bit();
            }
            if effect
                .any(&|instruction| matches!(instruction, Effect::MayCast { within_x: true, .. }))
            {
                found |= Capability::SpentOnX.bit();
            }
            if effect.any(&|instruction| matches!(instruction, Effect::ChangeMana { .. })) {
                found |= Capability::ManaChanges.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::EndTurn | Effect::AdditionalStep(_) | Effect::AdditionalPhases { .. }
                ) || matches!(instruction, Effect::ChangeRule { rule, .. }
                        if matches!(rule.what, beryl_card::Governed::TakeStep(_)))
            }) {
                found |= Capability::TurnStructure.bit();
            }
            if effect.any(&|instruction| {
                matches!(instruction, Effect::ChangeRule { rule, .. }
                    if RuleKind::of(rule).is_ok_and(RuleKind::is_combat))
            }) {
                found |= Capability::CombatRequirements.bit();
            }
            for capability in [Capability::CombatRequirements, Capability::Deathtouch] {
                if effect.any(&|instruction| {
                    matches!(instruction, Effect::Modify { modifications, .. }
                        if keyword_grants(modifications) & capability.bit() != 0)
                        || matches!(instruction, Effect::AddCounters { kind, .. }
                            if counter_capabilities(*kind) & capability.bit() != 0)
                }) {
                    found |= capability.bit();
                }
            }
            found
        }
        Behavior::Custom(body) if body.says().changes_turn_structure => {
            Capability::TurnStructure.bit()
        }
        Behavior::Custom(_) => 0,
    }
}

/// The facts an ability reads, whether they appear in its body or in its conditions.
fn facts_read_by(ability: &Ability) -> u64 {
    let mut found = 0;
    if ability.copies_permanent_source() {
        found |= Capability::CopiesPermanentSource.bit();
    }
    if ability
        .trigger()
        .is_some_and(|trigger| trigger.cast_number.is_some())
    {
        found |= Capability::SpellsCast.bit();
    }
    if ability.cost().parts().iter().any(is_counter_payment) {
        found |= Capability::PlayerCounters.bit();
    }
    let works_on_stack =
        ability.kind() == AbilityKind::Triggered && ability.zones().contains(Zone::Stack);
    ability.walk(&mut |node| {
        found |= match node {
            Node::Condition(Condition::EnteredThisTurn(_)) => Capability::EnteredThisTurn.bit(),
            Node::Amount(Amount::SpellsCast(_) | Amount::SpellsCastBefore) => {
                Capability::SpellsCast.bit()
            }
            Node::Amount(Amount::ManaValue(Objects::This)) if works_on_stack => {
                Capability::ReadsDepartedSpell.bit()
            }
            Node::Amount(Amount::PlayerCounters(..)) => Capability::PlayerCounters.bit(),
            Node::Amount(Amount::CardsDrawn(_)) => Capability::CardsDrawn.bit(),
            Node::Condition(Condition::DrewInDrawStep(_)) => Capability::DrewInDrawStep.bit(),
            Node::Condition(Condition::AttackedThisTurn(_)) => Capability::AttackersDeclared.bit(),
            Node::Filter(Filter::AttackedThisTurn) => Capability::AttackedThisTurn.bit(),
            Node::Condition(Condition::Cast(_)) => Capability::RemembersCast.bit(),
            Node::Filter(Filter::ManaValueAtMostPower) => Capability::ReadsSourcePower.bit(),
            Node::Objects(Objects::Convoked) => Capability::ReadsConvokers.bit(),
            Node::Filter(_) | Node::Amount(_) | Node::Condition(_) | Node::Objects(_) => 0,
        };
    });
    found
}

/// Whether `effect`, or an instruction it holds, copies the spell whose ability it is.
fn copies_itself(effect: &Effect) -> bool {
    effect.any(&|instruction| {
        matches!(
            instruction,
            Effect::CopySpell {
                spells: Objects::This,
                ..
            }
        )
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
pub(super) fn merged_listen_away(capabilities: u64, away: Listens, here: Listens) -> Listens {
    if capabilities & Capability::Merges.bit() == 0 {
        away
    } else {
        away | here
    }
}

/// Refuses any [`beryl_card::ManaChange`] variant that the engine does not implement yet.
pub(super) fn check_mana_changes(def: &CardDef) -> Result<(), super::TableError> {
    use beryl_card::{Added, ManaChange, Tapped};
    let supported_added = |added: Added| match added {
        Added::Of(mana) => mana.amount > 0 && mana.colors.is_power_of_two(),
        Added::TypeProduced => true,
    };
    for face in def.faces {
        for ability in face.abilities.iter().chain(face.grants) {
            if let Some(change) = ability.changes_mana() {
                let ok = matches!(
                    *change,
                    ManaChange::Adds {
                        tapped: Tapped::A(_) | Tapped::AttachedTo,
                        added,
                    } if supported_added(added)
                ) || matches!(*change, ManaChange::Multiplies { by, .. } if by >= 2);
                if !ok {
                    return Err(super::TableError::ManaChange { card: def.name });
                }
            }
            if let Behavior::Data(effect) = ability.body()
                && effect.any(&|instruction| {
                    matches!(
                        instruction,
                        Effect::ChangeMana { change, .. }
                            if !(matches!(
                                **change,
                                ManaChange::Adds {
                                    tapped: Tapped::A(_),
                                    added,
                                } if supported_added(added)
                            ) || matches!(**change, ManaChange::Multiplies { by, .. } if by >= 2))
                    )
                })
            {
                return Err(super::TableError::ManaChange { card: def.name });
            }
        }
    }
    Ok(())
}
