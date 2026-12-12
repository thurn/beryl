//! Templates for instructions that let a player cast or play a card, or change a rule of the
//! game for a while: "you may cast it this turn", "it gains flashback until end of turn",
//! "until end of turn, you may play lands from your graveyard".

use super::Ctx;
use super::filters::Kind;
use crate::CounterKind;
use crate::characteristics::Keywords;
use crate::continuous::{
    Added, Duration, Governed, ManaChange, Modification, PlayerRules, RuleChange, Tapped, When,
};
use crate::effect::{Amount, CastFace, CastTerms, Effect, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;

/// What a choice from exile takes when restricted by owner and counter.
#[must_use]
pub fn opponents_exiled_counter_card(kind: CounterKind) -> String {
    let name = super::words::with_article(kind.name());
    format!("an exiled card an opponent owns with {name} counter on it")
}

impl Ctx {
    /// Wording for choosing an opponent-owned card with a counter and then playing it.
    pub(super) fn choose_exiled_to_play(effects: &[Effect]) -> Option<Vec<String>> {
        if let [
            Effect::Choose {
                player: Players::You,
                among:
                    Objects::All {
                        zone: Zone::Exile,
                        filter:
                            Filter::All(
                                [
                                    Filter::Owned(Players::EachOpponent),
                                    Filter::WithCounter(kind),
                                ],
                            ),
                    },
                optional: false,
                hidden: false,
                ..
            },
            Effect::PermitCast {
                player: Players::You,
                cards: Objects::Those,
                duration: crate::Duration::EndOfTurn,
                terms,
            },
        ] = effects
            && *terms == crate::CastTerms::PLAIN.played().free()
        {
            return Some(vec![
                format!("choose {}", opponents_exiled_counter_card(*kind)),
                "you may play it this turn without paying its mana cost".to_owned(),
            ]);
        }
        None
    }

    /// A player and their permanents gain the same color-specific hexproof until end of turn.
    pub(super) fn grant_hexproof_together(
        &mut self,
        first: &Effect,
        second: &Effect,
    ) -> Option<String> {
        let Effect::ChangeRule {
            rule:
                RuleChange {
                    players: Players::You,
                    what: Governed::Player(rules),
                    when: When::AsUsual,
                },
            duration: Duration::EndOfTurn,
        } = *first
        else {
            return None;
        };
        let Effect::Modify {
            objects:
                objects @ Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::Whose(Players::You),
                },
            modifications: [Modification::AddKeywords(keywords)],
            duration: Duration::EndOfTurn,
        } = *second
        else {
            return None;
        };
        let colors = rules.hexproof_colors();
        if colors.is_empty()
            || *rules != crate::PlayerRules::hexproof_from(colors)
            || *keywords != Keywords::hexproof_from(colors)
        {
            return None;
        }
        let permanents = self.counted_objects(objects);
        let hexproof = super::words::hexproof_from(colors);
        Some(format!(
            "you and {permanents} gain {hexproof} until end of turn"
        ))
    }

    /// A rule change from a resolving spell or ability, with how long it lasts: "until end of
    /// turn, ..." ahead of it, or "this turn" after a prevention of all damage.
    pub(super) fn change_rule(&mut self, rule: &RuleChange, duration: Duration) -> Vec<String> {
        if matches!(
            rule.what,
            Governed::PreventDamage
                | Governed::Counter(Objects::All {
                    zone: Zone::Stack,
                    ..
                })
        ) && duration == Duration::EndOfTurn
        {
            return vec![format!("{} this turn", self.rule_change(rule))];
        }
        // "Target creature must be blocked this turn if able."
        if let (Governed::MustBeBlocked(objects), Duration::EndOfTurn) = (rule.what, duration) {
            let attackers = self.objects(objects);
            return vec![format!("{attackers} must be blocked this turn if able")];
        }
        // "Target creature an opponent controls attacks you this turn if able."
        if let (Governed::AttacksPlayerIfAble(objects), Duration::EndOfTurn) = (rule.what, duration)
        {
            let verb = if self.is_plural(objects) {
                "attack"
            } else {
                "attacks"
            };
            let who = self.player(rule.players);
            let attackers = self.objects(objects);
            return vec![format!("{attackers} {verb} {who} this turn if able")];
        }
        // "It can't be blocked this turn."
        if let (Governed::BeBlocked(objects), Duration::EndOfTurn) = (rule.what, duration) {
            let attackers = self.objects(objects);
            return vec![format!("{attackers} can't be blocked this turn")];
        }
        if let (
            Governed::Attack {
                attackers: attackers @ Objects::Target(_),
                unless_defender_controls: None,
            },
            Duration::UntilYourNextTurn,
        ) = (rule.what, duration)
        {
            return vec![format!(
                "{} can't attack until your next turn",
                self.objects(attackers)
            )];
        }
        // "Players can't gain life this turn", "they can't gain life for the rest of the game".
        if let Governed::Player(changes) = rule.what
            && changes == PlayerRules::CANT_GAIN_LIFE
        {
            return vec![self.cant_gain_life(rule.players, Some(duration))];
        }
        let prefix = match duration {
            Duration::EndOfTurn => "until end of turn, ",
            Duration::UntilYourNextTurn => "until your next turn, ",
            Duration::WhileControlled => {
                "until you lose control of the spell or the permanent it becomes, "
            }
            Duration::WhileAttached => "until it becomes unattached, ",
            Duration::Indefinite => "",
        };
        let clause = if let Governed::Player(changes) = rule.what {
            self.player_rules(rule.players, changes, true)
        } else {
            self.rule_change(rule)
        };
        vec![format!("{prefix}{clause}")]
    }

    /// A mana change clause, used by both [`Effect::ChangeMana`] and [`AbilityKind::ManaChange`].
    pub(super) fn mana_change_clause(&mut self, change: &ManaChange) -> String {
        match *change {
            ManaChange::Adds { tapped, added } => match tapped {
                Tapped::AttachedTo => {
                    let what = self.attached_to();
                    let mana = match added {
                        Added::Of(set) => format!("an additional {}", super::words::mana_set(set)),
                        Added::TypeProduced => {
                            let noun = what.strip_prefix("enchanted ").unwrap_or("permanent");
                            format!("one mana of any type that {noun} produced")
                        }
                    };
                    format!("whenever {what} is tapped for mana, its controller adds {mana}")
                }
                Tapped::A(filter) | Tapped::Your(filter) => {
                    let noun = self.noun(filter, Kind::Permanent);
                    let what = noun.indefinite(Kind::Permanent);
                    let mana = match added {
                        Added::Of(set) => format!("an additional {}", super::words::mana_set(set)),
                        Added::TypeProduced => format!(
                            "one mana of any type that {} produced",
                            noun.singular(Kind::Permanent)
                        ),
                    };
                    if matches!(tapped, Tapped::Your(_)) {
                        format!("whenever you tap {what} for mana, add {mana}")
                    } else {
                        format!("whenever a player taps {what} for mana, that player adds {mana}")
                    }
                }
            },
            ManaChange::ReplaceIfAtLeast {
                tapped,
                min_amount,
                replacement,
            } => {
                let what = self
                    .noun(tapped, Kind::Permanent)
                    .indefinite(Kind::Permanent);
                let quantity = super::words::number(min_amount);
                let mana = super::words::mana_set(replacement);
                format!(
                    "if {what} is tapped for {quantity} or more mana, it produces {mana} instead of any other type and amount"
                )
            }
            ManaChange::Multiplies { tapped, by } => {
                let what = self
                    .noun(tapped, Kind::Permanent)
                    .indefinite(Kind::Permanent);
                let times = match by {
                    2 => "twice".to_owned(),
                    3 => "three times".to_owned(),
                    n => format!("{n} times"),
                };
                format!(
                    "if you tap {what} for mana, it produces {times} as much of that mana instead"
                )
            }
        }
    }

    /// A mana change from a resolving spell or ability, with how long it lasts:
    /// "until end of turn, whenever a player taps an Island for mana, that player adds an
    /// additional {U}".
    pub(super) fn change_mana(&mut self, change: &ManaChange, duration: Duration) -> Vec<String> {
        let prefix = match duration {
            Duration::EndOfTurn => "until end of turn, ",
            Duration::UntilYourNextTurn => "until your next turn, ",
            Duration::WhileControlled => {
                "until you lose control of the spell or the permanent it becomes, "
            }
            Duration::WhileAttached => "until it becomes unattached, ",
            Duration::Indefinite => "",
        };
        vec![format!("{prefix}{}", self.mana_change_clause(change))]
    }

    /// "Target instant card in your graveyard gains flashback until end of turn. The
    /// flashback cost is equal to its mana cost."
    pub(super) fn gain_flashback(&mut self, cards: Objects) -> Vec<String> {
        let plural = self.is_plural(cards);
        let what = self.objects(cards);
        let gains = if plural { "gain" } else { "gains" };
        vec![
            format!("{what} {gains} flashback until end of turn"),
            "the flashback cost is equal to its mana cost".to_owned(),
        ]
    }

    /// "Until end of turn, you may cast that card", "you may cast target card this turn", or
    /// "for as long as that card remains exiled, you may play it", with any extra casting terms,
    /// such as "until end of turn, you may play that card without paying its mana cost".
    pub(super) fn permit_cast(
        &mut self,
        player: Players,
        cards: Objects,
        duration: Duration,
        terms: CastTerms,
    ) -> Vec<String> {
        let what = self.taken_from(cards);
        // "It becomes plotted." (see CR 702.170c): the card's owner may cast it as a plotted
        // card, which the reminder text says.
        if terms == CastTerms::PLOTTED && duration == Duration::Indefinite {
            return vec![format!("{what} becomes plotted")];
        }
        let (before, it, after) = match duration {
            Duration::Indefinite => {
                let card = if what == "it" {
                    "that card".to_owned()
                } else {
                    what
                };
                (
                    format!("for as long as {card} remains exiled, "),
                    "it".to_owned(),
                    "",
                )
            }
            Duration::EndOfTurn
                if cards == Objects::Those && what == "it" && !terms.worded_this_turn =>
            {
                ("until end of turn, ".to_owned(), "that card".to_owned(), "")
            }
            Duration::EndOfTurn if what == "it" && cards == Objects::Those => {
                (String::new(), "that card".to_owned(), " this turn")
            }
            Duration::EndOfTurn => (String::new(), what, " this turn"),
            Duration::UntilYourNextTurn => (String::new(), what, " until your next turn"),
            Duration::WhileControlled => (
                String::new(),
                what,
                " until you lose control of the spell or the permanent it becomes",
            ),
            Duration::WhileAttached => (String::new(), what, " until it becomes unattached"),
        };
        self.may = true;
        let verb = if terms.played {
            ("play", "plays")
        } else {
            ("cast", "casts")
        };
        let timing = if terms.later_turns {
            " on a later turn"
        } else {
            ""
        };
        // "You may play them this turn without paying their mana costs" (see CR 118.9).
        let free = if !terms.free {
            ""
        } else if it == "them" || it.ends_with("cards") {
            " without paying their mana costs"
        } else {
            " without paying its mana cost"
        };
        let cast = self.clause(player, verb, |_| format!("{it}{after}{timing}{free}"));
        let mut clauses = vec![format!("{before}{cast}")];
        if terms.costs_more > 0 {
            clauses.push(format!(
                "a spell cast this way costs {{{}}} more to cast",
                terms.costs_more
            ));
        }
        if terms.exiled_instead {
            let graveyard = self.possessive(player);
            clauses.push(format!(
                "if that spell would be put into {graveyard} graveyard, exile it instead"
            ));
        }
        clauses
    }

    /// "You may cast that card without paying its mana cost", or with `copy`, "copy that
    /// card. You may cast the copy without paying its mana cost" (see CR 707.12).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn may_cast(
        &mut self,
        player: Players,
        card: Objects,
        free: bool,
        free_below: Option<Amount>,
        copy: bool,
        face: CastFace,
        within_x: bool,
    ) -> Vec<String> {
        if within_x || face != CastFace::Up {
            return self.cast_face_down(player, card, free, face, within_x);
        }
        let mut clauses = self.cast_offer(player, card, free, free_below);
        if copy {
            let named = self.objects(card);
            for clause in &mut clauses {
                *clause = clause.replacen(&format!(" {named}"), " the copy", 1);
            }
            // A new sentence names a card an instruction before moved as "that card".
            let copied = if named == "it" { "that card" } else { &named };
            clauses.insert(0, format!("copy {copied}"));
        }
        clauses
    }

    /// "You may choose a creature card in your hand whose mana cost could be paid by some
    /// amount of, or all of, the mana you spent on {X}. If you do, you may cast that card face
    /// down as a 2/2 creature spell without paying its mana cost", and the replacement effect
    /// of the permanent that spell becomes. Or "you may play [card]" ([`CastFace::Played`]).
    fn cast_face_down(
        &mut self,
        player: Players,
        card: Objects,
        free: bool,
        face: CastFace,
        within_x: bool,
    ) -> Vec<String> {
        let mut clauses = Vec::new();
        let it = if within_x {
            let what = self.one_of(card);
            let whose = format!(
                "{what} whose mana cost could be paid by some amount of, or all of, the mana \
                 you spent on {{X}}"
            );
            self.may = true;
            clauses.push(self.clause(player, ("choose", "chooses"), |_| whose));
            let they = if self.player(player) == "you" {
                "you"
            } else {
                "they"
            };
            format!("if {they} do, {they} may cast that card")
        } else if face == CastFace::Played {
            // "You may play the exiled card", as hideaway's lands say of the card hidden with
            // them.
            self.may = true;
            let what = if card == Objects::ExiledWithThis {
                "the exiled card".to_owned()
            } else {
                self.objects(card)
            };
            self.clause(player, ("play", "plays"), |_| what)
        } else {
            self.may = true;
            let what = self.objects(card);
            self.clause(player, ("cast", "casts"), |_| what)
        };
        let down = match face {
            CastFace::Up | CastFace::Played => "",
            CastFace::DownTurnedUpWhenUsed => " face down as a 2/2 creature spell",
        };
        let free = if free {
            " without paying its mana cost"
        } else {
            ""
        };
        clauses.push(format!("{it}{down}{free}"));
        if face == CastFace::DownTurnedUpWhenUsed {
            clauses.push(
                "if the creature that spell becomes as it resolves has not been turned face up \
                 and would assign or deal damage, be dealt damage, or become tapped, instead \
                 it's turned face up and assigns or deals damage, is dealt damage, or becomes \
                 tapped"
                    .to_owned(),
            );
        }
        clauses
    }
}
