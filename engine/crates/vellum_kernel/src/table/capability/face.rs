//! The capabilities a game's card definitions give it, found from every part of each face:
//! its keywords, casting options and costs, and each ability's body, rule, replacement and
//! continuous effect.
//!
//! Implements: none. Finds the mechanics a game's card pool can use.

use vellum_card::definition::Shape;
use vellum_card::{
    Ability, AbilityKind, Behavior, CardDef, CostAction, CostPart, CounterKind, Designation, Draws,
    FACE_DOWN, Face, Keywords, Modification, Replaced, Replacement, Rewrite, Subtype, Words, Zone,
};

use super::body::body_capabilities;
use super::facts::{facts_read_by, facts_read_by_condition, is_counter_payment};
use super::{Capabilities, Capability, granted_trigger};
use crate::rule_changes::RuleKind;
use crate::static_ability::Inputs;
use crate::subtypes::SubtypeNumbers;

impl Capability {
    /// The capabilities of every face and subtype the game can contain.
    #[inline]
    pub(in crate::table) fn of_game(defs: &[&CardDef], subtypes: &SubtypeNumbers) -> Capabilities {
        let mut capabilities = defs
            .iter()
            .flat_map(|d| d.faces)
            .fold(Self::of(&FACE_DOWN), |c, f| c | Self::of(f));
        if subtypes.has(Subtype::Saga).possible() {
            capabilities |= Self::Saga.bit();
        }
        // A later Role of the same player on a permanent puts an earlier one into the graveyard.
        if subtypes.has(Subtype::Equipment).possible()
            || subtypes.has(Subtype::Role).possible()
            || capabilities.contains(Self::PlayerAttachments)
        {
            capabilities |= Self::AttachmentStateChecks.bit();
        }
        if defs
            .iter()
            .any(|def| matches!(def.shape, Shape::Split { .. }))
        {
            capabilities |= Self::Split.bit() | Self::OtherZoneCharacteristics.bit();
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
        if defs
            .iter()
            .any(|def| crate::table::dungeons::is_dungeon(def))
        {
            capabilities |= Self::Dungeons.bit() | Self::PlayerMarks.bit();
            if capabilities.contains(Self::AlternativeCostRule) {
                // Rollouts cap repeated free casting in games that can venture.
                capabilities |= Self::SpellsCast.bit() | Self::LifeLost.bit();
            }
        }
        if defs.iter().any(|def| gives_static_emblem(def)) {
            capabilities |= Self::EmblemStatics.bit();
        }
        if capabilities.intersects(
            Self::SpellsCast.bit()
                | Self::SpellsCastThisGame.bit()
                | Self::NoncreatureSpellsCast.bit()
                | Self::SpellColorsCast.bit(),
        ) {
            capabilities |= Self::TracksSpellCasts.bit();
        }
        capabilities
    }

    /// The capabilities a face gives a game that can contain it.
    #[allow(clippy::too_many_lines)]
    fn of(face: &Face) -> Capabilities {
        let mut found = casting_capabilities(face) | keyword_capabilities(face.keywords);
        for change in face.excepts.iter().flat_map(|exception| exception.0) {
            if let vellum_card::CopyChange::AddKeywords(keywords) = *change {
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
        // A battle can be attacked, loses defense counters to damage and has state-based
        // actions of its own (see CR 310.5, 310.6 and 704.5v to 704.5y).
        if face.types.contains(vellum_card::Types::BATTLE) {
            found |= Capability::Battles.bit();
        }
        if face.subtypes.read(&Words::NONE).contains(Subtype::Aura) {
            found |= Capability::ChoosesAsEnters.bit();
            if face.abilities.iter().chain(face.grants).any(|ability| {
                ability.kind() == AbilityKind::Spell
                    && ability.targets().iter().any(|target| {
                        matches!(
                            target.kind,
                            vellum_card::TargetKind::Player
                                | vellum_card::TargetKind::PermanentOrPlayer
                        )
                    })
            }) {
                found |= Capability::PlayerAttachments.bit();
            }
        }
        if face.abilities.iter().any(crate::table::is_sacrificed)
            && (face.types.intersects(vellum_card::Types::LAND)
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
            if a.kind() == AbilityKind::Activated && a.cost().chosen_sacrifice().is_some() {
                found |= Capability::ActivationSacrifice.bit();
            }
            // Toxic's combat damage gives poison counters (see CR 702.164c), which a player
            // keeps in the player counter rows.
            if a.toxic_value().is_some() {
                found |= Capability::DamageKeywords.bit() | Capability::PlayerCounters.bit();
            }
            // A spell with split second limits what players may do while it is on the stack
            // (see CR 702.61a), which priority reads only in a game with such a spell.
            if a.is_split_second() {
                found |= Capability::StackStatics.bit();
            }
            // Day and night change as each turn begins by the spells its previous active
            // player cast (see CR 502.2), and the designation is kept among the player marks.
            // A player's speed is kept among the player marks, and a permanent with start
            // your engines! gives its controller one (see CR 702.179a). A max speed ability is
            // there only at speed 4 (see CR 702.178a).
            if a.is_start_your_engines() || a.designation() == Designation::MaxSpeed {
                found |= Capability::Speed.bit() | Capability::PlayerMarks.bit();
            }
            if a.is_daybound() || a.is_nightbound() {
                found |= Capability::DayNight.bit()
                    | Capability::SpellsCast.bit()
                    | Capability::PlayerMarks.bit();
            }
            // A card with splice may be revealed from its caster's hand as a spell is cast
            // (see CR 702.47a), which casting asks only in a game with such a card.
            if a.splice().is_some() {
                found |= Capability::Splice.bit();
            }
            // Rebound asks, as its spell resolves, whether the spell was cast from a hand (see
            // CR 702.88a), which a spell remembers only in a game with such a card.
            if a.is_rebound() {
                found |= Capability::RemembersCast.bit();
            }
            if a.chapter_numbers().is_some() {
                found |= Capability::Saga.bit();
            }
            if let Some(replacement) = a.replacement() {
                found |= replacement_capabilities(replacement);
            }
            if let Some(spec) = a.layer() {
                if matches!(spec.affected, vellum_card::Objects::Everywhere(_)) {
                    found |= Capability::ReachesElsewhere.bit();
                }
                let self_static = spec.is_off_battlefield_self_static();
                if self_static {
                    found |=
                        Self::OffBattlefieldSelfStatic.bit() | Self::OtherZoneCharacteristics.bit();
                }
                if spec.modifications.iter().any(|m| {
                    matches!(m, Modification::SetPower(_) | Modification::SetPt(..))
                        || (self_static && matches!(m, Modification::SetBasePt(..)))
                }) {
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
            if a.forbids_spending_mana() {
                found |= Capability::CantSpendMana.bit();
            }
            if a.self_cast_zone() == Some(vellum_card::Zone::Graveyard)
                || a.self_cast_using()
                    .is_some_and(|(zone, _)| zone == vellum_card::Zone::Graveyard)
            {
                found |= Capability::GraveyardCasts.bit();
            }
            // Echo asks, at its controller's upkeep, whether its permanent came under their
            // control since their last upkeep (see CR 702.30a), which the rules mark only in a
            // game with such a card.
            if a.is_echo() {
                found |= Capability::Echo.bit();
            }
            if a.graveyard_cast().is_some() {
                found |= Capability::CastsFromGraveyard.bit();
            }
            found |= a
                .bands_with()
                .map_or(Capabilities::NONE, |_| Capability::Banding.bit());
            if a.rule()
                .is_some_and(|rule| matches!(rule.what, vellum_card::Governed::TakeStep(_)))
            {
                found |= Capability::TurnStructure.bit();
            }
            if a.kind() == AbilityKind::Static
                && a.zones().contains(vellum_card::Zone::Stack)
                && a.rule().is_some_and(|rule| {
                    matches!(rule.what, vellum_card::Governed::SpellCosts { .. })
                })
            {
                found |= Capability::SelfCostReduction.bit();
            }
            if a.rule()
                .is_some_and(|rule| RuleKind::of(rule).is_ok_and(RuleKind::is_combat))
            {
                found |= Capability::CombatRequirements.bit();
            }
            if matches!(
                a.designation(),
                Designation::LevelUp(_)
                    | Designation::AtLevel(_)
                    | Designation::ToSolve
                    | Designation::Solved
                    | Designation::MaxSpeed
            ) {
                found |= Capability::DesignatedAbilities.bit();
            }
            found |= body_capabilities(a.body());
            if let Some(modal) = a.modes() {
                found |= Capability::ModalSpells.bit();
                if modal.has_mode_costs() {
                    found |= Capability::CostedModes.bit();
                }
                for mode in modal.modes {
                    found |= body_capabilities(Behavior::Data(mode.effect));
                }
            }
            if a.cost().is_loyalty() {
                found |= Capability::LoyaltyActivated.bit();
            }
            found |= mana_capabilities(a);
            if let Some(change) = a.changes_mana() {
                found |= super::mana_change_capabilities(change);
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
    if crate::table::mana_abilities::is_sacrifice_only(a) {
        found |= Capability::SacrificeAlternative.bit();
    }
    // Only an ability `Ability::mana_of` makes has a product no set says. A mana ability with
    // a condition ("Activate only if ...") or an activation limit (exhaust) is planned on the
    // same path, which reads it.
    if a.produces() == vellum_card::ManaSet::NONE
        || a.condition().is_some()
        || a.limit() != vellum_card::Limit::None
    {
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
    // Sunburst counts the colors of mana spent to cast its spell (see CR 702.44a).
    if matches!(replacement.rewrite, Rewrite::Sunburst) {
        found |= Capability::ColorsSpent.bit();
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
    if replacement.rewrite.asks_as_enters() {
        found |= Capability::ChoosesAsEnters.bit() | Capability::ChoosesAsSpellResolves.bit();
    }
    found
}

/// A counter can add a keyword that itself switches on a rules path, such as menace, and a
/// stun counter changes how its permanent untaps.
pub(super) fn counter_capabilities(kind: CounterKind) -> Capabilities {
    let stun = Capabilities::when(kind == CounterKind::Stun, Capability::Stun)
        | Capabilities::when(
            matches!(kind, CounterKind::Shield | CounterKind::Finality),
            Capability::CounterReplacements,
        )
        | Capabilities::when(
            kind == CounterKind::MinusOne,
            Capability::CounterAnnihilation,
        );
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
    if keywords.contains(Keywords::ASCEND) {
        found |= Capability::Ascend.bit() | Capability::PlayerMarks.bit();
    }
    if keywords.contains(Keywords::SHADOW) {
        found |= Capability::Shadow.bit();
    }
    // Defender, fear, intimidate, skulk and horsemanship are checked as attackers and blockers
    // are declared, which this capability already sends through `combat/requirements`.
    if keywords.contains(Keywords::MENACE) || keywords.intersects(Keywords::DECLARATION_RULES) {
        found |= Capability::CombatRequirements.bit();
    }
    if keywords.contains(Keywords::DEATHTOUCH) {
        found |= Capability::Deathtouch.bit();
    }
    // Damage from a source with infect or wither puts -1/-1 counters on creatures, so the
    // pairs with +1/+1 counters are removed too; infect also gives players poison counters.
    if keywords.intersects(Keywords::DAMAGE_AS_COUNTERS) {
        found |= Capability::DamageKeywords.bit() | Capability::CounterAnnihilation.bit();
    }
    if keywords.contains(Keywords::INFECT) {
        found |= Capability::PlayerCounters.bit();
    }
    if keywords.contains(Keywords::SHROUD) {
        found |= Capability::Shroud.bit();
    }
    if keywords.contains(Keywords::HEXPROOF) || !keywords.hexproof_colors().is_empty() {
        found |= Capability::Hexproof.bit();
    }
    found
}

/// The capabilities of the keywords and the protection a continuous effect gives.
pub(super) fn keyword_grants(modifications: &[Modification]) -> Capabilities {
    modifications
        .iter()
        .fold(Capabilities::NONE, |found, modification| {
            if let Modification::AddKeywords(keywords) = modification {
                found | granted_keyword_capabilities(*keywords)
            } else if let Modification::AddProtection(vellum_card::Protection::From(_)) =
                modification
            {
                found | Capability::ClassProtection.bit()
            } else {
                found
            }
        })
}

/// A choice of costs in a face's additional cost, casting options or abilities' costs has
/// casting ask which alternative is paid, and counters a cost puts, in any of them, switch on
/// what those counters need.
fn cost_choice_capabilities(face: &Face) -> Capabilities {
    let parts = face
        .additional_cost
        .iter()
        .chain(face.casting.iter().flat_map(|option| option.parts()))
        .chain((face.abilities.iter().chain(face.grants)).flat_map(|a| a.cost().parts().iter()));
    let mut found = Capabilities::NONE;
    for part in parts {
        let alternatives = part.alternatives();
        if !alternatives.is_empty() {
            found |= Capability::CostChoices.bit();
        }
        for part in
            core::iter::once(part).chain(alternatives.iter().flat_map(vellum_card::Cost::parts))
        {
            if let CostPart::Chosen(CostAction::PutCounters(kind, _), _)
            | CostPart::This(CostAction::PutCounters(kind, _)) = part
            {
                found |= counter_capabilities(*kind);
            }
        }
    }
    found
}

/// The capabilities that come from a face's casting options, costs and permissions.
fn casting_capabilities(face: &Face) -> Capabilities {
    use vellum_card::CastingOption;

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
    found |= cost_choice_capabilities(face);
    for option in face.casting {
        if let CastingOption::Alternative {
            condition: Some(condition),
            ..
        } = option
        {
            found |= facts_read_by_condition(condition);
        }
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
                CastingOption::Morph(_)
                | CastingOption::Megamorph(_)
                | CastingOption::Disguise(_) => Capability::Morph.bit(),
                CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Aftermath => Capability::GraveyardCasts.bit(),
                // Miracle asks only of the first card a player draws each turn, so the cards
                // each player drew this turn are counted.
                CastingOption::Miracle(_) => {
                    Capability::Miracle.bit() | Capability::CardsDrawn.bit()
                }
                // Multikicker is paid any number of times, counted as replicate's is.
                CastingOption::Replicate(_) | CastingOption::Multikicker(_) => {
                    Capability::Replicate.bit()
                }
                // Emerge sacrifices a permanent as part of the spell's cost.
                CastingOption::Emerge { .. } => Capability::MovesPermanentToCast.bit(),
                // Madness's exile trigger, blitz's end-step sacrifice and casualty's copy are
                // abilities the paid option supplies. The opponent promised a gift is
                // remembered as the spell becomes cast, and by the permanent it becomes.
                CastingOption::Madness(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Casualty(_)
                | CastingOption::Gift => Capability::CastResolutionTriggers.bit(),
                // Buyback reads, as the spell resolves, whether its cost was paid.
                CastingOption::Buyback(_) => Capability::RemembersCast.bit(),
                // A bestowed Aura becomes unattached and stops being bestowed (see CR 702.103f).
                CastingOption::Bestow(_) => Capability::AttachmentStateChecks.bit(),
                CastingOption::Foretell(_)
                | CastingOption::Bargain
                | CastingOption::Entwine { .. }
                | CastingOption::Kicker { .. }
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
            | option.trigger().map_or(Capabilities::NONE, |(_, ability)| {
                Capability::CastResolutionTriggers.bit()
                    | body_capabilities(ability.body())
                    | facts_read_by(ability)
            })
    })
}
