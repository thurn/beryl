//! A template of each part against the Oracle text of a card it renders: an effect, a cost,
//! a trigger, a static ability and a target's filter. Each definition here is written the
//! way that card's file writes it; the expected text is the card's Oracle text.

mod attack_keywords;
mod block_keywords;
mod casting_options;
mod casts;
mod commander;
mod countdowns;
mod creature_types;
mod designations;
mod dice;
mod dies_keywords;
mod draws;
mod dungeons;
mod graveyards;
mod keywords;
mod land_plays;
mod library;
mod life;
mod mana;
mod opening;
mod paid_entry;
mod paid_kinds;
mod payments;
mod protection;
mod repeats;
mod retarget;
mod sacrifice;
mod upkeep;
mod ward;
mod xvalues;

use super::{render, render_ability};
use crate::CounterKind;
use crate::ability::{Ability, Behavior, Custom, Says};
use crate::characteristics::{Supertypes, Types};
use crate::continuous::{Governed, LayerSpec, Modification, Replacement, RuleChange, When};
use crate::cost::{Cost, CostPart};
use crate::definition::{CardDef, Face, card};
use crate::effect::build::may;
use crate::effect::build::{
    carried_object, counter, deal_damage_to, deal_damage_to_any_target, delay_with, destroy, dig,
    discard, draw, exile, exile_until_this_leaves, flip_coin, hand_of, if_then,
    if_you_lose_the_flip, may_cast_free, permanents, put_any_on_bottom, put_back,
    return_to_battlefield, sequence, target, this, those, you,
};
use crate::effect::{
    Amount, Comparison, Condition, Effect, LibraryOrder, LibraryRest, Objects, Players, Taken,
};
use crate::filter::Filter;
use crate::ids::TurnStep;
use crate::mana::{ManaSet, mana};
use crate::phrases::creature_you_control;
use crate::target::{TargetKind, TargetSpec};
use crate::trigger::{Subject, Trigger, TriggerEvent};

/// A one-face card named `name`.
const fn one_face(name: &'static str, face: &'static [Face]) -> CardDef {
    card(name, face)
}

/// An effect: Jace, the Mind Sculptor's "0: Draw three cards, then put two cards from your
/// hand on top of your library in any order."
#[test]
fn an_effect_renders_as_its_oracle_sentence() {
    static BRAINSTORM: Effect = sequence(&[draw(you(), 3), put_back(you(), 2)]);
    static JACE: CardDef = one_face(
        "Jace, the Mind Sculptor",
        &[Face::EMPTY
            .types(Types::PLANESWALKER)
            .supertypes(Supertypes::LEGENDARY)
            .loyalty(3)
            .abilities(&[Ability::loyalty(0).effect(&BRAINSTORM)])],
    );
    assert_eq!(
        render(&JACE),
        "0: Draw three cards, then put two cards from your hand on top of your library in any \
         order."
    );
}

#[test]
fn surveil_renders_its_reminder_for_one_or_more_cards() {
    use crate::effect::build::surveil;

    const ONE: Effect = surveil(you(), 1);
    const TWO: Effect = surveil(you(), 2);
    assert_eq!(
        super::render_ability(&Ability::spell().effect(&ONE)),
        "Surveil 1. (Look at the top card of your library. You may put it into your graveyard.)"
    );
    assert_eq!(
        super::render_ability(&Ability::spell().effect(&TWO)),
        "Surveil 2. (Look at the top two cards of your library, then put any number of them \
         into your graveyard and the rest on top of your library in any order.)"
    );
}

#[test]
fn any_number_from_hand_and_a_draw_of_that_many_plus_one_render_as_one_sentence() {
    static EFFECT: Effect = sequence(&[
        put_any_on_bottom(you()),
        Effect::Draw {
            player: you(),
            count: Amount::Plus(1, &Amount::ThatMany),
        },
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&EFFECT)),
        "Put any number of cards from your hand on the bottom of your library, then draw that \
         many cards plus one."
    );
}

/// A cost: Strip Mine's "{T}: Add {C}." and "{T}, Sacrifice this land: Destroy target land."
#[test]
fn a_cost_renders_before_its_colon() {
    static STRIP_MINE: CardDef = one_face(
        "Strip Mine",
        &[Face::EMPTY.types(Types::LAND).abilities(&[
            Ability::tap_for_mana(ManaSet::one(crate::ManaColor::Colorless)),
            Ability::activated(Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]))
                .targeting(&[TargetSpec::one(
                    TargetKind::Permanent,
                    Filter::Types(Types::LAND),
                )])
                .effect(&destroy(target())),
        ])],
    );
    assert_eq!(
        render(&STRIP_MINE),
        "{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target land."
    );
}

/// A trigger: Mana Crypt's "At the beginning of your upkeep, flip a coin. If you lose the
/// flip, this artifact deals 3 damage to you."
#[test]
fn a_trigger_leads_its_effect() {
    static UPKEEP: Trigger = Trigger::step(TurnStep::Upkeep, Players::You);
    static FLIP: Effect = sequence(&[
        flip_coin(you()),
        if_then(if_you_lose_the_flip(), &deal_damage_to(you(), 3)),
    ]);
    static MANA_CRYPT: CardDef = one_face(
        "Mana Crypt",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::triggered(&UPKEEP).effect(&FLIP)])],
    );
    assert_eq!(
        render(&MANA_CRYPT),
        "At the beginning of your upkeep, flip a coin. If you lose the flip, this artifact \
         deals 3 damage to you."
    );
}

/// A static ability: Teferi, Time Raveler's "Each opponent can cast spells only any time
/// they could cast a sorcery."
#[test]
fn a_static_ability_says_what_it_changes() {
    static SORCERY_SPEED: RuleChange = RuleChange {
        players: Players::EachOpponent,
        what: Governed::CastSpells(Filter::Any),
        when: When::OnlyAsSorcery,
    };
    assert_eq!(
        render_ability(&Ability::rule_change(&SORCERY_SPEED)),
        "Each opponent can cast spells only any time they could cast a sorcery."
    );
}

/// A companion ability and a permission to cast from a graveyard once each turn: Lurrus of the
/// Dream-Den's "Companion — Each permanent card in your starting deck has mana value 2 or
/// less." and "Once during each of your turns, you may cast a permanent spell with mana value
/// 2 or less from your graveyard."
#[test]
fn a_companion_condition_and_a_graveyard_permission() {
    use crate::ability::DeckCondition;
    const PERMANENT: Filter = Filter::Types(Types::PERMANENT);
    static CONDITION: DeckCondition = DeckCondition {
        each: PERMANENT,
        has: Filter::ManaValueAtMost(2),
    };
    static SMALL: Filter = Filter::All(&[PERMANENT, Filter::ManaValueAtMost(2)]);
    assert_eq!(
        render_ability(&Ability::companion(&CONDITION)),
        "Companion — Each permanent card in your starting deck has mana value 2 or less."
    );
    assert_eq!(
        render_ability(&Ability::cast_from_graveyard_each_turn(&SMALL)),
        "Once during each of your turns, you may cast a permanent spell with mana value 2 or \
         less from your graveyard."
    );
}

/// A target's filter: Portable Hole's "When this artifact enters, exile target nonland
/// permanent an opponent controls with mana value 2 or less until this artifact leaves the
/// battlefield."
#[test]
fn a_filter_renders_as_a_noun_phrase() {
    static HOLE: Effect = exile_until_this_leaves(target());
    static PORTABLE_HOLE: CardDef = one_face(
        "Portable Hole",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::triggered(&Trigger::ENTERS)
                .targeting(&[TargetSpec::one(
                    TargetKind::Permanent,
                    Filter::All(&[
                        Filter::Not(&Filter::Types(Types::LAND)),
                        Filter::Whose(&Players::EachOpponent),
                        Filter::ManaValueAtMost(2),
                    ]),
                )])
                .effect(&HOLE)])],
    );
    assert_eq!(
        render(&PORTABLE_HOLE),
        "When this artifact enters, exile target nonland permanent an opponent controls with \
         mana value 2 or less until this artifact leaves the battlefield."
    );
}

#[test]
fn draw_count_renders_the_condition_and_the_whole_instruction() {
    static ABILITY: Ability = Ability::replacing(&Replacement::draws_plus(Players::You, 1))
        .only_if(&Condition::Compare(
            Amount::Count(&hand_of(&Players::You)),
            Comparison::AtMost,
            Amount::Fixed(1),
        ));
    assert_eq!(
        render_ability(&ABILITY),
        "As long as you have one or fewer cards in hand, if you would draw one or more cards, \
         you draw that many cards plus one instead."
    );
}

/// An ability with no card to read refers to itself generically, and a Rust body, which
/// has no text, renders as a marked placeholder.
#[test]
fn a_bare_ability_and_a_rust_body() {
    static COUNTER: Effect = counter(target());
    static BODY: fn() = || {};
    static A_SPELL: [TargetSpec; 1] = [TargetSpec::one(TargetKind::Spell, Filter::Any)];
    let counterspell = Ability::spell().targeting(&A_SPELL).effect(&COUNTER);
    assert_eq!(render_ability(&counterspell), "Counter target spell.");
    let custom = Ability::activated(Cost::mana(mana("{1}")))
        .custom(Behavior::Custom(Custom::new(&BODY, &Says::NOTHING)));
    assert_eq!(render_ability(&custom), "{1}: [custom ability].");
}

/// Two piles in one sentence: Stock Up's "Look at the top five cards of your library. Put two
/// of them into your hand and the rest on the bottom of your library in any order."
#[test]
fn a_dig_puts_both_piles_in_one_sentence() {
    static STOCK_UP: Effect = dig(you(), 5, Taken::Put(2), LibraryOrder::Any);
    assert_eq!(
        render_ability(&Ability::spell().effect(&STOCK_UP)),
        "Look at the top five cards of your library. Put two of them into your hand and the \
         rest on the bottom of your library in any order."
    );
}

#[test]
fn a_dig_renders_revealing_then_taking_and_moving_the_rest() {
    static BY_TYPE: Effect = dig(you(), 10, Taken::OneOfEachType, LibraryOrder::Random);
    static PERMANENT: Effect = Effect::Dig {
        player: you(),
        look: Amount::Fixed(4),
        take: Taken::MayTakeRevealed(Filter::Types(Types::PERMANENT)),
        top: 0,
        top_optional: false,
        rest: LibraryRest::Graveyard,
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&BY_TYPE)),
        "Reveal the top ten cards of your library. For each card type, you may put a card of \
         that type from among the revealed cards into your hand. Put the rest on the bottom of \
         your library in a random order."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&PERMANENT)),
        "Reveal the top four cards of your library. You may put a permanent card from among \
         them into your hand. Put the rest into your graveyard."
    );
}

/// A discarded card named after the object itself: Malcolm, Alluring Scoundrel's "Draw a
/// card, then discard a card. If there are four or more chorus counters on Malcolm, you may
/// cast the discarded card without paying its mana cost." Its "it" would mean Malcolm.
#[test]
fn a_discarded_card_is_named_once_it_would_be_ambiguous() {
    static LOOT: Effect = sequence(&[
        draw(you(), 1),
        discard(you(), 1),
        if_then(
            Condition::Compare(
                Amount::Counters(this(), CounterKind::Chorus),
                Comparison::AtLeast,
                Amount::Fixed(4),
            ),
            &may_cast_free(you(), those()),
        ),
    ]);
    static MALCOLM: CardDef = one_face(
        "Malcolm, Alluring Scoundrel",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .supertypes(Supertypes::LEGENDARY)
            .abilities(&[
                Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER).effect(&LOOT),
            ])],
    );
    assert_eq!(
        render(&MALCOLM),
        "Whenever Malcolm deals combat damage to a player, draw a card, then discard a card. If \
         there are four or more chorus counters on Malcolm, you may cast the discarded card \
         without paying its mana cost."
    );
}

/// A target that is a permanent or a player: Lightning Bolt's "Lightning Bolt deals 3 damage
/// to any target."
#[test]
fn any_target_is_said_without_the_word_target() {
    static LIGHTNING_BOLT: CardDef = one_face(
        "Lightning Bolt",
        &[Face::EMPTY
            .types(Types::INSTANT)
            .abilities(&[Ability::spell()
                .targeting(&[TargetSpec::any_target()])
                .effect(&deal_damage_to_any_target(3))])],
    );
    assert_eq!(
        render(&LIGHTNING_BOLT),
        "Lightning Bolt deals 3 damage to any target."
    );
}

/// A delayed ability that acts on the object it carries says its trigger last: Flickerwisp's
/// "When this creature enters, exile another target permanent. Return that card to the
/// battlefield under its owner's control at the beginning of the next end step."
#[test]
fn a_delayed_ability_on_a_carried_object_says_its_trigger_last() {
    static FLICKERWISP: CardDef = one_face(
        "Flickerwisp",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::triggered(&Trigger::ENTERS)
                .targeting(&[TargetSpec::permanent(Filter::Any).other()])
                .effect(&sequence(&[exile(target()), delay_with(1, those())])),
            Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                .effect(&return_to_battlefield(carried_object())),
        ])],
    );
    assert_eq!(
        render(&FLICKERWISP),
        "When this creature enters, exile another target permanent. Return that card to the \
         battlefield under its owner's control at the beginning of the next end step."
    );
}

/// A creature that can't block and returns itself from its owner's graveyard, as
/// Bloodghast's "This creature can't block." and "Whenever a land you control enters, you
/// may return this card from your graveyard to the battlefield." say (its ability word
/// aside).
#[test]
fn a_card_in_a_graveyard_calls_itself_this_card_and_a_creature_can_be_unable_to_block() {
    static CANT_BLOCK: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::Block(Objects::This),
        when: When::Never,
    };
    static RETURN: Effect = return_to_battlefield(Objects::This);
    static GHAST: CardDef = one_face(
        "Test Ghast",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::rule_change(&CANT_BLOCK),
            Ability::triggered(&Trigger::of(
                TriggerEvent::Enters,
                Subject::A(Filter::All(&[
                    Filter::Types(Types::LAND),
                    Filter::Whose(&Players::You),
                ])),
            ))
            .in_graveyard()
            .effect(&may(you(), &RETURN)),
        ])],
    );
    assert_eq!(
        render(&GHAST),
        "This creature can't block.\nWhenever a land you control enters, you may return \
         this card from your graveyard to the battlefield."
    );
}

#[test]
fn spend_as_any_color_renders_as_a_rule_sentence() {
    static CREATURES_YOU_CONTROL: &[Filter] =
        &[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)];
    static RULE: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::SpendAsAnyColor(Filter::All(CREATURES_YOU_CONTROL)),
        when: When::AsUsual,
    };
    assert_eq!(
        render_ability(&Ability::rule_change(&RULE)),
        "You may spend mana as though it were mana of any color to activate abilities of \
         creatures you control."
    );
}

/// An alternative cost a rule gives, as Omniscience's and Aluren's.
#[test]
fn an_alternative_cost_rule_renders_as_oracle_text_says_it() {
    static FROM_HAND: RuleChange =
        RuleChange::cast_without_paying(Players::You, Filter::Any, Some(crate::Zone::Hand));
    static ANYWHERE: RuleChange =
        RuleChange::cast_without_paying(Players::EachPlayer, Filter::Types(Types::CREATURE), None);
    static AS_INSTANT: RuleChange = RuleChange::cast_without_paying_as_instant(
        Players::EachPlayer,
        Filter::All(&[Filter::Types(Types::CREATURE), Filter::ManaValueAtMost(3)]),
        None,
    );
    assert_eq!(
        render_ability(&Ability::rule_change(&FROM_HAND)),
        "You may cast spells from your hand without paying their mana costs."
    );
    assert_eq!(
        render_ability(&Ability::rule_change(&ANYWHERE)),
        "Each player may cast creature spells without paying their mana costs."
    );
    assert_eq!(
        render_ability(&Ability::rule_change(&AS_INSTANT)),
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash."
    );
}

/// A counter total across a set of permanents, as in Chronicler of Heroes' "When this creature
/// enters, if you control a creature with a +1/+1 counter on it, draw a card." It must not
/// read as a counter on every creature, while a single permanent still says "on".
#[test]
fn a_counter_total_across_permanents_is_said_among_them() {
    static AT_LEAST_ONE: Condition = Condition::Compare(
        Amount::Counters(permanents(creature_you_control()), CounterKind::PlusOne),
        Comparison::AtLeast,
        Amount::Fixed(1),
    );
    static ON_THIS: Condition = Condition::Compare(
        Amount::Counters(this(), CounterKind::PlusOne),
        Comparison::AtLeast,
        Amount::Fixed(1),
    );
    static DRAW: Effect = draw(you(), 1);
    static AMONG: Effect = if_then(AT_LEAST_ONE, &DRAW);
    static ON: Effect = if_then(ON_THIS, &DRAW);
    let among = render_ability(&Ability::spell().effect(&AMONG));
    assert!(
        among.contains("there is a +1/+1 counter among creatures you control"),
        "{among}"
    );
    let on = render_ability(&Ability::spell().effect(&ON));
    assert!(on.contains("counter on "), "{on}");
}

/// [`Filter::WithCounter`] agrees with the number of the noun it qualifies: plural "with
/// +1/+1 counters on them" and singular "with a +1/+1 counter on it".
#[test]
fn with_counter_filter_renders_singular_and_plural() {
    static WITH_PLUS_ONE: Filter = Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Whose(&Players::You),
        Filter::WithCounter(CounterKind::PlusOne),
    ]);
    static STATIC: LayerSpec = LayerSpec {
        affected: permanents(WITH_PLUS_ONE),
        condition: None,
        modifications: &[Modification::ModifyPt(1, 1)],
    };
    static DESTROY: Effect = destroy(target());
    static TARGETS: [TargetSpec; 1] = [TargetSpec::one(TargetKind::Permanent, WITH_PLUS_ONE)];
    assert_eq!(
        render_ability(&Ability::static_ability(&STATIC)),
        "Creatures you control with +1/+1 counters on them get +1/+1."
    );
    let targeted = Ability::spell().targeting(&TARGETS).effect(&DESTROY);
    assert_eq!(
        render_ability(&targeted),
        "Destroy target creature you control with a +1/+1 counter on it."
    );
}

#[test]
fn combat_status_renders_in_the_target_subject() {
    static ATTACKER: Filter = Filter::All(&[Filter::Types(Types::CREATURE), Filter::Attacking]);
    static NONATTACKER: Filter = Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Not(&Filter::Attacking),
    ]);
    let subject = |filter| {
        super::render_target_subject(
            TargetSpec::one(TargetKind::Permanent, filter),
            &crate::Words::NONE,
        )
    };
    assert_eq!(subject(ATTACKER).as_deref(), Some("an attacking creature"));
    assert_eq!(
        subject(NONATTACKER).as_deref(),
        Some("a nonattacking creature")
    );
}

#[test]
fn creature_token_filters_render_in_oracle_order() {
    static TOKEN: Filter = Filter::All(&[Filter::Token, Filter::Types(Types::CREATURE)]);
    static NONTOKEN: Filter =
        Filter::All(&[Filter::Types(Types::CREATURE), Filter::Not(&Filter::Token)]);
    static TOKEN_BUFF: LayerSpec = LayerSpec {
        affected: permanents(TOKEN),
        condition: None,
        modifications: &[Modification::ModifyPt(1, 1)],
    };
    static NONTOKEN_BUFF: LayerSpec = LayerSpec {
        affected: permanents(NONTOKEN),
        condition: None,
        modifications: &[Modification::ModifyPt(1, 1)],
    };
    let subject = |filter| {
        super::render_target_subject(
            TargetSpec::one(TargetKind::Permanent, filter),
            &crate::Words::NONE,
        )
    };
    assert_eq!(subject(TOKEN).as_deref(), Some("a creature token"));
    assert_eq!(subject(NONTOKEN).as_deref(), Some("a nontoken creature"));
    assert_eq!(subject(Filter::Token).as_deref(), Some("a token"));
    assert_eq!(
        render_ability(&Ability::static_ability(&TOKEN_BUFF)),
        "All creature tokens get +1/+1."
    );
    assert_eq!(
        render_ability(&Ability::static_ability(&NONTOKEN_BUFF)),
        "All nontoken creatures get +1/+1."
    );
}

/// A mana ability's product of several terms ([`Ability::mana_of`]), as Oracle text writes
/// each: fixed symbols run together, a counted term says what it counts, and units chosen
/// apart list every choice.
#[test]
fn a_product_of_terms_renders_as_oracle_text() {
    use crate::ManaColor::{Black, Blue, White};
    use crate::Term;
    use crate::effect::build::{permanents, yours};
    use crate::filter::Filter;
    use crate::mana::mana;
    static SWAMPS: Objects = permanents(Filter::All(&[
        Filter::Subtype(crate::Subtype::Swamp),
        yours(),
    ]));
    static SIGNET: [Term; 2] = [Term::one(White), Term::one(Blue)];
    static COFFERS: [Term; 1] = [Term::counted(Black, Amount::Count(&SWAMPS))];
    static GATE: [Term; 1] = [Term::each_of(0b11, 2)];
    let signet = Ability::mana_of(Cost::of(mana("{1}"), &[CostPart::TAP]), &SIGNET);
    assert_eq!(render_ability(&signet), "{1}, {T}: Add {W}{U}.");
    let coffers = Ability::mana_of(Cost::of(mana("{2}"), &[CostPart::TAP]), &COFFERS);
    assert_eq!(
        render_ability(&coffers),
        "{2}, {T}: Add {B} for each Swamp you control."
    );
    let gate = Ability::mana_of(Cost::of(mana("{W/U}"), &[CostPart::TAP]), &GATE);
    assert_eq!(
        render_ability(&gate),
        "{W/U}, {T}: Add {W}{W}, {W}{U}, or {U}{U}."
    );
}

/// The combat requirements, restrictions and cost to attack, each as the cards print it:
/// Taunting Elf, Lure, Emergent Growth's second clause, Bloodrock Cyclops, Mogg Flunkies,
/// Silent Arbiter's two abilities and Propaganda.
#[test]
fn a_combat_rule_says_what_it_requires_or_restricts() {
    use crate::continuous::Duration;
    use crate::effect::build::change_rule;
    use crate::mana::ManaCost;
    use crate::{Subtype, Subtypes};

    const fn rule(players: Players, what: Governed) -> RuleChange {
        RuleChange {
            players,
            what,
            when: When::AsUsual,
        }
    }
    static TAUNT: RuleChange = rule(Players::You, Governed::MustBlock(Objects::This));
    static LURE: RuleChange = rule(Players::You, Governed::MustBlock(Objects::AttachedTo));
    static PREY: RuleChange = rule(Players::You, Governed::MustBeBlocked(target()));
    static CYCLOPS: RuleChange = rule(Players::You, Governed::MustAttack(Objects::This));
    static FLUNKIES: RuleChange = rule(
        Players::You,
        Governed::Alone {
            attack: true,
            block: true,
            creatures: Objects::This,
        },
    );
    static ONE_ATTACKER: RuleChange = rule(
        Players::EachPlayer,
        Governed::CombatLimit {
            attackers: Some(1),
            blockers: None,
        },
    );
    static ONE_BLOCKER: RuleChange = rule(
        Players::EachPlayer,
        Governed::CombatLimit {
            attackers: None,
            blockers: Some(1),
        },
    );
    static PROPAGANDA: RuleChange = rule(Players::You, Governed::AttackCost(ManaCost::generic(2)));
    static PREY_EFFECT: Effect = change_rule(&PREY, Duration::EndOfTurn);
    static CREATURE: TargetSpec = TargetSpec::permanent(Filter::Types(Types::CREATURE));

    static LURE_CARD: CardDef = one_face(
        "Test Lure",
        &[Face::EMPTY
            .types(Types::ENCHANTMENT)
            .subtypes(Subtypes::of(&[Subtype::Aura]))
            .abilities(&[
                Ability::spell().target(&CREATURE),
                Ability::rule_change(&LURE),
            ])],
    );
    static PROPAGANDA_CARD: CardDef = one_face(
        "Test Propaganda",
        &[Face::EMPTY
            .types(Types::ENCHANTMENT)
            .abilities(&[Ability::rule_change(&PROPAGANDA)])],
    );
    assert_eq!(
        render_creature_rule(&TAUNT),
        "All creatures able to block this creature do so."
    );
    assert_eq!(
        render_creature_rule(&CYCLOPS),
        "This creature attacks each combat if able."
    );
    assert_eq!(
        render_creature_rule(&FLUNKIES),
        "This creature can't attack or block alone."
    );
    assert_eq!(
        render_creature_rule(&ONE_ATTACKER),
        "No more than one creature can attack each combat."
    );
    assert_eq!(
        render_creature_rule(&ONE_BLOCKER),
        "No more than one creature can block each combat."
    );

    assert_eq!(
        render(&LURE_CARD),
        "Enchant creature\nAll creatures able to block enchanted creature do so."
    );

    assert_eq!(
        render_ability(&Ability::spell().target(&CREATURE).effect(&PREY_EFFECT)),
        "Target creature must be blocked this turn if able."
    );

    assert_eq!(
        render(&PROPAGANDA_CARD),
        "Creatures can't attack you unless their controller pays {2} for each creature they \
         control that's attacking you."
    );
}

fn render_creature_rule(rule: &'static RuleChange) -> String {
    let abilities = Box::leak(Box::new([Ability::rule_change(rule)]));
    let face = Box::leak(Box::new([Face::EMPTY
        .types(Types::CREATURE)
        .abilities(abilities)]));
    render(Box::leak(Box::new(one_face("Test Fighter", face))))
}

/// Goad says the creatures it goads, as the Undercity's Arena room does.
#[test]
fn goad_renders_its_creatures() {
    static CREATURE: TargetSpec = TargetSpec::permanent(Filter::Types(Types::CREATURE));
    static GOAD: Effect = crate::effect::build::goad(target());
    assert_eq!(
        render_ability(&Ability::spell().target(&CREATURE).effect(&GOAD)),
        "Goad target creature."
    );
}

#[test]
fn blocking_restrictions_render_the_count_and_the_attacker_filter() {
    static THREE: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::BlockedByAtLeast {
            attackers: Objects::This,
            blockers: 3,
        },
        when: When::AsUsual,
    };
    static FLIERS: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::BlocksOnly {
            blockers: Objects::This,
            attackers: &Filter::Keywords(crate::Keywords::FLYING),
        },
        when: When::AsUsual,
    };
    assert_eq!(
        render_creature_rule(&THREE),
        "This creature can't be blocked except by three or more creatures."
    );
    assert_eq!(
        render_creature_rule(&FLIERS),
        "This creature can block only creatures with flying."
    );
}

/// A subtype's plural read through a text change: Dandân's "When you control no Islands,
/// sacrifice this creature." with "Island" changed to "Plains" (Magical Hack) says "no
/// Plains", since "Plains" is its own plural, and "Swamp" (Mind Bend) says "no Swamps".
#[test]
fn a_changed_land_type_says_its_own_plural() {
    use crate::definition::FaceIx;
    use crate::effect::build::{permanents, sacrifice, yours};
    use crate::words::{TextWord, Words};
    use crate::{Subtype, render::render_face_read};
    static NO_ISLANDS: Condition = Condition::Compare(
        Amount::Count(&permanents(Filter::All(&[
            Filter::Subtype(Subtype::Island),
            yours(),
        ]))),
        Comparison::Equal,
        Amount::Fixed(0),
    );
    static SACRIFICE: Effect = sacrifice(this());
    static DANDAN: CardDef = one_face(
        "Dandân",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[Ability::triggered(&Trigger::state(&NO_ISLANDS)).effect(&SACRIFICE)])],
    );
    let read = |to: Subtype| {
        let change = TextWord::LandType(Subtype::Island)
            .to(TextWord::LandType(to))
            .expect("two basic land types");
        render_face_read(&DANDAN, FaceIx::FRONT, &Words::NONE.changing(change))
    };
    assert_eq!(
        read(Subtype::Plains),
        "When you control no Plains, sacrifice this creature."
    );
    assert_eq!(
        read(Subtype::Swamp),
        "When you control no Swamps, sacrifice this creature."
    );
}

#[test]
fn a_revealed_hand_choice_and_discard_render_as_separate_sentences() {
    use crate::Zone;
    use crate::effect::build::{
        cards_in, choose, discard_cards, hand_of, nonland, reveal, target_player,
    };
    use crate::prompt::{Prompt, Purpose};

    static EFFECT: Effect = sequence(&[
        reveal(hand_of(&target_player())),
        choose(
            you(),
            cards_in(Zone::Hand, &target_player(), nonland()),
            Prompt::new(Purpose::Choose).most(1),
        ),
        discard_cards(those()),
    ]);
    static SPELL: Ability = Ability::spell()
        .target(&TargetSpec::opponent())
        .effect(&EFFECT);
    assert_eq!(
        render_ability(&SPELL),
        "Target opponent reveals their hand. You choose a nonland card from it. That player discards that card."
    );
}

#[test]
fn an_optional_discard_is_rendered_with_its_maximum_and_the_draw_uses_that_many() {
    use crate::effect::build::{discard_up_to, if_you_do, that_many};

    static EFFECT: Effect = sequence(&[
        discard_up_to(you(), 2),
        if_then(
            if_you_do(),
            &Effect::Draw {
                player: you(),
                count: that_many(),
            },
        ),
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&EFFECT)),
        "You may discard up to two cards. If you do, draw that many cards."
    );
}

#[test]
fn attachment_and_combat_triggers_render_as_oracle_sentences() {
    use crate::{Subtype, Subtypes};

    static DRAW: Effect = draw(you(), 1);
    static EQUIPMENT: CardDef = one_face(
        "Test Equipment",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .subtypes(Subtypes::of(&[Subtype::Equipment]))
            .abilities(&[Ability::triggered(&Trigger::of(
                TriggerEvent::Dies,
                Subject::AttachedTo,
            ))
            .effect(&DRAW)])],
    );
    static VEHICLE: CardDef = one_face(
        "Test Vehicle",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .subtypes(Subtypes::of(&[Subtype::Vehicle]))
            .abilities(&[
                Ability::triggered(&Trigger::ATTACKS).effect(&DRAW),
                Ability::triggered(&Trigger::BLOCKS)
                    .effect(&DRAW)
                    .in_paragraph_before(),
            ])],
    );
    static CREATURE: CardDef = one_face(
        "Test Creature",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[Ability::triggered(
                &Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER,
            )
            .effect(&DRAW)])],
    );

    assert_eq!(
        render(&EQUIPMENT),
        "Whenever equipped creature dies, draw a card."
    );
    assert_eq!(
        render(&VEHICLE),
        "Whenever this Vehicle attacks or blocks, draw a card."
    );
    assert_eq!(
        render(&CREATURE),
        "Whenever this creature deals combat damage to a player or planeswalker, draw a card."
    );
}

#[test]
fn a_returned_permanents_controller_renders_as_entered_under_control() {
    use crate::effect::build::add_counters;

    static SHEPHERD: CardDef = one_face(
        "Test Shepherd",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::triggered(&Trigger::ATTACKS)
                .targeting(&[TargetSpec::up_to_one(
                    TargetKind::Permanent,
                    Filter::Not(&Filter::Types(Types::LAND)),
                )
                .other()])
                .effect(&sequence(&[exile(target()), delay_with(1, those())])),
            Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next()).effect(
                &sequence(&[
                    return_to_battlefield(carried_object()),
                    if_then(
                        Condition::Is(those(), Filter::Whose(&Players::You)),
                        &add_counters(this(), CounterKind::PlusOne, 1),
                    ),
                ]),
            ),
        ])],
    );
    assert_eq!(
        render(&SHEPHERD),
        "Whenever this creature attacks, exile up to one other target nonland permanent. \
         At the beginning of the next end step, return that card to the battlefield under its owner's control. \
         If it entered under your control, put a +1/+1 counter on this creature."
    );
}
