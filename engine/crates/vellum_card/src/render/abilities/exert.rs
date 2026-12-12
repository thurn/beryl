//! Exert's paragraph: the optional cost to attack and its linked "when you do" ability.

use super::{Ability, Ctx, sentences};

impl Ctx {
    /// An exert ability's whole paragraph ([`Ability::exert`]), with the linked ability the
    /// same paragraph prints after it (CR 701.43d) and Oracle's reminder text where `reminder`
    /// asks for it: "You may exert this creature as it attacks. When you do, it deals 4 damage
    /// to target non-Dragon creature an opponent controls. (An exerted creature won't untap
    /// during your next untap step.)"
    pub(super) fn exert_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let linked = ability.exert_linked()?;
        let mut text = format!("You may exert {} as it attacks.", self.this);
        if let Some(ability) = linked {
            let clauses = self.reflexive_after(None, ability, true);
            text.push(' ');
            text.push_str(&sentences(&clauses));
        }
        if reminder {
            text.push_str(" (An exerted creature won't untap during your next untap step.)");
        }
        Some(text)
    }
}
