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
        by: i16,
        amass: bool,
        cause: Option<Subject>,
    ) {
        let Some(mut object) = self.table.objects.get(&slot).cloned() else {
            return;
        };
        let had = counted(&object.counters, counter);
        let count = (had + i32::from(by)).clamp(0, i32::from(u8::MAX));
        set_counters(&mut object.counters, counter, count);
        // The counter's own change to its creature shows with it
        // ([CR 122.1a](https://yawgatog.com/resources/magic-rules/#R1221a): "A +X/+Y counter
        // on a creature ... adds X to that object's power and Y to that object's toughness.
        // Similarly, -X/-Y counters subtract from power and toughness").
        let each = match counter {
            Counter::PlusOne => count - had,
            Counter::MinusOne => had - count,
            _ => 0,
        };
        if let (Some(pt), Ok(each)) = (&mut object.pt, i8::try_from(each)) {
            pt.power = (pt.power + i32::from(each)).clamp(i32::from(i8::MIN), i32::from(i8::MAX));
            pt.toughness =
                (pt.toughness + i32::from(each)).clamp(i32::from(i8::MIN), i32::from(i8::MAX));
        }
        let tally = Tally::Counters {
            counter,
            object,
            amass,
        };
        self.emit(Act::Count { tally }, cause);
    }
}
