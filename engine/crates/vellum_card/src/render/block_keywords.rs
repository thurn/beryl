//! The keywords that trigger on blocking pairs, flanking and bushido N, as Oracle prints them.

use super::Ctx;
use crate::ability::Ability;
use crate::characteristics::Keywords;
use crate::continuous::Modification;
use crate::definition::Face;

/// Flanking's or bushido's whole ability as its keyword, with Oracle's reminder text when
/// `reminder` is set: "Bushido 2 (Whenever this creature blocks or becomes blocked, it gets
/// +2/+2 until end of turn.)".
pub(super) fn block_keyword(ability: &Ability, reminder: bool) -> Option<String> {
    if ability.is_flanking() {
        return Some(if reminder {
            "Flanking (Whenever a creature without flanking blocks this creature, the blocking \
             creature gets -1/-1 until end of turn.)"
                .to_owned()
        } else {
            "Flanking".to_owned()
        });
    }
    let n = ability.bushido_n()?;
    Some(if reminder {
        format!(
            "Bushido {n} (Whenever this creature blocks or becomes blocked, it gets +{n}/+{n} \
             until end of turn.)"
        )
    } else {
        format!("Bushido {n}")
    })
}

/// Whether `ability` of `face` says nothing in the face's text: flanking on a face whose
/// keyword line already says "Flanking" from [`Keywords::FLANKING`].
pub(super) fn said_by_keywords(face: &Face, ability: &Ability) -> bool {
    face.keywords.contains(Keywords::FLANKING) && ability.is_flanking()
}

impl Ctx {
    /// Whether `modification`, one of `modifications`, says nothing: the grant of flanking's
    /// ability beside the [`Modification::AddKeywords`] of its bit, which already says "gains
    /// flanking".
    pub(super) fn said_by_keyword_grant(
        &self,
        modification: Modification,
        modifications: &[Modification],
    ) -> bool {
        let Modification::Grant(ix) = modification else {
            return false;
        };
        self.face
            .and_then(|face| face.grants.get(ix.index()))
            .is_some_and(Ability::is_flanking)
            && modifications.iter().any(|m| {
                matches!(m, Modification::AddKeywords(keywords)
                    if keywords.contains(Keywords::FLANKING))
            })
    }
}
