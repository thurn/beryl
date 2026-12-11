//! A decision's scores in candidate order, as the rollout policy collects them to choose.

/// A decision's scores in candidate order. Up to [`ON_STACK`] of them, as nearly every
/// decision has, are kept on the stack and allocate nothing. A decision with more moves them
/// all to the heap: a fixed array of 256 once took a 257th score past its end, and the search
/// thread that collected it panicked.
pub(crate) struct ScoreList {
    list: [Option<i32>; ON_STACK],
    len: usize,
    /// Every score, once there are more than [`ON_STACK`]; empty until then.
    spilled: Vec<Option<i32>>,
}

/// How many scores a [`ScoreList`] keeps on the stack.
const ON_STACK: usize = 256;

impl ScoreList {
    pub(super) fn new() -> ScoreList {
        ScoreList {
            list: [None; ON_STACK],
            len: 0,
            spilled: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, score: Option<i32>) {
        if self.spilled.is_empty()
            && let Some(place) = self.list.get_mut(self.len)
        {
            *place = score;
            self.len += 1;
            return;
        }
        if self.spilled.is_empty() {
            self.spilled.extend_from_slice(&self.list);
        }
        self.spilled.push(score);
    }

    pub(super) fn as_slice(&self) -> &[Option<i32>] {
        if self.spilled.is_empty() {
            &self.list[..self.len]
        } else {
            &self.spilled
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decision of more candidates than the stack holds keeps every score, in order.
    #[test]
    fn keeps_every_score_past_the_stack() {
        for count in [0, 1, ON_STACK, ON_STACK + 1, 1000] {
            let mut scores = ScoreList::new();
            let want: Vec<Option<i32>> = (0..count)
                .map(|i| (i % 3 != 0).then_some(i as i32))
                .collect();
            for &s in &want {
                scores.push(s);
            }
            assert_eq!(scores.as_slice(), want.as_slice(), "{count} scores");
        }
    }
}
