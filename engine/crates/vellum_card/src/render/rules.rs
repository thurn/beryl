//! The templates of a change to a rule of the game ([`RuleChange`]) and of a restriction on
//! the mana a mana ability makes ([`ManaRestriction`]).

use super::Ctx;
use super::filters::Kind;
use super::words::number;
use crate::continuous::{
    AbilitySources, Duration, Governed, Named, PlayerRules, RuleChange, SpellCost, When,
};
use crate::effect::{Amount, Condition, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::mana::ManaRestriction;

impl Ctx {
    /// Oracle puts the turn after an opponent's restriction ("your opponents can't cast
    /// spells during your turn"). Other conditions retain the usual "as long as" wording.
    pub(super) fn rule_condition(
        condition: Option<Condition>,
        rule: &RuleChange,
        text: String,
    ) -> (Option<Condition>, String) {
        if matches!(condition, Some(Condition::TurnOf(Players::You)))
            && rule.players == Players::EachOpponent
            && let Some(what) = text.strip_prefix("each opponent can't ")
        {
            return (
                None,
                format!("your opponents can't {what} during your turn"),
            );
        }
        (condition, text)
    }

    /// A change to a rule of the game, such as "each opponent can cast spells only any time
    /// they could cast a sorcery" or "you may cast sorcery spells as though they had flash"
    /// ([CR 613.11](https://yawgatog.com/resources/magic-rules/#R61311)).
    #[allow(clippy::too_many_lines)] // One arm per rule a card may change.
    pub(super) fn rule_change(&mut self, rule: &RuleChange) -> String {
        let who = self.player(rule.players);
        let they = if rule.players == Players::You {
            "you"
        } else {
            "they"
        };
        let what = match rule.what {
            Governed::SpellCap { spells, limit } => {
                let noun = self.noun(spells, Kind::Spell);
                let name = if limit == 1 {
                    noun.singular(Kind::Spell)
                } else {
                    noun.plural(Kind::Spell)
                };
                return format!(
                    "{who} can't cast more than {} {name} each turn",
                    number(limit)
                );
            }
            Governed::CastSpells(filter) => {
                let spells = self.noun(filter, Kind::Spell).plural(Kind::Spell);
                if rule.players == Players::EachPlayer
                    && rule.when == When::Never
                    && filter.has_cast_mana_value_limit()
                {
                    return format!("{spells} can't be cast");
                }
                format!("cast {spells}")
            }
            Governed::CastFromZone { zones, spells } => {
                let spells = self.noun(spells, Kind::Spell).plural(Kind::Spell);
                let zones = zone_list(zones, "or");
                if rule.players == Players::EachPlayer {
                    return format!("players can't cast {spells} from {zones}");
                }
                format!("cast {spells} from {zones}")
            }
            Governed::EnterFromZone { objects, from } => {
                let cards = Kind::Card(None);
                let objects = self.noun(objects, cards).plural(cards);
                return format!(
                    "{objects} in {} can't enter the battlefield",
                    zone_list(from, "and")
                );
            }
            Governed::ActivateLoyaltyAbilities(objects) => {
                let whose = self.objects_possessive(objects);
                format!("activate {whose} loyalty abilities")
            }
            // "This creature can't block": of the creatures, not of who declares blocks.
            Governed::Block(objects) => {
                let creatures = self.objects(objects);
                return match rule.when {
                    When::Never => format!("{creatures} can't block"),
                    When::OnlyAsSorcery | When::AsInstant | When::AsUsual => {
                        format!("{creatures} can block only at a changed time")
                    }
                };
            }
            Governed::UntapInUntapStep(objects) => {
                return format!(
                    "{} doesn't untap during your untap step",
                    self.objects(objects)
                );
            }
            Governed::BlockAnyNumber(objects) => {
                return format!(
                    "{} can block any number of creatures",
                    self.objects(objects)
                );
            }
            // "This creature can't attack unless defending player controls an Island": of the
            // creatures, not of who declares attacks.
            Governed::Attack {
                attackers,
                unless_defender_controls,
            } => return self.attack_restriction(attackers, unless_defender_controls, rule.when),
            // Of the abilities, not of who would activate them.
            Governed::ActivateAbilities {
                sources: AbilitySources::Named(Named::Chosen),
                mana_abilities,
            } => {
                let sources = "activated abilities of sources with the chosen name";
                return abilities_of(sources, rule.when, mana_abilities);
            }
            // "Activated abilities of artifacts can't be activated."
            Governed::ActivateAbilities {
                sources: AbilitySources::Matching(filter),
                mana_abilities,
            } => {
                let permanents = self.noun(filter, Kind::Permanent).plural(Kind::Permanent);
                let sources = format!("activated abilities of {permanents}");
                return abilities_of(&sources, rule.when, mana_abilities);
            }
            // "Spells with the chosen name can't be cast": of the spells, not of who would
            // cast them.
            Governed::CastNamed(Named::Chosen) => {
                let spells = "spells with the chosen name";
                return match rule.when {
                    When::Never => format!("{spells} can't be cast"),
                    When::OnlyAsSorcery | When::AsInstant | When::AsUsual => {
                        format!("{spells} can be cast only at a changed time")
                    }
                };
            }
            // "This spell can't be countered": of the spells, not of who would counter them.
            Governed::Counter(objects) => {
                let spells = if let Objects::All {
                    zone: Zone::Stack,
                    filter,
                } = objects
                {
                    let noun = self.noun(filter, Kind::Spell).plural(Kind::Spell);
                    match rule.players {
                        Players::You => format!("{noun} you control"),
                        Players::EachPlayer => noun,
                        Players::EachOpponent => format!("{noun} your opponents control"),
                        Players::Target(_)
                        | Players::ControllerOf(_)
                        | Players::OwnerOf(_)
                        | Players::ThatPlayer
                        | Players::SubgameNonwinners
                        | Players::EachOther(_)
                        | Players::Enchanted
                        | Players::DefendingPlayer => format!("{noun} {who} controls"),
                    }
                } else {
                    self.objects(objects)
                };
                return match rule.when {
                    When::Never => format!("{spells} can't be countered"),
                    When::OnlyAsSorcery | When::AsInstant | When::AsUsual => {
                        format!("{spells} can be countered only at a changed time")
                    }
                };
            }
            Governed::PreventDamage => return "damage can't be prevented".to_owned(),
            Governed::TakeStep(step) => {
                let step = super::words::step_noun(step);
                if rule.players == Players::EachPlayer {
                    return format!("players skip their {step}s");
                }
                let whose = self.possessive(rule.players);
                let verb = if rule.players == Players::You {
                    "skip"
                } else {
                    "skips"
                };
                return format!("{who} {verb} {whose} {step}s");
            }
            Governed::Player(changes) => return self.player_rules(rule.players, changes, false),
            Governed::SpellCosts { spells, change } => {
                return self.spell_cost_change(spells, change, rule.players, &who);
            }
            // "You may play an additional land on each of your turns."
            Governed::ExtraLandPlays(n) => {
                let lands = if n == 1 {
                    "an additional land".to_owned()
                } else {
                    format!("{} additional lands", number(n))
                };
                let whose = self.possessive(rule.players);
                return format!("{who} may play {lands} on each of {whose} turns");
            }
            // "You may play lands from your graveyard."
            Governed::PlayLandsFrom(zone) => {
                let place = match zone {
                    crate::Zone::Exile => "exile".to_owned(),
                    crate::Zone::Library
                    | crate::Zone::Hand
                    | crate::Zone::Battlefield
                    | crate::Zone::Graveyard
                    | crate::Zone::Stack
                    | crate::Zone::Nowhere
                    | crate::Zone::Merged => format!(
                        "{} {}",
                        self.possessive(rule.players),
                        super::filters::zone_name(zone)
                    ),
                };
                return format!("{who} may play lands from {place}");
            }
            Governed::AlternativeCost { .. } => return self.alternative_cost(rule, &who),
            Governed::SpendAsAnyColor(filter) => {
                let permanents = self.noun(filter, Kind::Permanent).plural(Kind::Permanent);
                return format!(
                    "{who} may spend mana as though it were mana of any color to activate abilities of {permanents}"
                );
            }
            Governed::MustBlock(_)
            | Governed::MustBeBlocked(_)
            | Governed::BlockedByAtLeast { .. }
            | Governed::BlocksOnly { .. }
            | Governed::MustAttack(_)
            | Governed::AttacksPlayerIfAble(_)
            | Governed::Goaded
            | Governed::Alone { .. }
            | Governed::CombatLimit { .. }
            | Governed::AttackCost(_) => return self.combat_rule(rule.what, &who),
        };
        match (rule.when, rule.what) {
            (When::Never, _) => format!("{who} can't {what}"),
            (When::OnlyAsSorcery, _) => {
                format!("{who} can {what} only any time {they} could cast a sorcery")
            }
            (When::AsInstant, Governed::ActivateLoyaltyAbilities(_)) => {
                format!("{who} may {what} any time {they} could cast an instant")
            }
            (When::AsInstant, _) => format!("{who} may {what} as though they had flash"),
            (When::AsUsual, _) => format!("{who} {what} as usual"),
        }
    }

    /// A combat requirement, restriction or cost to attack, said of the creatures it is about
    /// or, of a cost to attack, of the players `who` it protects: "All creatures able to block
    /// this creature do so.", "No more than one creature can attack each combat."
    fn combat_rule(&mut self, what: Governed, who: &str) -> String {
        match what {
            Governed::MustBlock(objects) => {
                let attackers = self.objects(objects);
                format!("all creatures able to block {attackers} do so")
            }
            Governed::MustBeBlocked(objects) => {
                let attackers = self.objects(objects);
                format!("{attackers} must be blocked if able")
            }
            Governed::BlockedByAtLeast {
                attackers,
                blockers,
            } => {
                let attackers = self.objects(attackers);
                let blockers = number(blockers);
                format!("{attackers} can't be blocked except by {blockers} or more creatures")
            }
            Governed::BlocksOnly {
                blockers,
                attackers,
            } => {
                let blockers = self.objects(blockers);
                let attackers = self.creatures_matching(*attackers);
                format!("{blockers} can block only {attackers}")
            }
            Governed::MustAttack(objects) => {
                let verb = if self.is_plural(objects) {
                    "attack"
                } else {
                    "attacks"
                };
                format!("{} {verb} each combat if able", self.objects(objects))
            }
            // "Those tokens attack each opponent if able", of the players for the creature's
            // owner.
            Governed::AttacksPlayerIfAble(objects) => {
                let verb = if self.is_plural(objects) {
                    "attack"
                } else {
                    "attacks"
                };
                format!("{} {verb} {who} if able", self.objects(objects))
            }
            // Only "goad [objects]" starts it, which says it so ([`Self::goad`]).
            Governed::Goaded => "goaded creatures attack each combat if able and attack a player \
                                 other than the goading player if able"
                .to_owned(),
            Governed::Alone {
                attack,
                block,
                creatures,
            } => {
                let verbs = match (attack, block) {
                    (true, true) => "attack or block",
                    (true, false) => "attack",
                    (false, true) => "block",
                    (false, false) => "do nothing",
                };
                format!("{} can't {verbs} alone", self.objects(creatures))
            }
            Governed::CombatLimit {
                attackers,
                blockers,
            } => combat_limit(attackers, blockers),
            // Of the attackers, not of the players they would attack.
            Governed::AttackCost(cost) => {
                format!(
                    "creatures can't attack {who} unless their controller pays {} for each \
                     creature they control that's attacking {who}",
                    super::words::mana_text(cost)
                )
            }
            Governed::SpellCap { .. }
            | Governed::CastSpells(_)
            | Governed::CastNamed(_)
            | Governed::CastFromZone { .. }
            | Governed::EnterFromZone { .. }
            | Governed::TakeStep(_)
            | Governed::ActivateLoyaltyAbilities(_)
            | Governed::Block(_)
            | Governed::UntapInUntapStep(_)
            | Governed::BlockAnyNumber(_)
            | Governed::Attack { .. }
            | Governed::ActivateAbilities { .. }
            | Governed::Counter(_)
            | Governed::PreventDamage
            | Governed::SpellCosts { .. }
            | Governed::AlternativeCost { .. }
            | Governed::Player(_)
            | Governed::ExtraLandPlays(_)
            | Governed::PlayLandsFrom(_)
            | Governed::SpendAsAnyColor(_) => unreachable!("a combat rule"),
        }
    }

    /// Renders a cost change with the affected spells as the subject.
    fn spell_cost_change(
        &mut self,
        spells: Filter,
        change: SpellCost,
        players: Players,
        who: &str,
    ) -> String {
        if matches!(change, SpellCost::MoreBy(&Amount::SpellsCast(Players::You)))
            && spells == Filter::Any
            && players == Players::EachPlayer
        {
            return "each spell a player casts costs {1} more to cast for each other spell that player has cast this turn".to_owned();
        }
        let cast = match players {
            Players::EachPlayer => String::new(),
            Players::You => "you cast".to_owned(),
            Players::EachOpponent => "your opponents cast".to_owned(),
            Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_) => format!("{who} casts"),
        };
        let mut noun = if spells == Filter::HasChosenName {
            let mut noun = self.noun(Filter::Any, Kind::Spell);
            noun.prepend_suffix("with the chosen name".to_owned());
            noun
        } else {
            self.noun(spells, Kind::Spell)
        };
        if !cast.is_empty() {
            noun.prepend_suffix(cast);
        }
        match change {
            SpellCost::More(n) => {
                format!("{} cost {{{n}}} more to cast", noun.plural(Kind::Spell))
            }
            SpellCost::Less(n) => {
                format!("{} cost {{{n}}} less to cast", noun.plural(Kind::Spell))
            }
            SpellCost::MoreBy(amount) => {
                let amount = self.amount(*amount);
                format!(
                    "{} cost {{X}} more to cast, where X is {amount}",
                    noun.plural(Kind::Spell)
                )
            }
            SpellCost::LessBy(amount) => {
                let less = self.less_by(*amount, "cast");
                format!("{} cost {less}", noun.plural(Kind::Spell))
            }
            SpellCost::AtLeast(n) => {
                let n = number(n);
                format!(
                    "each {} that would cost less than {n} mana to cast costs \
                     {n} mana to cast",
                    noun.singular(Kind::Spell)
                )
            }
        }
    }

    /// An alternative cost a rule gives: "you may cast spells from your hand without paying
    /// their mana costs", or "you may pay {1} rather than pay the mana cost for creature
    /// spells you cast".
    fn alternative_cost(&mut self, rule: &RuleChange, who: &str) -> String {
        let Governed::AlternativeCost { spells, from, cost } = rule.what else {
            unreachable!("an alternative cost");
        };
        let players = rule.players;
        let noun = self.noun(spells, Kind::Spell).plural(Kind::Spell);
        if cost != crate::mana::ManaCost::NONE {
            let caster = if players == Players::You {
                "you"
            } else {
                "they"
            };
            let price = super::words::mana_text(cost);
            return format!(
                "{who} may pay {price} rather than pay the mana cost for {noun} {caster} cast"
            );
        }
        let place = match from {
            None => String::new(),
            Some(crate::Zone::Exile) => " from exile".to_owned(),
            Some(zone) => {
                let whose = self.possessive(players);
                let zone = match zone {
                    crate::Zone::Graveyard => "graveyard",
                    crate::Zone::Library => "library",
                    crate::Zone::Hand
                    | crate::Zone::Battlefield
                    | crate::Zone::Exile
                    | crate::Zone::Stack
                    | crate::Zone::Nowhere
                    | crate::Zone::Merged => "hand",
                };
                format!(" from {whose} {zone}")
            }
        };
        let timing = if rule.when == When::AsInstant {
            " and as though they had flash"
        } else {
            ""
        };
        let who = if rule.when == When::AsInstant && players == Players::EachPlayer {
            "any player"
        } else {
            who
        };
        format!("{who} may cast {noun}{place} without paying their mana costs{timing}")
    }

    /// What a spell's own static ability makes it cost: "this spell costs {1} less to cast for
    /// each creature on the battlefield".
    pub(super) fn own_spell_cost(&mut self, change: SpellCost) -> String {
        match change {
            SpellCost::More(n) => format!("this spell costs {{{n}}} more to cast"),
            SpellCost::Less(n) => format!("this spell costs {{{n}}} less to cast"),
            SpellCost::MoreBy(amount) => {
                let amount = self.amount(*amount);
                format!("this spell costs {{X}} more to cast, where X is {amount}")
            }
            SpellCost::LessBy(amount) => {
                format!("this spell costs {}", self.less_by(*amount, "cast"))
            }
            SpellCost::AtLeast(n) => {
                let n = number(n);
                format!("this spell costs at least {n} mana to cast")
            }
        }
    }

    /// "{1} less to cast for each [object]", or "{X} less to cast, where X is [amount]".
    pub(super) fn less_by(&mut self, amount: Amount, action: &str) -> String {
        match amount {
            Amount::Count(objects) => {
                let mut each = self.one_of_counted(*objects);
                // "for each creature on the battlefield", where no controller names the zone.
                if matches!(
                    objects,
                    Objects::All {
                        zone: crate::Zone::Battlefield,
                        ..
                    }
                ) && !each.contains(" control")
                {
                    each.push_str(" on the battlefield");
                }
                format!("{{1}} less to {action} for each {each}")
            }
            Amount::Counters(objects, kind) => format!(
                "{{1}} less to {action} for each {} counter on {}",
                kind.name(),
                self.objects(objects)
            ),
            other @ (Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Times(..)
            | Amount::Plus(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::CardTypesAmong(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::ManaValue(_)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)
            | Amount::PlayerCounters(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }) => {
                format!("{{X}} less to {action}, where X is {}", self.amount(other))
            }
        }
    }

    /// A change to players themselves: "your life total can't change and you gain protection
    /// from everything" ([CR 119.8], [CR 702.16j]).
    ///
    /// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
    /// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
    pub(super) fn player_rules(
        &mut self,
        players: Players,
        changes: PlayerRules,
        grant: bool,
    ) -> String {
        let mut clauses = Vec::new();
        if changes.contains(PlayerRules::LIFE_CANT_CHANGE) {
            let whose = self.possessive(players);
            clauses.push(format!("{whose} life total can't change"));
        }
        if changes.contains(PlayerRules::CANT_GAIN_LIFE) {
            clauses.push(self.cant_gain_life(players, None));
        }
        if changes.contains(PlayerRules::PROTECTION_FROM_EVERYTHING) {
            let who = self.player(players);
            let gain = if players == Players::You {
                "gain"
            } else {
                "gains"
            };
            clauses.push(format!("{who} {gain} protection from everything"));
        }
        let hexproof_colors = changes.hexproof_colors();
        let verb = if grant {
            ("gain", "gains")
        } else {
            ("have", "has")
        };
        if changes.contains(PlayerRules::HEXPROOF) {
            clauses.push(self.stated(players, verb, |_| "hexproof".to_owned()));
        }
        if !hexproof_colors.is_empty() {
            clauses.push(self.stated(players, verb, |_| {
                super::words::hexproof_from(hexproof_colors)
            }));
        }
        if changes.contains(PlayerRules::NO_MAXIMUM_HAND_SIZE) {
            clauses.push(self.stated(players, ("have", "has"), |_| {
                "no maximum hand size".to_owned()
            }));
        }
        if changes.contains(PlayerRules::ONE_DRAW_EACH_TURN) {
            clauses.push(self.stated(players, ("can't", "can't"), |_| {
                "draw more than one card each turn".to_owned()
            }));
        }
        clauses.join(" and ")
    }

    /// "Players can't gain life", "your opponents can't gain life" ([CR 119.7]), and from a
    /// resolving effect "players can't gain life this turn" or "target player can't gain life
    /// for the rest of the game" (`duration`).
    ///
    /// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
    pub(super) fn cant_gain_life(
        &mut self,
        players: Players,
        duration: Option<Duration>,
    ) -> String {
        let clause = match players {
            Players::EachPlayer => "players can't gain life".to_owned(),
            Players::EachOpponent => "your opponents can't gain life".to_owned(),
            other => self.stated(other, ("can't", "can't"), |_| "gain life".to_owned()),
        };
        lasting(clause, duration)
    }

    /// Screaming Nemesis's "If a player is dealt damage this way, they can't gain life for the
    /// rest of the game.": a rule change on players after damage, that happens only if the
    /// damage was dealt to a player ([`Condition::Did`] after
    /// [`Effect::DealDamage`](crate::Effect::DealDamage)).
    pub(super) fn dealt_damage_this_way(&mut self, then: &crate::Effect) -> Option<Vec<String>> {
        let crate::Effect::ChangeRule { rule, duration } = *then else {
            return None;
        };
        let Governed::Player(changes) = rule.what else {
            return None;
        };
        (changes == PlayerRules::CANT_GAIN_LIFE).then(|| {
            let clause = lasting("they can't gain life".to_owned(), Some(duration));
            vec![format!("if a player is dealt damage this way, {clause}")]
        })
    }

    /// "All permanents you control phase out" ([CR 702.26b]): the permanents are the subject.
    ///
    /// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
    pub(super) fn phase_out(&mut self, objects: Objects) -> String {
        let phase = if self.is_plural(objects) {
            "phase"
        } else {
            "phases"
        };
        format!("{} {phase} out", self.objects(objects))
    }

    /// Renders a skipped untap ([`Effect::SkipNextUntap`](crate::Effect::SkipNextUntap)):
    /// "target creature doesn't untap during its controller's next untap step", or, of
    /// targets named before, "those creatures don't untap during their controller's next
    /// untap step".
    pub(super) fn skip_next_untap(&mut self, objects: Objects) -> String {
        let plural = self.is_plural(objects);
        let (verb, their) = if plural {
            ("don't", "their")
        } else {
            ("doesn't", "its")
        };
        let subject = if let Objects::Target(n) = objects
            && self.mentioned.get(n.index()) == Some(&true)
        {
            let filter = self.targets[n.index()].filter;
            let that = self.noun(filter, Kind::Permanent).that_permanent();
            if plural {
                format!("those {}s", that.trim_start_matches("that "))
            } else {
                that
            }
        } else {
            self.objects(objects)
        };
        format!("{subject} {verb} untap during {their} controller's next untap step")
    }

    /// Renders goading ([`Effect::Goad`](crate::Effect::Goad)): "goad target creature".
    pub(super) fn goad(&mut self, objects: Objects) -> String {
        format!("goad {}", self.objects(objects))
    }

    /// Renders a change to a permanent's prepared designation.
    pub(super) fn set_prepared(&mut self, objects: Objects, prepared: bool) -> String {
        let verb = if self.is_plural(objects) {
            "become"
        } else {
            "becomes"
        };
        let designation = if prepared { "prepared" } else { "unprepared" };
        format!("{} {verb} {designation}", self.objects(objects))
    }

    /// "This creature can't attack unless defending player controls an Island"
    /// ([CR 508.1c](https://yawgatog.com/resources/magic-rules/#R5081c)).
    fn attack_restriction(
        &mut self,
        attackers: Objects,
        unless_defender_controls: Option<Filter>,
        when: When,
    ) -> String {
        // "Creatures you control can't attack.": a rule about a set names it without "all".
        let creatures = if let Objects::All { filter, .. } = attackers {
            self.noun(filter, Kind::Permanent).plural(Kind::Permanent)
        } else {
            self.objects(attackers)
        };
        let unless = unless_defender_controls.map_or(String::new(), |filter| {
            let permanent = self
                .noun(filter, Kind::Permanent)
                .indefinite(Kind::Permanent);
            format!(" unless defending player controls {permanent}")
        });
        match when {
            When::Never => format!("{creatures} can't attack{unless}"),
            When::OnlyAsSorcery | When::AsInstant | When::AsUsual => {
                format!("{creatures} can attack only at a changed time")
            }
        }
    }

    /// "Spend this mana only to cast a creature spell of the chosen type, and that spell
    /// can't be countered." ([CR 106.6]).
    ///
    /// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
    pub(super) fn spend_only(&mut self, restriction: &ManaRestriction) -> String {
        let spell = self
            .noun(restriction.cast, Kind::Spell)
            .indefinite(Kind::Spell);
        let chosen = if restriction.of_chosen_type {
            " of the chosen type"
        } else {
            ""
        };
        let rider = match restriction.rider {
            Some(&RuleChange {
                what: Governed::Counter(_),
                when: When::Never,
                ..
            }) => ", and that spell can't be countered",
            Some(_) => ", and that spell is changed",
            None => "",
        };
        if let Some(&abilities) = restriction.abilities {
            // "Spend this mana only to cast colorless Eldrazi spells or activate abilities of
            // colorless Eldrazi.": Oracle text says both halves in the plural.
            let spells = self.noun(restriction.cast, Kind::Spell).plural(Kind::Spell);
            let sources = self
                .noun(abilities, Kind::Permanent)
                .plural(Kind::Permanent);
            return format!(
                "Spend this mana only to cast {spells}{chosen} or activate abilities of \
                 {sources}{rider}."
            );
        }
        format!("Spend this mana only to cast {spell}{chosen}{rider}.")
    }
}

/// "Activated abilities of sources with the chosen name can't be activated unless they're mana
/// abilities", "activated abilities of artifacts can't be activated": of the abilities, not of
/// who would activate them. `sources` says whose abilities they are.
fn abilities_of(sources: &str, when: When, mana_abilities: bool) -> String {
    match (when, mana_abilities) {
        (When::Never, false) => {
            format!("{sources} can't be activated unless they're mana abilities")
        }
        (When::Never, true) => format!("{sources} can't be activated"),
        (When::OnlyAsSorcery | When::AsInstant | When::AsUsual, _) => {
            format!("{sources} can be activated only at a changed time")
        }
    }
}

/// "No more than one creature can attack each combat", "no more than two creatures can block
/// each combat" ([CR 508.1c](https://yawgatog.com/resources/magic-rules/#R5081c)).
fn combat_limit(attackers: Option<u8>, blockers: Option<u8>) -> String {
    let limit = |n: u8, verb: &str| {
        let creatures = if n == 1 { "creature" } else { "creatures" };
        format!(
            "no more than {} {creatures} can {verb} each combat",
            number(n)
        )
    };
    let limits: Vec<String> = [(attackers, "attack"), (blockers, "block")]
        .into_iter()
        .filter_map(|(n, verb)| n.map(|n| limit(n, verb)))
        .collect();
    if limits.is_empty() {
        "creatures attack and block as usual".to_owned()
    } else {
        limits.join(" and ")
    }
}

fn zone_list(zones: crate::ZoneSet, conjunction: &str) -> String {
    use crate::Zone;

    let names: Vec<_> = [Zone::Graveyard, Zone::Library]
        .into_iter()
        .chain(
            zones
                .iter()
                .filter(|zone| !matches!(zone, Zone::Graveyard | Zone::Library)),
        )
        .filter(|&zone| zones.contains(zone))
        .map(|zone| match zone {
            Zone::Graveyard => "graveyards".to_owned(),
            Zone::Library => "libraries".to_owned(),
            Zone::Hand => "hands".to_owned(),
            Zone::Battlefield | Zone::Exile | Zone::Stack | Zone::Nowhere | Zone::Merged => {
                super::filters::zone_name(zone).to_owned()
            }
        })
        .collect();
    super::words::list(&names, conjunction)
}

/// A rule change's clause with how long it lasts, when a resolving effect makes it.
fn lasting(clause: String, duration: Option<Duration>) -> String {
    match duration {
        None => clause,
        Some(Duration::EndOfTurn) => format!("{clause} this turn"),
        Some(Duration::UntilYourNextTurn) => format!("until your next turn, {clause}"),
        Some(Duration::Indefinite) => format!("{clause} for the rest of the game"),
    }
}
