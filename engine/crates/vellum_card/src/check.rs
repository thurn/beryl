//! The definition check: what a definition can say that no game could carry out, refused as
//! the definition compiles.
//!
//! Every type of the vocabulary is plain data, so a card file can write an effect that names
//! a target its ability does not have, or asks whether a cost was paid that its face does not
//! offer. The interpreter would do nothing with it, silently, or fail when the card is first
//! played. [`CardDef::check`] walks a definition for each such mistake ([`Malformed`]), and
//! [`card`](crate::card) runs it, so in a card's `static` one is a compile error in the
//! card's own file.
//!
//! The check walks a definition on its own instead of through [`CardDef::walk`], whose
//! visitor is a closure that a `const fn` cannot call. Both read an instruction's
//! expressions through [`Effect::operands`] and the instructions it holds through
//! `Effect::branches`, so a new vocabulary entry is described once for both.

use crate::ability::{Ability, Behavior};
use crate::continuous::{LayerSpec, Modification, Rewrite};
use crate::cost::{CastingKind, CastingOption, Chosen, Cost, CostAction, CostPart, Measure};
use crate::definition::{CardDef, Face, FaceUse, Shape};
use crate::effect::{Amount, Branches, Condition, CopyChange, Effect, Objects};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::SpecIx;
use crate::target::TargetKind;

mod casting;
mod craft;
mod everywhere;
mod expressions;
mod flanking;
mod instruction;
mod malformed;
mod modifications;
mod movement;
mod rooms;
mod siege;
mod suspend;
mod trigger;
use everywhere::admits_everywhere;
pub use malformed::Malformed;
use movement::{Moved, moved_by};
use rooms::check_rooms;

type Checked = Result<(), Malformed>;

/// Both, the first failure first. `?` is not for a `const fn`.
const fn both(first: Checked, second: Checked) -> Checked {
    match first {
        Ok(()) => second,
        Err(malformed) => Err(malformed),
    }
}

impl CardDef {
    /// Whether every face says only what a game can carry out.
    ///
    /// # Errors
    ///
    /// The first mistake found ([`Malformed`]).
    pub const fn check(&self) -> Checked {
        // A prototype card's definition supplies its prototyped face after its one printed
        // face ([`Face::prototyped`]), and a card with bestow its bestowed face
        // ([`Face::bestowed`]).
        let single = matches!(self.shape, Shape::Single) && !self.faces.is_empty();
        let prototype = single && self.faces[0].has_prototype();
        let bestow = single && self.faces[0].has_bestow();
        let expected = self.shape.characteristics_count() + prototype as usize + bestow as usize;
        if self.faces.len() != expected {
            return Err(match expected {
                1 => Malformed::ExpectedOneFace,
                2 => Malformed::ExpectedTwoFaces,
                _ => Malformed::ExpectedFusedFace,
            });
        }
        let mut i = 0;
        while i < self.faces.len() {
            let face = &self.faces[i];
            let expected_use = if prototype && i == 1 {
                FaceUse::Prototype
            } else if bestow && i == 1 {
                FaceUse::Bestowed
            } else if i == 2 {
                FaceUse::Fused
            } else {
                FaceUse::of(self.shape, i == 0)
            };
            if face.use_of_face as u8 != expected_use as u8 {
                return Err(Malformed::FaceUse);
            }
            // A designation's and a dungeon's own abilities have no source object (CR 309.4c);
            // abilities in `face.grants` are granted to permanents, which do have a source.
            let has_source = !matches!(self.shape, Shape::Designation(_) | Shape::Inherent)
                && face.types.0 & crate::Types::DUNGEON.0 == 0;
            let abilities = both(
                casting::check_casting(face),
                check_abilities(face, face.abilities, has_source),
            );
            let grants = both(
                check_abilities(face, face.grants, true),
                check_excepts(face),
            );
            let rules = both(casting::conditions(face, has_source), flanking::face(face));
            let keywords = both(
                both(suspend::face(face), craft::face(face)),
                siege::face(face),
            );
            if let Err(malformed) = both(both(abilities, grants), both(rules, keywords)) {
                return Err(malformed);
            }
            i += 1;
        }
        Ok(())
    }
}

/// Whether each copy exception of `face` that gives an ability names one the face lists in
/// [`Face::grants`] ([`CopyChange::Has`]).
const fn check_excepts(face: &Face) -> Checked {
    let mut i = 0;
    while i < face.excepts.len() {
        let changes = face.excepts[i].0;
        let mut j = 0;
        while j < changes.len() {
            if let CopyChange::Has(ix) = changes[j]
                && ix.index() >= face.grants.len()
            {
                return Err(Malformed::Copy);
            }
            j += 1;
        }
        i += 1;
    }
    Ok(())
}

const fn check_abilities(face: &Face, abilities: &[Ability], has_source: bool) -> Checked {
    if let Err(malformed) = check_rooms(face, abilities) {
        return Err(malformed);
    }
    let mut i = 0;
    while i < abilities.len() {
        let scope = Scope {
            face,
            ability: &abilities[i],
            for_a_player: abilities[i].replaces_draws(),
            for_an_object: false,
            has_source: has_source && abilities[i].room_of().is_none(),
            moved: Moved::NONE,
        };
        if let Err(malformed) = scope.ability() {
            return Err(malformed);
        }
        // Unearth names its delayed exile by index, which must be unearth's own.
        if let Some(exile) = abilities[i].unearth_exile_index()
            && !(exile.index() < abilities.len() && abilities[exile.index()].is_unearth_exile())
        {
            return Err(Malformed::Delayed);
        }
        i += 1;
    }
    Ok(())
}

/// Checks every own ability on every face of `emblem` with no source object: an emblem sits
/// in the command zone and has no source ([`Malformed::NeedsSource`]). Its `face.grants` are
/// granted to permanents, which do have a source, and are already checked by `emblem.check()`.
const fn check_emblem(emblem: &CardDef) -> Checked {
    let mut i = 0;
    while i < emblem.faces.len() {
        let face = &emblem.faces[i];
        if let Err(malformed) = check_abilities(face, face.abilities, false) {
            return Err(malformed);
        }
        i += 1;
    }
    Ok(())
}

/// Whether a cost asks for no mana. [`crate::ManaCost::is_zero`] is not for a `const fn`.
const fn no_mana(cost: &Cost) -> bool {
    let mana = &cost.mana;
    let mut symbols = 0;
    let mut i = 0;
    while i < mana.symbols.len() {
        symbols += mana.symbols[i] as u16;
        i += 1;
    }
    mana.generic == 0 && mana.x == 0 && symbols == 0 && mana.hybrid.is_empty()
}

/// Where an expression is read: the ability it is part of, on its face.
#[derive(Clone, Copy)]
struct Scope<'a> {
    face: &'a Face,
    ability: &'a Ability,
    /// Within an [`Effect::ForEachPlayer`].
    for_a_player: bool,
    /// Within an [`Effect::ForEachObject`].
    for_an_object: bool,
    /// Whether the ability has a source object (false for dungeon rooms, emblems and
    /// designations).
    has_source: bool,
    /// What the instructions before this one may have moved.
    moved: Moved,
}

/// Zone prohibitions need a source zone and a prohibition timing.
const fn valid_rule(rule: Option<&crate::RuleChange>) -> bool {
    if let Some(rule) = rule
        && let crate::Governed::CastFromZone { zones, .. }
        | crate::Governed::EnterFromZone { from: zones, .. } = rule.what
    {
        matches!(rule.when, crate::When::Never)
            && !zones.is_empty()
            && crate::ZoneSet::ALL.includes(zones)
    } else {
        true
    }
}

impl Scope<'_> {
    const fn ability(self) -> Checked {
        if let Err(error) = trigger::check(self.ability) {
            return Err(error);
        }
        if !valid_rule(self.ability.rule()) {
            return Err(Malformed::Rules);
        }
        if let Some(amount) = self.ability.cost_reduction()
            && let Err(error) = self.amount(amount)
        {
            return Err(error);
        }
        if let Some(modal) = self.ability.modes() {
            let mut checked = match modal.extra {
                Some(extra) => Scope {
                    for_a_player: false,
                    for_an_object: false,
                    ..self
                }
                .condition(&extra.condition),
                None => Ok(()),
            };
            let mut i = 0;
            while i < modal.modes.len() {
                checked = both(
                    checked,
                    Scope {
                        ability: &modal.modes[i].ability(),
                        ..self
                    }
                    .ability(),
                );
                i += 1;
            }
            return checked;
        }
        let condition = match self.ability.condition() {
            Some(condition) => Scope {
                for_a_player: false,
                for_an_object: false,
                ..self
            }
            .condition(condition),
            None => Ok(()),
        };
        let layer = match self.ability.layer() {
            Some(layer) => self.layer(layer),
            None => Ok(()),
        };
        let body = match self.ability.body() {
            Behavior::Data(effect) => match self.effect(effect) {
                Ok(_) => Ok(()),
                Err(malformed) => Err(malformed),
            },
            Behavior::Custom(_) => Ok(()),
        };
        let copy = match self.ability.replacement() {
            Some(replacement) => match replacement.rewrite {
                Rewrite::EnterAsCopy {
                    except: Some(ix), ..
                } if ix.index() >= self.face.excepts.len() => Err(Malformed::Copy),
                Rewrite::None
                | Rewrite::ToZone(_)
                | Rewrite::ToZoneWithCounter(..)
                | Rewrite::EntersTapped
                | Rewrite::EntersPrepared
                | Rewrite::Sunburst
                | Rewrite::EntersTappedUnlessFewLands(_)
                | Rewrite::EntersTappedUnlessYouControl(..)
                | Rewrite::EntersTappedUnlessPayLife(_)
                | Rewrite::EntersWithCounters(
                    _,
                    Amount::Fixed(_)
                    | Amount::X
                    | Amount::Count(
                        Objects::ExiledWithThis | Objects::Matching(Objects::ExiledWithThis, _),
                    ),
                )
                | Rewrite::Instead
                | Rewrite::Dredge(_)
                | Rewrite::Choose(..)
                | Rewrite::MaySkipTurnToUntap
                | Rewrite::Multiply(_)
                | Rewrite::Plus(_)
                | Rewrite::PreventAll
                | Rewrite::EntersUnless { .. }
                | Rewrite::Devour { .. }
                | Rewrite::EnterAsCopy { .. }
                | Rewrite::RevealAndShuffleIntoLibrary => Ok(()),
                Rewrite::EntersWithCounters(_, Amount::TimesKicked) => self.kicked_counters(),
                Rewrite::EntersWithCounters(..) => Err(Malformed::EntersWith),
                // Madness's discard works in the hand, and only with a madness cost to cast for.
                Rewrite::Madness => self.madness(),
            },
            None => Ok(()),
        };
        both(
            both(both(condition, self.ability_targets()), both(layer, body)),
            both(copy, self.rule_filter()),
        )
    }

    /// Whether each target of an ability on the stack has no filter: what a filter says is
    /// about objects and players, and no rule reads it of an ability.
    const fn ability_targets(self) -> Checked {
        let targets = self.ability.targets();
        let mut i = 0;
        while i < targets.len() {
            if targets[i].required() > targets[i].count
                || (targets[i].kind.abilities().is_some()
                    && !matches!(targets[i].kind, TargetKind::SpellOrTriggeredAbility)
                    && !matches!(targets[i].filter, Filter::Any))
            {
                return Err(Malformed::Target);
            }
            if let Err(malformed) = self.filter(&targets[i].filter) {
                return Err(malformed);
            }
            i += 1;
        }
        Ok(())
    }

    const fn layer(self, layer: &LayerSpec) -> Checked {
        let self_static = layer.is_off_battlefield_self_static();
        let condition = match &layer.condition {
            Some(condition) => self.condition(condition),
            None => Ok(()),
        };
        let mut modifications = if layer.modifications.is_empty() {
            Err(Malformed::NoModification)
        } else {
            flanking::grant(self.face, layer.modifications)
        };
        let mut i = 0;
        while i < layer.modifications.len() {
            let modification = &layer.modifications[i];
            if self_static
                && !matches!(
                    modification,
                    Modification::AddTypes(_)
                        | Modification::AddSubtypeWord(_)
                        | Modification::AddEveryCreatureType
                        | Modification::AddColorWords(_)
                        | Modification::SetBasePt(..)
                )
            {
                return Err(Malformed::OffBattlefieldSelfStatic);
            }
            let checked = match modification {
                Modification::LoseAbility(ability) => {
                    if matches!(layer.affected, Objects::This)
                        && ability.index() < self.face.abilities.len()
                    {
                        Ok(())
                    } else {
                        Err(Malformed::Lost)
                    }
                }
                modification @ (Modification::Control
                | Modification::AddTypes(_)
                | Modification::AddSupertypes(_)
                | Modification::RemoveTypes(_)
                | Modification::SetTypes(_)
                | Modification::AddSubtypeWord(_)
                | Modification::SetSubtypeWord(_)
                | Modification::SetLandTypeWords(_)
                | Modification::AddKeywords(_)
                | Modification::Grant(_)
                | Modification::SetPower(_)
                | Modification::SetPt(..)
                | Modification::ModifyPt(..)
                | Modification::ModifyPtBy(..)
                | Modification::LoseAllAbilities
                | Modification::SetColorWords(_)
                | Modification::AddColorWords(_)
                | Modification::AddChosenColor
                | Modification::SetBasePt(..)
                | Modification::SwitchPt
                | Modification::AddProtection(_)
                | Modification::GrantEscape
                | Modification::GrantRetrace
                | Modification::AddEveryCreatureType
                | Modification::Lend(_)) => self.modification(modification),
            };
            modifications = both(modifications, checked);
            i += 1;
        }
        let affected = match &layer.affected {
            Objects::Everywhere(filter) => {
                if admits_everywhere(layer) {
                    self.filter(filter)
                } else {
                    Err(Malformed::Everywhere)
                }
            }
            affected @ (Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::LibraryTop { .. }
            | Objects::Matching(..)
            | Objects::ExceptThose(_)
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked
            | Objects::DrawnThisTurn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::All { .. }
            | Objects::InZoneOf { .. }
            | Objects::CardsIn { .. }
            | Objects::Paid(_)
            | Objects::Other(_)) => self.objects(affected),
        };
        both(affected, both(condition, modifications))
    }

    /// Instructions in the order written (CR 608.2c): each is read after what those before
    /// it moved, and what they have moved by the end is the answer.
    const fn effects(self, effects: &[Effect]) -> Result<Moved, Malformed> {
        let mut scope = self;
        let mut i = 0;
        while i < effects.len() {
            match scope.effect(&effects[i]) {
                Ok(moved) => scope = Scope { moved, ..scope },
                Err(malformed) => return Err(malformed),
            }
            i += 1;
        }
        Ok(scope.moved)
    }

    /// A results table: what whichever row runs may have moved, with what was moved before it.
    const fn table(self, rows: &[crate::DieResult]) -> Result<Moved, Malformed> {
        let mut moved = self.moved;
        let mut row = 0;
        while row < rows.len() {
            match self.effects(rows[row].effect) {
                Ok(row_moved) => moved = moved.or(row_moved),
                Err(malformed) => return Err(malformed),
            }
            row += 1;
        }
        Ok(moved)
    }

    /// An instruction: itself, and then the instructions it holds. What it may have moved
    /// by its end, with what was moved before it.
    const fn effect(self, effect: &Effect) -> Result<Moved, Malformed> {
        if let Err(malformed) = self.instruction(effect) {
            return Err(malformed);
        }
        match effect.branches() {
            Branches::Sequence(effects) => self.effects(effects),
            Branches::If {
                condition,
                then,
                otherwise,
            } => {
                if let Err(malformed) = self.condition(condition) {
                    return Err(malformed);
                }
                let then = match self.effect(then) {
                    Ok(moved) => moved,
                    Err(malformed) => return Err(malformed),
                };
                match otherwise {
                    Some(otherwise) => match self.effect(otherwise) {
                        Ok(moved) => Ok(then.or(moved)),
                        Err(malformed) => Err(malformed),
                    },
                    None => Ok(then),
                }
            }
            Branches::May(effect) | Branches::WhenFound(effect) => self.effect(effect),
            Branches::Unless(effect, cost) => {
                if let Err(malformed) = self.resolution_cost(cost) {
                    return Err(malformed);
                }
                self.effect(effect)
            }
            // Read a second time after what one player's turn at it moved, as the next
            // player's is.
            Branches::ForEachPlayer(effect) => {
                let each = Scope {
                    for_a_player: true,
                    ..self
                };
                match each.effect(effect) {
                    Ok(moved) => Scope { moved, ..each }.effect(effect),
                    Err(malformed) => Err(malformed),
                }
            }
            // Read a second time after what the turn at it of one object moved, as the next
            // object's is.
            Branches::ForEachObject(effect) => {
                let each = Scope {
                    for_an_object: true,
                    ..self
                };
                match each.effect(effect) {
                    Ok(moved) => Scope { moved, ..each }.effect(effect),
                    Err(malformed) => Err(malformed),
                }
            }
            // Each pass after the first, and the condition read after a pass, see what the
            // pass before moved.
            Branches::Repeat {
                body,
                condition,
                action,
            } => {
                let mut after = match self.effect(body) {
                    Ok(moved) => Scope { moved, ..self },
                    Err(malformed) => return Err(malformed),
                };
                if let Some(condition) = condition
                    && let Err(malformed) = after.condition(condition)
                {
                    return Err(malformed);
                }
                if let Some(action) = action {
                    match after.effect(action) {
                        Ok(moved) => after.moved = moved,
                        Err(malformed) => return Err(malformed),
                    }
                    match after.effect(body) {
                        Ok(moved) => after.moved = moved,
                        Err(malformed) => return Err(malformed),
                    }
                    if let Some(condition) = condition
                        && let Err(malformed) = after.condition(condition)
                    {
                        return Err(malformed);
                    }
                    after.effect(action)
                } else {
                    after.effect(body)
                }
            }
            // Each row is read after what the instructions before the roll moved, and the
            // answer is what any one of them may have moved.
            Branches::Table(rows) => self.table(rows),
            Branches::Single => Ok(match moved_by(effect) {
                Some(objects) => self.moved.with(objects),
                None => self.moved,
            }),
        }
    }

    /// A cost paid as an effect resolves ([`Effect::Unless`]): mana alone, an amount of life
    /// alone, a discard from hand, or a sacrifice from the battlefield. An object payment
    /// takes one item accepted by its filter.
    const fn resolution_cost(self, cost: &Cost) -> Checked {
        match cost.parts() {
            [] => Ok(()),
            [CostPart::Life(n)] if *n > 0 && no_mana(cost) => Ok(()),
            [
                CostPart::Chosen(
                    action,
                    Chosen {
                        zone,
                        filter,
                        other: false,
                        measure: Measure::Count(1),
                    },
                ),
            ] if no_mana(cost)
                && matches!(
                    (action, zone),
                    (CostAction::Discard, Zone::Hand) | (CostAction::Sacrifice, Zone::Battlefield)
                ) =>
            {
                self.filter(filter)
            }
            _ => Err(Malformed::Cost),
        }
    }

    /// The kind of thing the ability's `target`th target is, if it has one.
    const fn target(self, target: SpecIx) -> Option<TargetKind> {
        let targets = self.ability.targets();
        if target.index() < targets.len() {
            Some(targets[target.index()].kind)
        } else {
            None
        }
    }

    const fn objects(self, objects: &Objects) -> Checked {
        match objects {
            Objects::This
            | Objects::AttachedTo
            | Objects::Those
            | Objects::LastOfThose
            | Objects::Paid(_)
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked => Ok(()),
            Objects::Each if self.for_an_object => Ok(()),
            Objects::Each => Err(Malformed::Each),
            Objects::TriggeredOn | Objects::TriggeredOnIn(_) => match self.ability.trigger() {
                Some(_) => Ok(()),
                None => Err(Malformed::TriggeredOn),
            },
            Objects::Carried | Objects::CarriedYouControl => match self.ability.trigger() {
                Some(trigger) if trigger.delayed => Ok(()),
                _ => Err(Malformed::Carried),
            },
            Objects::Target(target) => match self.target(*target) {
                None | Some(TargetKind::Player) => Err(Malformed::Target),
                Some(_) => Ok(()),
            },
            Objects::All { filter, .. } => self.filter(filter),
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => match zone {
                Zone::Battlefield | Zone::Library | Zone::Hand | Zone::Graveyard => {
                    both(self.players(players), self.filter(filter))
                }
                Zone::Exile | Zone::Stack | Zone::Nowhere | Zone::Merged | Zone::Command => {
                    Err(Malformed::ZoneOf)
                }
            },
            Objects::CardsIn { players, .. }
            | Objects::LibraryTop { players, .. }
            | Objects::DrawnThisTurn(players) => self.players(players),
            Objects::Everywhere(_) => Err(Malformed::Everywhere),
            Objects::Other(objects) | Objects::ExceptThose(objects) => self.objects(objects),
            Objects::Matching(objects, filter) => both(self.objects(objects), self.filter(filter)),
        }
    }

    const fn conditions(self, conditions: &[Condition]) -> Checked {
        let mut i = 0;
        while i < conditions.len() {
            if let Err(malformed) = self.condition(&conditions[i]) {
                return Err(malformed);
            }
            i += 1;
        }
        Ok(())
    }

    const fn condition(self, condition: &Condition) -> Checked {
        match condition {
            Condition::AbilityNotUsedThisTurn | Condition::EchoDue if !self.has_source => {
                Err(Malformed::NeedsSource)
            }
            Condition::Did
            | Condition::WonFlip
            | Condition::WonClash
            | Condition::SpentMana(_)
            | Condition::ItIs(_)
            | Condition::AbilityNotUsedThisTurn
            | Condition::EchoDue => Ok(()),
            Condition::DrewInDrawStep(players)
            | Condition::TurnOf(players)
            | Condition::StartingPlayer(players)
            | Condition::Holds(players, _)
            | Condition::RingTempted { players, .. }
            | Condition::CompletedDungeon(players)
            | Condition::CompletedDungeonNamed(players, _)
            | Condition::AttackedThisTurn(players)
            | Condition::GainedLifeThisTurn(players)
            | Condition::DealtDamageThisTurn(players)
            | Condition::LostLifeThisTurn(players)
            | Condition::CastSpellOfColor(players, _)
            | Condition::PermanentLeftBattlefield(players) => self.players(players),
            Condition::Paid(kind) => {
                let casting = self.face.casting;
                let mut i = 0;
                let mut kickers = 0u8;
                while i < casting.len() {
                    let paid = if matches!(casting[i], CastingOption::Kicker { .. }) {
                        kickers += 1;
                        Some(if kickers == 1 {
                            CastingKind::Kicker
                        } else {
                            CastingKind::SecondKicker
                        })
                    } else {
                        casting[i].kind()
                    };
                    if let Some(paid) = paid
                        && paid.index() == kind.index()
                    {
                        return Ok(());
                    }
                    i += 1;
                }
                Err(Malformed::Paid)
            }
            Condition::Compare(left, _, right) => both(self.amount(left), self.amount(right)),
            Condition::Is(objects, filter) => both(
                self.unmoved(objects),
                both(self.objects(objects), self.filter(filter)),
            ),
            Condition::EnteredThisTurn(objects)
            | Condition::Token(objects)
            | Condition::OnBattlefield(objects)
            | Condition::Cast(objects)
            | Condition::Monstrous(objects)
            | Condition::Paired(objects)
            | Condition::Renowned(objects) => both(self.unmoved(objects), self.objects(objects)),
            // What a resolution moved is read where it went (CR 701.17c).
            Condition::HasChosenName(objects) => self.objects(objects),
            // What a resolution moved is read from its last known information (CR 608.2h).
            Condition::WasControlledBy(objects, _) => self.objects(objects),
            Condition::MeldPair(partner) => self.filter(partner),
            Condition::Not(condition) => self.condition(condition),
            Condition::All(conditions) | Condition::Any(conditions) => self.conditions(conditions),
        }
    }

    const fn filters(self, filters: &[Filter]) -> Checked {
        let mut i = 0;
        while i < filters.len() {
            if let Err(malformed) = self.filter(&filters[i]) {
                return Err(malformed);
            }
            i += 1;
        }
        Ok(())
    }

    const fn filter(self, filter: &Filter) -> Checked {
        match filter {
            Filter::Whose(players) | Filter::Owned(players) => self.players(players),
            Filter::Not(filter) => self.filter(filter),
            Filter::All(filters) | Filter::AnyOf(filters) => self.filters(filters),
            Filter::ManaValueIs(_) => Err(Malformed::ManaValueIs),
            Filter::ManaValueGreaterThan(_) => Err(Malformed::ManaValueGreaterThan),
            Filter::ManaValueAtMostOf(amount) => self.amount(amount),
            Filter::SameNameAs(objects) => self.objects(objects),
            Filter::Any
            | Filter::Types(_)
            | Filter::Supertypes(_)
            | Filter::SubtypeWord(_)
            | Filter::ColorWords(_)
            | Filter::Colorless
            | Filter::Colored
            | Filter::Attacking
            | Filter::Unblocked
            | Filter::EnteredThisTurn
            | Filter::AttackedThisTurn
            | Filter::WithCounter(_)
            | Filter::Tapped
            | Filter::Token
            | Filter::Commander
            | Filter::HasChosenName
            | Filter::Named(_)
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
            | Filter::RingBearer(_)
            | Filter::FaceDown
            | Filter::InZone(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
