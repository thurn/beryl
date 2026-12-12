//! The rules text of copying (a token copy of an object, and a copy of a spell), and of
//! changing the targets of a spell or ability.

use super::Ctx;
use super::abilities::other_types;
use super::filters::Kind;
use super::words::with_article;
use crate::effect::{Amount, CopyChange, Objects, Players};
use crate::filter::Filter;
use crate::index::{ExceptIx, GrantIx};

impl Ctx {
    /// "[Player] creates a token that's a copy of [object]", or "a 1/1 token copy of ...".
    pub(super) fn create_copies(
        &mut self,
        player: Players,
        of: Objects,
        count: Amount,
        except: Option<ExceptIx>,
    ) -> String {
        self.clause(player, ("create", "creates"), |c| {
            let of = c.objects(of);
            let changes = except
                .and_then(|ix| c.face?.excepts.get(ix.index()))
                .map_or(&[][..], |exception| exception.0);
            // The power and toughness the last change sets (CR 707.9b): "The final set of
            // values for that characteristic becomes part of the copiable values".
            let pt = changes.iter().rev().find_map(|change| match *change {
                CopyChange::PowerToughness(p, t) => Some((p, t)),
                CopyChange::Colors(_)
                | CopyChange::AddSubtype(_)
                | CopyChange::WithoutSupertypes(_)
                | CopyChange::Has(_)
                | CopyChange::WithoutManaCost
                | CopyChange::AddKeywords(_) => None,
            });
            let mut text = match (pt, count) {
                (Some((p, t)), _) => {
                    format!("{} token copy of {of}", with_article(&format!("{p}/{t}")))
                }
                (None, Amount::Fixed(1)) => format!("a token that's a copy of {of}"),
                (None, count) => {
                    let tokens = c.count_of(count, "token", "tokens");
                    format!("{tokens} that are copies of {of}")
                }
            };
            let mut exceptions = changes
                .iter()
                .filter(|change| !matches!(change, CopyChange::PowerToughness(..)))
                .map(|&change| c.copy_change(change, count != Amount::Fixed(1)))
                .peekable();
            if exceptions.peek().is_some() {
                text.push_str(", except ");
                text.push_str(&exceptions.collect::<Vec<_>>().join(" and "));
            }
            text
        })
    }

    /// "Copy [spells], except that the copy is red. You may choose new targets for the copy."
    pub(super) fn copy_spell(
        &mut self,
        spells: Objects,
        count: Amount,
        except: Option<ExceptIx>,
        new_targets: bool,
    ) -> Vec<String> {
        let times = match count {
            Amount::Fixed(1) => String::new(),
            Amount::Fixed(2) => " twice".to_owned(),
            Amount::Fixed(n) => format!(" {n} times"),
            other @ (Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Times(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::Plus(..)
            | Amount::CardTypesAmong(_)
            | Amount::DifferentPowers(_)
            | Amount::Party(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)) => format!(" for each of {}", self.amount(other)),
        };
        let changes = except
            .and_then(|ix| self.face?.excepts.get(ix.index()))
            .map_or(&[][..], |exception| exception.0);
        // The colors the last change that sets them sets (CR 707.9b).
        let colors = changes.iter().rev().find_map(|change| match *change {
            CopyChange::Colors(colors) => Some(colors.read(&self.words)),
            CopyChange::PowerToughness(..)
            | CopyChange::AddSubtype(_)
            | CopyChange::WithoutSupertypes(_)
            | CopyChange::Has(_)
            | CopyChange::WithoutManaCost
            | CopyChange::AddKeywords(_) => None,
        });
        let without = changes
            .iter()
            .fold(crate::Supertypes::NONE, |all, change| match *change {
                CopyChange::WithoutSupertypes(set) => all.union(set),
                CopyChange::PowerToughness(..)
                | CopyChange::Colors(_)
                | CopyChange::AddSubtype(_)
                | CopyChange::Has(_)
                | CopyChange::WithoutManaCost
                | CopyChange::AddKeywords(_) => all,
            });
        let the_copy = if count == Amount::Fixed(1) {
            "the copy"
        } else {
            "the copies"
        };
        let mut except = colors.map_or(String::new(), |colors| {
            let words = super::words::colors(colors);
            format!(
                ", except that {the_copy} is {}",
                super::words::list(&words, "and")
            )
        });
        if without.contains(crate::Supertypes::LEGENDARY) {
            except.push_str(", except ");
            except.push_str(if count == Amount::Fixed(1) {
                "it"
            } else {
                "they"
            });
            except.push_str(" isn't legendary if the spell is legendary");
        }
        for &change in changes {
            if matches!(change, CopyChange::AddKeywords(_)) {
                except.push_str(", except ");
                except.push_str(&self.copy_change(change, count != Amount::Fixed(1)));
            }
        }
        let copy = self.acts(("copy", "copies"), spells, &format!("{times}{except}"));
        let mut clauses = vec![copy];
        if new_targets {
            clauses.push(format!("you may choose new targets for {the_copy}"));
        }
        clauses
    }

    /// One change a copy exception makes, as "except" says it: "it's 7/7", "it's an Illusion
    /// in addition to its other types", "it has \"...\"" (CR 707.9).
    pub(super) fn copy_change(&mut self, change: CopyChange, plural: bool) -> String {
        let is = if plural { "they're" } else { "it's" };
        let has = if plural { "they have" } else { "it has" };
        let possessive = if plural { "their" } else { "its" };
        match change {
            CopyChange::PowerToughness(p, t) => format!("{is} {p}/{t}"),
            CopyChange::AddSubtype(subtype) => format!(
                "{is} {} in addition to {possessive} other {}",
                with_article(subtype.name()),
                other_types(subtype)
            ),
            CopyChange::WithoutSupertypes(_) => if plural {
                "they aren't legendary"
            } else {
                "it isn't legendary"
            }
            .to_owned(),
            CopyChange::Colors(colors) => {
                let words = super::words::colors(colors.read(&self.words));
                format!("{is} {}", super::words::list(&words, "and"))
            }
            CopyChange::AddKeywords(keywords) => format!(
                "{has} {}",
                super::words::list(&super::words::keywords(keywords), "and")
            ),
            CopyChange::WithoutManaCost => format!("{has} no mana cost"),
            CopyChange::Has(ix) if self.is_this_ability(ix) => format!("{has} this ability"),
            CopyChange::Has(ix) => format!("{has} {}", self.granted(ix)),
        }
    }

    /// Whether the ability at `ix` of the face's grants is the ability being written, as
    /// Thespian's Stage's copy keeps the ability that made it one: "except it has this
    /// ability". Abilities are data with no identity, so the two are compared by what they
    /// say.
    fn is_this_ability(&self, ix: GrantIx) -> bool {
        let granted = self.face.and_then(|face| face.grants.get(ix.index()));
        match (granted, self.ability) {
            (Some(granted), Some(this)) => format!("{granted:?}") == format!("{this:?}"),
            _ => false,
        }
    }

    /// "[Objects] become a copy of [of], except ..." (CR 707.2, CR 707.9).
    pub(super) fn become_copy(
        &mut self,
        objects: Objects,
        of: Objects,
        except: Option<ExceptIx>,
    ) -> String {
        let plural = self.is_plural(objects);
        let subject = self.objects(objects);
        let of = self.objects(of);
        let changes = except
            .and_then(|ix| self.face?.excepts.get(ix.index()))
            .map_or(&[][..], |exception| exception.0);
        let excepted: Vec<String> = changes
            .iter()
            .map(|&c| self.copy_change(c, plural))
            .collect();
        let except = if excepted.is_empty() {
            String::new()
        } else {
            format!(", except {}", excepted.join(" and "))
        };
        let verb = if plural { "become" } else { "becomes" };
        self.plural = plural;
        format!("{subject} {verb} a copy of {of}{except}")
    }

    /// "You may have this creature enter as a copy of any creature on the battlefield,
    /// except ..." (CR 707.9).
    pub(super) fn enter_as_copy(&mut self, of: Filter, except: Option<ExceptIx>) -> String {
        let this = self.this.clone();
        let mut noun = self.noun(of, Kind::Permanent);
        noun.before_with("on the battlefield".to_owned());
        let noun = noun.singular(Kind::Permanent);
        let clause = format!("you may have {this} enter as a copy of any {noun}");
        let changes = except
            .and_then(|ix| self.face?.excepts.get(ix.index()))
            .map_or(&[][..], |exception| exception.0);
        let excepted: Vec<String> = changes
            .iter()
            .map(|&c| self.copy_change(c, false))
            .collect();
        if excepted.is_empty() {
            clause
        } else {
            format!("{clause}, except {}", excepted.join(" and "))
        }
    }

    /// "Change the target of target spell with a single target", "you may choose new targets
    /// for target spell", "change the target of target spell or ability to this creature".
    pub(super) fn change_targets(&mut self, of: Objects, how: crate::TargetChange) -> String {
        match how {
            crate::TargetChange::ChangeTheTarget => {
                self.clause(Players::You, ("change", "changes"), |c| {
                    format!("the target of {}", c.objects(of))
                })
            }
            crate::TargetChange::ChooseNew => {
                format!("you may choose new targets for {}", self.objects(of))
            }
            crate::TargetChange::ChangeOneTo(to) => {
                self.clause(Players::You, ("change", "changes"), |c| {
                    let of = c.objects(of);
                    format!("the target of {of} to {}", c.objects(to))
                })
            }
        }
    }
}
