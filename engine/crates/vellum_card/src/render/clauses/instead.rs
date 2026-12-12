//! "[Instruction]. If [condition], you may [alternative] instead." written from the three
//! instructions that carry it: the first sentence's instruction, a conditional "may"
//! alternative, and the first instruction again when the alternative was not done.

use super::super::Ctx;
use crate::effect::{Condition, Effect, KeywordEffect, Objects, Players};

impl Ctx {
    /// After a won clash, "you may [alternative] instead": the sequence "clash, if you win
    /// you may [alternative], if you didn't [instruction]" (Whirlpool Whelm) reads as
    /// "Clash with an opponent, then [instruction]. If you win, you may [alternative]
    /// instead." The instruction is written first so that it introduces the target and the
    /// alternative says "that creature".
    pub(super) fn may_instead_after_clash(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let [
            clash @ Effect::Keyword(KeywordEffect::Clash { .. }),
            Effect::If {
                condition: Condition::WonClash,
                then:
                    alternative @ Effect::May {
                        player: Players::You,
                        ..
                    },
                otherwise: None,
            },
            Effect::If {
                condition: Condition::Not(Condition::Did),
                then: instruction,
                otherwise: None,
            },
        ] = effects
        else {
            return None;
        };
        let clash = self.effect(clash).join(" ");
        let instruction_text = self.effect(instruction).join(" ");
        let Effect::ReturnToHand(Objects::Target(spec)) = instruction else {
            return None;
        };
        // The alternative names the object again, "that creature", not "it".
        let spec = *self.targets.get(spec.index())?;
        let noun = self.target_phrase(spec);
        let noun = noun.strip_prefix("target ").unwrap_or(&noun).to_owned();
        let mut alternative = self.conditional(Condition::WonClash, alternative, None, None);
        let last = alternative.last_mut()?;
        *last = last.replacen(" it ", &format!(" that {noun} "), 1);
        last.push_str(" instead");
        let mut clauses = vec![format!("{clash}, then {instruction_text}")];
        clauses.extend(alternative);
        Some(clauses)
    }
}
