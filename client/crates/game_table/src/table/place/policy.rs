//! When battlefield twins can share a pile, as in the web interface's `sideGroups`.

use vellum_protocol::protocol::{
    CardType, ObjectId, ObjectView, PlayerView, RowName, Side, StackItem, TargetRef, ZoneName,
};
use vellum_protocol::script::Entry;

use super::super::rows::{plain, twins};
use super::{Group, Zones, side_index};
use crate::table::MAX_SIDES;

/// Each controller needs this many lands before twins share piles in their lands row (UI
/// Conventions, exception 5). How many creatures they need is the layout's
/// (`Layout::creatures_piled_from`).
const LANDS_PILED: usize = 7;

/// The most creatures any layout has a controller wait for before alike creatures pile
/// (`Layout::creatures_piled_from`): a layout whose rows have room for a few creatures side by
/// side waits for seven, as for lands, since a pile hides how many there are.
pub const MOST_CREATURES_UNPILED: usize = 7;

/// The rows whose twins pile only once their controller has enough permanents of their kind,
/// with the card type that counts toward it.
const COUNTED: [(RowName, CardType); 2] = [
    (RowName::Lands, CardType::Land),
    (RowName::Creatures, CardType::Creature),
];

pub(super) enum StackItems<'a> {
    View(&'a PlayerView),
    Played(&'a [Entry]),
}

/// The rules that decide which battlefield cards can share a pile.
#[derive(Default)]
pub struct PileRules {
    /// How many of each kind [`COUNTED`] names a side needs before that row piles.
    from: [usize; COUNTED.len()],
    /// Whether each side's counted rows pile, by side and then in [`COUNTED`]'s order.
    counted: [[bool; COUNTED.len()]; MAX_SIDES],
    named: Vec<ObjectId>,
    // Reused for the next replay step, while the rules in force keep their names.
    scratch: Vec<ObjectId>,
}

impl Zones<'_> {
    /// The rules for these zones, where alike creatures pile once a side has
    /// `creatures_from` creatures.
    pub(super) fn pile_rules(&self, creatures_from: usize) -> PileRules {
        let mut rules = PileRules {
            from: [LANDS_PILED, creatures_from],
            ..PileRules::default()
        };
        self.fill_pile_rules(&mut rules);
        rules
    }

    fn fill_pile_rules(&self, rules: &mut PileRules) {
        rules.counted = piled_rows(
            self.battlefield.iter().filter_map(|&slot| self.get(slot)),
            rules.from,
        );
        self.stack_names(&mut rules.named);
    }

    fn stack_names(&self, names: &mut Vec<ObjectId>) {
        match self.stack_items {
            StackItems::View(view) => stack_names(names, view.stack_with_resolving()),
            StackItems::Played(stack) => stack_names(names, stack.iter().map(|entry| &entry.item)),
        }
    }
}

impl PileRules {
    /// Reads the land and creature counts and stack references that affect piling in `view`,
    /// where alike creatures pile once a side has `creatures_from` creatures.
    pub fn of_view(view: &PlayerView, creatures_from: usize) -> Self {
        let permanents = view
            .objects
            .iter()
            .filter(|object| object.zone == ZoneName::Battlefield);
        let from = [LANDS_PILED, creatures_from];
        let mut rules = Self {
            from,
            counted: piled_rows(permanents, from),
            ..Self::default()
        };
        stack_names(&mut rules.named, view.stack_with_resolving());
        rules
    }

    /// Applies the replay's new pile rules and marks any additional rows that need placement.
    pub fn update(
        &mut self,
        zones: &Zones,
        dirty: &mut [bool; Group::ALL.len()],
        counts_may_change: bool,
    ) {
        if counts_may_change {
            let counted = piled_rows(
                zones.battlefield.iter().filter_map(|&slot| zones.get(slot)),
                self.from,
            );
            for index in 0..MAX_SIDES {
                let side = Side::new(u8::try_from(index).expect("at most `MAX_SIDES` sides"));
                for (index, (row, _)) in COUNTED.into_iter().enumerate() {
                    if self.counted[side_index(side)][index] != counted[side_index(side)][index] {
                        dirty[Group::Row { side, row }.index()] = true;
                    }
                }
            }
            self.counted = counted;
        }
        if dirty[Group::Stack.index()] {
            zones.stack_names(&mut self.scratch);
            self.mark_named_changes(zones, dirty);
            std::mem::swap(&mut self.scratch, &mut self.named);
        }
    }

    /// The sorted slots that stand alone in a row whose twins can pile.
    pub fn for_group(&self, group: Group) -> Option<&[ObjectId]> {
        match group {
            Group::Row { side, row }
                if COUNTED
                    .iter()
                    .position(|&(counted, _)| counted == row)
                    .is_none_or(|index| self.counted[side_index(side)][index]) =>
            {
                Some(&self.named)
            }
            _ => None,
        }
    }

    /// Whether both sets of rules give these objects the same opportunity to pile.
    pub(super) fn same_for_row(&self, known: &Self, group: Group, objects: &[&ObjectView]) -> bool {
        match (self.for_group(group), known.for_group(group)) {
            (Some(named), Some(was)) if named != was => ![(named, was), (was, named)]
                .into_iter()
                .any(|(named, free)| {
                    objects.iter().copied().any(|object| {
                        named.binary_search(&object.slot).is_ok()
                            && free.binary_search(&object.slot).is_err()
                            && pile_twin(object, objects.iter().copied(), free)
                    })
                }),
            (named, was) => named == was,
        }
    }

    /// Re-place a named permanent's row when it must leave or may rejoin a pile.
    fn mark_named_changes(&self, zones: &Zones, dirty: &mut [bool; Group::ALL.len()]) {
        if self.named == self.scratch {
            return;
        }
        for (was, now) in [(&self.named, &self.scratch), (&self.scratch, &self.named)] {
            for &slot in was.iter().filter(|slot| now.binary_search(slot).is_err()) {
                let Some(object) = zones.get(slot) else {
                    continue;
                };
                let Some(group @ Group::Row { .. }) = Group::of(object) else {
                    continue;
                };
                if dirty[group.index()] || self.for_group(group).is_none() {
                    continue;
                }
                let row = zones
                    .battlefield
                    .iter()
                    .filter_map(|&slot| zones.get(slot))
                    .filter(|other| Group::of(other) == Some(group));
                if pile_twin(object, row, now) {
                    dirty[group.index()] = true;
                }
            }
        }
    }
}

/// Whether each side has as many permanents of each kind [`COUNTED`] names as `from` asks.
fn piled_rows<'a>(
    permanents: impl Iterator<Item = &'a ObjectView>,
    from: [usize; COUNTED.len()],
) -> [[bool; COUNTED.len()]; MAX_SIDES] {
    let mut counts = [[0; COUNTED.len()]; MAX_SIDES];
    let enough = |counts: [usize; COUNTED.len()]| {
        let mut piled = [false; COUNTED.len()];
        for (index, count) in counts.into_iter().enumerate() {
            piled[index] = count >= from[index];
        }
        piled
    };
    for object in permanents {
        for (index, (_, kind)) in COUNTED.iter().enumerate() {
            if object.types.contains(kind) {
                counts[side_index(object.controller)][index] += 1;
            }
        }
        if counts
            .iter()
            .all(|&side| enough(side).iter().all(|&piled| piled))
        {
            break;
        }
    }
    counts.map(enough)
}

fn stack_names<'a>(names: &mut Vec<ObjectId>, stack: impl Iterator<Item = &'a StackItem>) {
    names.clear();
    names.extend(stack.flat_map(|item| {
        let (source, targets) = match item {
            StackItem::Spell { targets, .. } => (None, targets),
            StackItem::Ability {
                source, targets, ..
            } => (*source, targets),
        };
        source
            .into_iter()
            .chain(targets.iter().filter_map(|target| match target {
                TargetRef::Object { slot } => Some(*slot),
                _ => None,
            }))
    }));
    names.sort_unstable();
    names.dedup();
}

fn pile_twin<'a>(
    object: &ObjectView,
    mut row: impl Iterator<Item = &'a ObjectView>,
    named: &[ObjectId],
) -> bool {
    plain(object)
        && row.any(|other| {
            twins(object, other) && plain(other) && named.binary_search(&other.slot).is_err()
        })
}
