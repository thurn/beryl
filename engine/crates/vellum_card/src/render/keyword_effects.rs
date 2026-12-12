//! One template per [`KeywordEffect`]: the keyword action's words, with Oracle's reminder
//! text where cards print it.

use super::Ctx;
use crate::ability::AbilityKind;
use crate::definition::FaceIx;
use crate::effect::{Amount, KeywordEffect, Objects, Players};
use crate::{CardDef, Subtype};

impl Ctx {
    /// The clauses a keyword-defined instruction says.
    pub(super) fn keyword_effect(&mut self, effect: &KeywordEffect) -> Vec<String> {
        match *effect {
            KeywordEffect::Bolster { player, count } => vec![self.bolster(player, count)],
            KeywordEffect::Blight { player, count } => vec![self.blight(player, count)],
            KeywordEffect::ExileFaceDown(objects) => {
                vec![self.acts(("exile", "exiles"), objects, " face down")]
            }
            KeywordEffect::Fabricate { count, .. } => {
                vec![super::abilities::fabricate_choice(count)]
            }
            KeywordEffect::Exploit => vec!["you may sacrifice a creature".to_owned()],
            KeywordEffect::Echo => vec!["sacrifice it unless you pay its echo cost".to_owned()],
            // Soulbond's "you may pair this creature with another unpaired creature you control"
            // and "you may pair that creature with this creature".
            KeywordEffect::Pair { with } => {
                let this = self.objects(Objects::This);
                let with = if matches!(with, Objects::TriggeredOn) {
                    "that creature".to_owned()
                } else {
                    self.one_of(with)
                };
                vec![format!("you may pair {this} with {with}")]
            }
            KeywordEffect::BecomeRenowned(objects) => {
                let what = self.objects(objects);
                let verb = if self.is_plural(objects) {
                    "become"
                } else {
                    "becomes"
                };
                vec![format!("{what} {verb} renowned")]
            }
            KeywordEffect::BecomeSaddled(objects) => {
                let what = self.objects(objects);
                let verb = if self.is_plural(objects) {
                    "become"
                } else {
                    "becomes"
                };
                vec![format!("{what} {verb} saddled until end of turn")]
            }
            KeywordEffect::ExiledIfItLeaves(objects) => {
                let them = self.objects(objects);
                vec![format!(
                    "if {them} would leave the battlefield, exile it instead of putting it \
                     anywhere else"
                )]
            }
            KeywordEffect::Connive { objects, count } => vec![self.connive(objects, count)],
            KeywordEffect::Learn(player) => vec![self.learn(player)],
            KeywordEffect::Clash { opponent } => vec![self.clash(opponent)],
            KeywordEffect::Populate { player } => vec![self.populate(player)],
            KeywordEffect::Incubate { player, count, .. } => vec![self.incubate(player, count)],
            KeywordEffect::CreateAttached { player, token, to } => {
                vec![self.create_attached(player, token, to)]
            }
        }
    }

    /// "Populate. (Create a token that's a copy of a creature token you control.)", and the
    /// bare verb for another player.
    fn populate(&mut self, player: Players) -> String {
        let clause = self.clause(player, ("populate", "populates"), |_| String::new());
        let clause = clause.trim_end().to_owned();
        if player != Players::You {
            return clause;
        }
        format!("{clause}. (Create a token that's a copy of a creature token you control.)")
    }

    /// "Incubate 2. (Create an Incubator token with two +1/+1 counters on it and "{2}:
    /// Transform this token." It transforms into a 0/0 Phyrexian artifact creature.)": the count
    /// as a numeral, and in the reminder spelled out.
    fn incubate(&mut self, player: Players, count: Amount) -> String {
        let exiled = self
            .exiled_this_way
            .clone()
            .filter(|_| count == Amount::ThatMany);
        let clause = self.clause(player, ("incubate", "incubates"), |c| match &exiled {
            Some(counted) => format!("X, where X is {counted}"),
            None => c.amount(count),
        });
        let counters = match (player, count) {
            (Players::You, Amount::Fixed(1)) => "a +1/+1 counter".to_owned(),
            (Players::You, Amount::Fixed(n)) => {
                format!("{} +1/+1 counters", super::words::number(n))
            }
            (Players::You, _) => "X +1/+1 counters".to_owned(),
            _ => return clause,
        };
        format!(
            "{clause}. (Create an Incubator token with {counters} on it and \"{{2}}: Transform \
             this token.\" It transforms into a 0/0 Phyrexian artifact creature.)"
        )
    }

    /// "Create a Monster Role token attached to it. (If you control another Role on it, put
    /// that one into the graveyard. Enchanted creature gets +1/+1 and has trample.)": a Role
    /// is named by its name and subtype, and its reminder is the Role rule (see CR 303.7a)
    /// and the token's own abilities other than enchant creature.
    fn create_attached(&mut self, player: Players, token: &'static CardDef, to: Objects) -> String {
        let role = token
            .faces
            .first()
            .is_some_and(|face| face.subtypes.read(&self.words).contains(Subtype::Role));
        let named = if role {
            format!("{} Role token", token.name)
        } else {
            token.name.to_owned()
        };
        let article = super::words::with_article(&named);
        let host = self.objects(to);
        let clause = self.clause(player, ("create", "creates"), |_| {
            format!("{article} attached to {host}")
        });
        if !role {
            return clause;
        }
        let abilities: Vec<String> = token
            .faces
            .first()
            .into_iter()
            .flat_map(|face| face.abilities)
            .filter(|ability| ability.kind() != AbilityKind::Spell)
            .map(|ability| super::card::render_ability_of(token, FaceIx::FRONT, ability))
            .collect();
        format!(
            "{clause}. (If you control another Role on it, put that one into the graveyard. {})",
            abilities.join(" ")
        )
    }

    /// "Bolster 2. (Choose a creature with the least toughness among creatures you control and
    /// put two +1/+1 counters on it.)": the count as a numeral, and in the reminder spelled out.
    fn bolster(&mut self, player: Players, count: Amount) -> String {
        let clause = self.clause(player, ("bolster", "bolsters"), |c| c.amount(count));
        let counters = match (player, count) {
            (Players::You, Amount::Fixed(1)) => "a +1/+1 counter".to_owned(),
            (Players::You, Amount::Fixed(n)) => {
                format!("{} +1/+1 counters", super::words::number(n))
            }
            _ => return clause,
        };
        format!(
            "{clause}. (Choose a creature with the least toughness among creatures you control \
             and put {counters} on it.)"
        )
    }

    /// "Blight 2. (To blight 2, put two -1/-1 counters on a creature you control.)" (see
    /// CR 701.68a), and the bare verb for another player or a count that is not a number.
    fn blight(&mut self, player: Players, count: Amount) -> String {
        let clause = self.clause(player, ("blight", "blights"), |c| c.amount(count));
        let counters = match (player, count) {
            (Players::You, Amount::Fixed(1)) => "a -1/-1 counter".to_owned(),
            (Players::You, Amount::Fixed(n)) => {
                format!("{} -1/-1 counters", super::words::number(n))
            }
            _ => return clause,
        };
        let Amount::Fixed(n) = count else {
            return clause;
        };
        format!("{clause}. (To blight {n}, put {counters} on a creature you control.)")
    }

    /// "This creature connives. (Draw a card, then discard a card. If you discarded a nonland
    /// card, put a +1/+1 counter on this creature.)", "target attacking creature connives X":
    /// the count is said only when it is not one.
    fn connive(&mut self, objects: Objects, count: Amount) -> String {
        let verb = if self.is_plural(objects) {
            "connive"
        } else {
            "connives"
        };
        let who = self.objects(objects);
        let clause = if matches!(count, Amount::Fixed(1)) {
            format!("{who} {verb}")
        } else {
            format!("{who} {verb} {}", self.amount(count))
        };
        let reminder = match (objects, count) {
            (Objects::This, Amount::Fixed(1)) => {
                "Draw a card, then discard a card. If you discarded a nonland card, put a \
                 +1/+1 counter on this creature."
                    .to_owned()
            }
            (_, Amount::Fixed(n)) if n > 1 => {
                let n = super::words::number(n);
                let it = if objects == Objects::This {
                    "this creature"
                } else {
                    "that creature"
                };
                format!(
                    "Draw {n} cards, then discard {n} cards. Put a +1/+1 counter on {it} for \
                     each nonland card discarded this way."
                )
            }
            (_, Amount::X) => "Draw X cards, then discard X cards. Put a +1/+1 counter on \
                               that creature for each nonland card discarded this way."
                .to_owned(),
            _ => return clause,
        };
        format!("{clause}. ({reminder})")
    }

    /// "Learn. (You may reveal a Lesson card you own from outside the game and put it into
    /// your hand, or discard a card to draw a card.)", Sparring Regimen's printed reminder.
    fn learn(&mut self, player: Players) -> String {
        let clause = self.clause(player, ("learn", "learns"), |_| String::new());
        if player != Players::You {
            return clause;
        }
        format!(
            "{clause}. (You may reveal a Lesson card you own from outside the game and put it \
             into your hand, or discard a card to draw a card.)"
        )
    }

    /// "Clash with an opponent": an opponent, of whom the clasher chooses one. The reminder
    /// text, "(Each clashing player reveals the top card of their library, then puts that card
    /// on their choice of the top or bottom. A player wins if their card had a greater mana
    /// value.)", ends the whole ability on the cards that print it, so the clause has none.
    fn clash(&mut self, opponent: Players) -> String {
        let who = if matches!(opponent, Players::EachOpponent) {
            "an opponent".to_owned()
        } else {
            self.player(opponent)
        };
        self.clause(Players::You, ("clash", "clashes"), |_| {
            format!("with {who}")
        })
    }
}
