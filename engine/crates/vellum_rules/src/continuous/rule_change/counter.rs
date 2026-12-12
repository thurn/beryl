//! Rules that protect spells controlled by an affected player.
//!
//! Implements: none. Reads rule changes when a spell would be countered.

use vellum_card::{Filter, Governed, Objects, RuleChange, Words};
use vellum_kernel::effects::{Affects, Payload};
use vellum_kernel::reference::Spell;

use super::{Evaluate, GameTable, Layout, Rules, Seat, State, filter, maker_of, player_rules_of};

/// Whether a rule protects the spell as it exists on the stack (see CR 701.6a).
pub(super) fn protects_spell<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spell: Spell<L>,
    controller: Seat,
    of_kind: Rules,
) -> bool {
    let active = s.rules_for(controller).common(of_kind);
    if active.is_empty() {
        return false;
    }

    let matches = |rule: &RuleChange, you, words: &Words| {
        let Governed::Counter(Objects::All { filter, .. }) = rule.what else {
            unreachable!("a rule that protects a player's spells");
        };
        matches_spell(filter, s, t, spell, you, words)
    };
    s.effects().iter().any(|effect| {
        matches!(effect.payload, Payload::Rule(id)
            if active.contains(id) && effect.affected == Affects::Player(controller)
                && matches(t.rule(id), controller, &Words::NONE))
    }) || s.permanents_with_derived().any(|(slot, derived)| {
        let made = player_rules_of(s, t, slot).common(active);
        made.iter().any(|id| {
            let rule = t.rule(id);
            if !filter::is_for(&rule.players, controller, derived.controller)
                || !matches(rule, derived.controller, &s.words_of(slot))
            {
                return false;
            }
            let maker = maker_of(s, t, slot, id);
            #[cfg(debug_assertions)]
            if let Some((_, ability)) = maker {
                crate::coverage::hit(ability);
            }
            maker.is_some()
        })
    })
}

/// Read color from the spell's derived characteristics, including effects that reach the
/// stack and characteristic-defining abilities such as devoid (see CR 702.114a).
fn matches_spell<L: Layout>(
    filter: Filter,
    s: &State<L>,
    t: &GameTable,
    spell: Spell<L>,
    you: Seat,
    words: &Words,
) -> bool {
    let matches = |&filter| matches_spell(filter, s, t, spell, you, words);
    match filter {
        Filter::ColorWords(colors) => s.colors(t, spell.slot()).intersects(colors.read(words)),
        Filter::Not(inner) => !matches(inner),
        Filter::All(filters) => filters.iter().all(matches),
        Filter::AnyOf(filters) => filters.iter().any(matches),
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_) => filter.matches(s, t, spell.slot(), you, words),
        Filter::Keywords(_)
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked => unreachable!("the table only accepts spell characteristics"),
    }
}
