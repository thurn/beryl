//! Updates to the marks on a permanent as counters or Class levels change.

use super::build::Builder;
use super::moves::{counted, set_counters};
use super::{Act, Fact, Subject, Tally};
use crate::protocol::{Counter, DesignationView, ObjectId};

impl Builder<'_> {
    /// A new Class level is shown before the abilities that trigger from reaching it.
    pub(super) fn level_class(&mut self, slot: ObjectId, level: u8, cause: Option<Subject>) {
        let Some(mut object) = self.table.objects.get(&slot).cloned() else {
            return;
        };
        let designation = DesignationView::Level { level };
        if let Some(current) = object
            .designations
            .iter_mut()
            .find(|designation| matches!(designation, DesignationView::Level { .. }))
        {
            *current = designation;
        } else {
            object.designations.insert(0, designation);
        }
        self.emit(
            Act::Set {
                fact: Fact::Object { object },
            },
            cause,
        );
    }

    pub(super) fn counters(
        &mut self,
        slot: ObjectId,
        counter: Counter,
        by: i64,
        amass: bool,
        cause: Option<Subject>,
    ) {
        let Some(mut object) = self.table.objects.get(&slot).cloned() else {
            return;
        };
        let had = counted(&object.counters, counter);
        let count = had.saturating_add(by).max(0);
        set_counters(&mut object.counters, counter, count);
        // The counter's own change to its creature shows with it
        // ([CR 122.1a](https://yawgatog.com/resources/magic-rules/#R1221a): "A +X/+Y counter
        // on a creature ... adds X to that object's power and Y to that object's toughness.
        // Similarly, -X/-Y counters subtract from power and toughness").
        let each = match counter {
            Counter::PlusOne => count.saturating_sub(had),
            Counter::MinusOne => had.saturating_sub(count),
            _ => 0,
        };
        if let Some(pt) = &mut object.pt {
            pt.power = pt.power.saturating_add(each);
            pt.toughness = pt.toughness.saturating_add(each);
        }
        let tally = Tally::Counters {
            counter,
            object,
            amass,
        };
        self.emit(Act::Count { tally }, cause);
    }
}
