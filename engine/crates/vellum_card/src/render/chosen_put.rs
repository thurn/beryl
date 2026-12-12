//! A pick among the cards a set holds that pass a filter, then the card picked put onto the
//! battlefield: "put a creature card from among them onto the battlefield".

use super::Ctx;
use super::filters::Kind;
use super::words::counted;
use crate::effect::{Effect, Objects, Players, PutOnto};

impl Ctx {
    /// "Put a creature card from among them onto the battlefield with three +1/+1 counters on
    /// it": a pick among the members of a set that pass a filter ([`Objects::Matching`]),
    /// then the card picked put onto the battlefield under its owner's control. The set is
    /// "them" when the instruction before revealed or exiled it. `None` for any other pair.
    pub(super) fn chosen_put(
        &mut self,
        previous: Option<&Effect>,
        choose: &Effect,
        next: &Effect,
    ) -> Option<String> {
        let (
            &Effect::Choose {
                player,
                among: Objects::Matching(set, filter),
                optional,
                hidden: false,
                ..
            },
            &Effect::PutOntoBattlefield(&PutOnto {
                objects: Objects::Those,
                under,
                tapped,
                linked: false,
                attacking: None,
                counters,
            }),
        ) = (choose, next)
        else {
            return None;
        };
        // "Put a creature card exiled with this creature onto the battlefield under your
        // control" (Emperor of Bones): the pick is among the cards this object exiled, which
        // the text says as a phrase on the noun, not as "from among".
        let linked_exile = *set == Objects::ExiledWithThis;
        let said = matches!(previous, Some(&(Effect::Reveal(o) | Effect::Exile(o))) if o == *set);
        self.may |= optional;
        let tapped = if tapped { " tapped" } else { "" };
        let counters = counters.map_or_else(String::new, |(kind, n)| {
            let name = kind.name();
            let what = counted(n, &format!("{name} counter"), &format!("{name} counters"));
            format!(" with {what} on it")
        });
        let kind = Kind::of_matching(*set);
        let clause = self.clause(player, ("put", "puts"), |c| {
            let noun = c.noun(filter, kind).indefinite(kind);
            let among = if said {
                "them".to_owned()
            } else if linked_exile {
                format!("exiled with {}", c.this_word())
            } else {
                c.objects(*set)
            };
            let control = match under {
                Some(Players::You) => " under your control",
                _ => "",
            };
            if linked_exile {
                format!("{noun} {among} onto the battlefield{tapped}{control}{counters}")
            } else {
                format!("{noun} from among {among} onto the battlefield{tapped}{control}{counters}")
            }
        });
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        if linked_exile {
            // One card was put, so Oracle text names it "it" after: "It gains haste.
            // Sacrifice it at the beginning of the next end step."
            self.put_from_hand = Some("it".to_owned());
        }
        Some(clause)
    }
}
