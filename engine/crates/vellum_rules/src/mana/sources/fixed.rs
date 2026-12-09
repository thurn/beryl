//! Source classes for a payment whose caller supplies the eligible permanents.
//!
//! Implements: none. Groups interchangeable inputs to the mana planner.

use super::{Bitboard, Class, Layout, NO_TWIN, Sources};
use crate::layout::Large;

impl Sources<Large> {
    /// Groups already eligible sources whose only modeled use is producing mana.
    pub(in crate::mana) fn from_fixed(sources: &[crate::mana::FixedSource]) -> Self {
        use crate::ids::SlotId as _;

        let mut out = Sources::<Large>::default();
        for (index, source) in sources.iter().enumerate() {
            let slot = <Large as Layout>::Slot::from_index(index);
            let kinds = source.kinds;
            let amount = source.amount;
            let rank = u8::try_from(kinds.count_ones()).expect("six kinds") * 2;
            out.has_several |= amount > 1;
            if let Some(class) = out
                .classes
                .iter_mut()
                .find(|class| class.kinds == kinds && class.amount == amount && class.has_room(1))
            {
                class.members.insert(slot);
                class.count += 1;
            } else {
                out.classes.push(Class {
                    kinds,
                    amount,
                    rank,
                    count: 1,
                    members: Bitboard::single(slot),
                    least: crate::query::DefinitionKey::default(),
                    flags: 0,
                    twin: NO_TWIN,
                });
            }
        }
        out.classes.sort_by_key(|class| class.rank);
        out
    }
}
