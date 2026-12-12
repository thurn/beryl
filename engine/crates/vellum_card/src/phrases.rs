//! Prelude functions that compose the card vocabulary.

use crate::continuous::{Replacement, Rewrite};
use crate::effect::build::{its_controller, unless_pays};
use crate::mana::Hybrid;
use crate::{
    Ability, Amount, CardDef, Colors, Comparison, Condition, Cost, CostPart, Duration, Effect,
    Filter, Governed, KeywordEffect, LayerSpec, ManaCost, Modification, Objects, PlayerRules,
    Players, RuleChange, SpecIx, Subtype, SubtypeWord, Supertypes, TargetSpec, Trigger, Types,
    When,
};

/// The creature subtype and the printed 0/0 black Army token for an amass instruction.
#[derive(Clone, Copy, Debug)]
pub struct Army {
    /// The subtype the chosen Army gains if it lacks it.
    pub subtype: SubtypeWord,
    /// The predefined token created when the player controls no Army.
    pub token: &'static CardDef,
}

impl Army {
    /// Pairs a creature subtype with the token that amassing that subtype creates.
    pub const fn new(subtype: Subtype, token: &'static CardDef) -> Self {
        Self {
            subtype: SubtypeWord::new(subtype),
            token,
        }
    }
}

/// Amass the given subtype, putting `n` +1/+1 counters on the Army you choose.
pub const fn amass(army: Army, n: u8) -> Effect {
    Effect::Amass {
        player: Players::You,
        army,
        count: Amount::Fixed(n),
    }
}

/// The largest N of [`bolster`].
pub const BOLSTER_MOST: u8 = 10;

/// Bolster's instructions, by N. A const fn cannot make a static of its argument, so each N
/// has its entry here; the entry at 0 is never used.
static BOLSTER: [KeywordEffect; BOLSTER_MOST as usize + 1] = {
    let mut effects = [KeywordEffect::Bolster {
        player: Players::You,
        count: Amount::Fixed(0),
    }; BOLSTER_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= BOLSTER_MOST {
        effects[n as usize] = KeywordEffect::Bolster {
            player: Players::You,
            count: Amount::Fixed(n),
        };
        n += 1;
    }
    effects
};

/// "Bolster N" ([`KeywordEffect::Bolster`]), as "When this creature enters, bolster 2."
/// (Sandsteppe Scavenger) or "Bolster 4." (Dromoka's Gift) say. N runs from 1 to
/// [`BOLSTER_MOST`]; a larger N fails to build.
pub const fn bolster(n: u8) -> Effect {
    assert!(n >= 1 && n <= BOLSTER_MOST, "bolster runs from 1 to 10");
    Effect::Keyword(&BOLSTER[n as usize])
}

/// The largest N of [`connives_n`].
pub const CONNIVE_MOST: u8 = 10;

/// "This creature connives N", by N. A const fn cannot make a static of its argument, so each N
/// has its entry here; the entry at 0 is never used.
static CONNIVE: [KeywordEffect; CONNIVE_MOST as usize + 1] = {
    let mut effects = [KeywordEffect::Connive {
        objects: Objects::This,
        count: Amount::Fixed(0),
    }; CONNIVE_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= CONNIVE_MOST {
        effects[n as usize] = KeywordEffect::Connive {
            objects: Objects::This,
            count: Amount::Fixed(n),
        };
        n += 1;
    }
    effects
};

/// "[Objects] connives" ([`KeywordEffect::Connive`] of one), as "Whenever a player casts their
/// second spell each turn, this creature connives." (Ledger Shredder) or "When this creature
/// enters, it connives." (Raffine's Informant) say. A const fn cannot make a static of its
/// argument, so it takes [`Objects::This`] only; a card that tells other objects to connive
/// writes `Effect::Keyword(&KeywordEffect::Connive { .. })` itself.
pub const fn connives(objects: Objects) -> Effect {
    connives_n(objects, 1)
}

/// "[Objects] connives N" ([`KeywordEffect::Connive`]), N from 1 to [`CONNIVE_MOST`], of
/// [`Objects::This`] only, as [`connives`] says.
pub const fn connives_n(objects: Objects, n: u8) -> Effect {
    assert!(
        matches!(objects, Objects::This),
        "connives names this object: write KeywordEffect::Connive for any other"
    );
    assert!(n >= 1 && n <= CONNIVE_MOST, "connive runs from 1 to 10");
    Effect::Keyword(&CONNIVE[n as usize])
}

/// "Learn." ([`KeywordEffect::Learn`] of the ability's controller), as Eyetwitch's "When this
/// creature dies, learn." and Sparring Regimen's attack trigger say.
pub const fn learn() -> Effect {
    Effect::Keyword(&KeywordEffect::Learn(Players::You))
}

/// "Clash with an opponent." ([`KeywordEffect::Clash`]), as Whirlpool Whelm and Broken
/// Ambitions say before "If you win, ...".
pub const fn clash_with_an_opponent() -> Effect {
    Effect::Keyword(&KeywordEffect::Clash {
        opponent: Players::EachOpponent,
    })
}

static POPULATE: KeywordEffect = KeywordEffect::Populate {
    player: Players::You,
};

/// "Populate" ([`KeywordEffect::Populate`]), as Rootborn Defenses and Vitu-Ghazi Guildmage
/// say: "Create a token that's a copy of a creature token you control."
pub const fn populate() -> Effect {
    Effect::Keyword(&POPULATE)
}

/// The largest N of [`firebending`].
pub const FIREBENDING_MOST: u8 = 10;

/// Firebending's mana, by N. A const fn cannot make a static of its argument, so each N has its
/// entry here; the entry at 0 is never used.
static FIREBENDING: [Effect; FIREBENDING_MOST as usize + 1] = {
    let mut effects = [firebending_mana(Amount::Fixed(0)); FIREBENDING_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= FIREBENDING_MOST {
        effects[n as usize] = firebending_mana(Amount::Fixed(n));
        n += 1;
    }
    effects
};

/// "Firebending N" ([`Ability::firebending`]): "Whenever this creature attacks, add N {R}. This
/// mana lasts until end of combat." Zuko, Exiled Prince has firebending 3 and Fire Sages
/// firebending 1. N runs from 1 to [`FIREBENDING_MOST`]; a larger N fails to build.
pub const fn firebending(n: u8) -> Ability {
    assert!(
        n >= 1 && n <= FIREBENDING_MOST,
        "firebending runs from 1 to 10"
    );
    Ability::firebending(&FIREBENDING[n as usize])
}

/// Firebending's mana of `amount` {R} ([`Effect::AddManaUntilEndOfCombat`]), for "Firebending
/// X, where X is this creature's power" (Firebending Student):
/// `Ability::firebending(&firebending_mana(Amount::Power(Objects::This)))`.
pub const fn firebending_mana(amount: Amount) -> Effect {
    Effect::AddManaUntilEndOfCombat {
        player: Players::You,
        color: crate::ManaColor::Red,
        amount,
    }
}

/// Matches an instant or sorcery spell or card.
pub const fn instant_or_sorcery() -> Filter {
    Filter::Types(Types::INSTANT.union(Types::SORCERY))
}

/// Matches a creature you control.
pub const fn creature_you_control() -> Filter {
    Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)])
}

/// Earthbend's target, "target land you control" (see CR 701.66a), for an ability whose
/// effect is an [`Effect::Earthbend`] of it (Earthbending Lesson, Badgermole Cub).
pub const fn earthbend_target() -> TargetSpec {
    TargetSpec::permanent(Filter::All(&[
        Filter::Types(Types::LAND),
        Filter::Whose(&Players::You),
    ]))
}

/// Matches a nonbasic land (Wasteland, Blood Moon).
pub const fn nonbasic_land() -> Filter {
    Filter::All(&[
        Filter::Types(Types::LAND),
        Filter::Not(&Filter::Supertypes(Supertypes::BASIC)),
    ])
}

/// Tap and sacrifice this permanent to pay the activation cost.
pub const fn tap_and_sacrifice() -> Cost {
    Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE])
}

/// When this permanent enters, do `effect`.
pub const fn when_enters(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ENTERS).effect(effect)
}

/// When this permanent leaves the battlefield, do `effect`. A card whose one printed ability is
/// "When this creature enters or leaves the battlefield, [effect]" (Keldon Marauders, Aven
/// Riftwatcher) lists `when_enters(effect)` and then `when_leaves(effect).in_paragraph_before()`
/// with the same `&'static Effect`: two triggered abilities behave as the printed one does, and
/// the renderer says them as one sentence.
pub const fn when_leaves(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::LEAVES).effect(effect)
}

/// Whenever this creature attacks, do `effect`.
pub const fn whenever_attacks(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ATTACKS).effect(effect)
}

/// Do `effect` unless the first target's controller pays `mana`.
pub const fn unless_its_controller_pays(effect: &'static Effect, mana: ManaCost) -> Effect {
    unless_pays(effect, its_controller(), mana)
}

/// The search of partner with's trigger ([CR 702.124j]): "target player may search their
/// library for a card named [name], reveal it, put it into their hand, then shuffle." Oracle's
/// reminder text says it shorter: "target player may put [name] into their hand from their
/// library, then shuffle." Pass it to [`partner_with_trigger`] inside
/// `may(target_player(), &partner_with_search(name))`.
///
/// [CR 702.124j]: https://yawgatog.com/resources/magic-rules/#R702124j
pub const fn partner_with_search(name: &'static str) -> Effect {
    Effect::Search {
        player: crate::effect::build::target_player(),
        filter: Filter::Named(name),
        count: Amount::Fixed(1),
        found: crate::Found::RevealToHand,
    }
}

/// Partner with's second ability ([CR 702.124j]): "When this permanent enters, target player
/// may search their library for a card named [name], reveal it, put it into their hand, then
/// shuffle." `effect` is `may(target_player(), &partner_with_search(name))`. The face lists it
/// right after `Ability::commander_keyword(CommanderKeyword::PartnerWith(name))`, whose line
/// says both, as Amy Pond and Pir, Imaginative Rascal do.
///
/// [CR 702.124j]: https://yawgatog.com/resources/magic-rules/#R702124j
pub const fn partner_with_trigger(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ENTERS)
        .target(&const { TargetSpec::player() })
        .effect(effect)
}

/// "[Players] can't gain life [duration]" from a resolving spell or ability: Skullcrack's
/// "Players can't gain life this turn" ([`Duration::EndOfTurn`]), and Stigma Lasher's and
/// Screaming Nemesis's "that player can't gain life for the rest of the game"
/// ([`Duration::Indefinite`]), which lasts after its source leaves the battlefield. A static
/// "Players can't gain life." is [`Ability::rule_change`] of
/// [`PlayerRules::CANT_GAIN_LIFE`].
///
/// # Panics
///
/// At compile time, for players with no rule change below: you, each opponent, each player,
/// that player, and the first four targets.
pub const fn cant_gain_life(players: Players, duration: Duration) -> Effect {
    const fn of(players: Players) -> RuleChange {
        RuleChange {
            players,
            what: Governed::Player(PlayerRules::CANT_GAIN_LIFE),
            when: When::AsUsual,
        }
    }
    static YOU: RuleChange = of(Players::You);
    static OPPONENTS: RuleChange = of(Players::EachOpponent);
    static EVERYONE: RuleChange = of(Players::EachPlayer);
    static THAT_PLAYER: RuleChange = of(Players::ThatPlayer);
    static TARGETS: [RuleChange; 4] = [
        of(Players::Target(SpecIx::new(0))),
        of(Players::Target(SpecIx::new(1))),
        of(Players::Target(SpecIx::new(2))),
        of(Players::Target(SpecIx::new(3))),
    ];
    let rule = match players {
        Players::You => &YOU,
        Players::EachOpponent => &OPPONENTS,
        Players::EachPlayer => &EVERYONE,
        Players::ThatPlayer => &THAT_PLAYER,
        Players::Target(n) if (n.get() as usize) < TARGETS.len() => &TARGETS[n.get() as usize],
        Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::SubgameNonwinners
        | Players::EachOther(_)
        | Players::Enchanted
        | Players::DefendingPlayer => {
            panic!("cant_gain_life has no rule change for these players")
        }
    };
    Effect::ChangeRule { rule, duration }
}

/// "This creature enters tapped with [count] [kind] counters on it" (see CR 614.1c), as
/// Tonberry ("enters tapped with a stun counter on it"), Sleep-Cursed Faerie and Baloth Prime
/// say: the two replacement effects [`Replacement::ENTERS_TAPPED`] and `counters`, a
/// [`Replacement::enters_with_counters`], printed as one sentence. Put both in the face's
/// abilities: `const ENTERS: [Ability; 2] = enters_tapped_with_counters(&...)`, then
/// `ENTERS[0], ENTERS[1]`.
pub const fn enters_tapped_with_counters(counters: &'static Replacement) -> [Ability; 2] {
    assert!(
        matches!(counters.rewrite, Rewrite::EntersWithCounters(..)),
        "an enters-with-counters replacement"
    );
    [
        Ability::replacing(&Replacement::ENTERS_TAPPED),
        Ability::replacing(counters).in_paragraph_before(),
    ]
}

/// The most devotion [`not_creature_below_devotion`] compares with: a two-color God's seven.
pub const DEVOTION_MOST: u8 = 7;

/// The colors a devotion of [`not_creature_below_devotion`] may count: each color alone, then
/// each pair of two colors, in [`Hybrid::PAIRS`]' order.
const DEVOTION_COLORS: [Colors; 15] = {
    let mut colors = [Colors::EACH[0]; 15];
    let mut i = 0;
    while i < 5 {
        colors[i] = Colors::EACH[i];
        i += 1;
    }
    while i < 15 {
        colors[i] = Colors(Hybrid::PAIRS[i - 5]);
        i += 1;
    }
    colors
};

/// The static abilities of [`not_creature_below_devotion`], by colors and devotion. A const fn
/// cannot make a static of its arguments, so each has its entry here.
static BELOW_DEVOTION: [[LayerSpec; DEVOTION_MOST as usize + 1]; 15] = {
    const NOT_CREATURE: &[Modification] = &[Modification::RemoveTypes(Types::CREATURE)];
    let blank = LayerSpec {
        affected: Objects::This,
        condition: None,
        modifications: NOT_CREATURE,
    };
    let mut specs = [[blank; DEVOTION_MOST as usize + 1]; 15];
    let mut c = 0;
    while c < 15 {
        let mut n: u8 = 0;
        while n <= DEVOTION_MOST {
            specs[c][n as usize].condition = Some(Condition::Compare(
                Amount::Devotion {
                    players: Players::You,
                    colors: DEVOTION_COLORS[c],
                },
                Comparison::LessThan,
                Amount::Fixed(n),
            ));
            n += 1;
        }
        c += 1;
    }
    specs
};

/// "As long as your devotion to [colors] is less than [n], this isn't a creature" (see
/// CR 700.5), the static ability of the Theros Gods: Purphoros, God of the Forge's "As long as
/// your devotion to red is less than five, Purphoros isn't a creature.", Heliod, Sun-Crowned's
/// to white, and a two-color God's, such as Athreos, God of Passage's "to white and black is
/// less than seven". It applies only on the battlefield, so the card is a creature card in
/// every other zone. Its type change applies in layer 4, before an effect that removes all
/// abilities applies in layer 6, so a God that loses all abilities still stops being a
/// creature while its devotion is low.
///
/// # Panics
///
/// At compile time, for `colors` that are not one color or two, or `n` over
/// [`DEVOTION_MOST`].
pub const fn not_creature_below_devotion(colors: Colors, n: u8) -> Ability {
    assert!(n <= DEVOTION_MOST, "a God compares with at most seven");
    let mut c = 0;
    while c < DEVOTION_COLORS.len() {
        if DEVOTION_COLORS[c].0 == colors.0 {
            return Ability::static_ability(&BELOW_DEVOTION[c][n as usize]);
        }
        c += 1;
    }
    panic!("devotion to one color or two")
}
