//! The generated scenarios of the cards built from library effects: they pass where the hand-written ones do, they are the same each time,
//! and they exercise every ability of their card.

use vellum_engine::card::CardDef;
use vellum_engine::coverage::{self, address};
use vellum_scenario::{Json, Scenario};

use super::plays_alike_in_every_slot_order;
use crate::{CARDS, derive};

#[path = "../../tests/fixtures/optional_payment.rs"]
mod optional_payment;

/// The cards with a Rust body, which get no generated scenarios: none since the port to
/// effect data.
const CUSTOM: &[&str] = &[];

/// The abilities of generated cards that no generated scenario exercises, and why. An entry
/// a generated scenario exercises fails too, so the list stays current.
const UNREACHED: &[(&str, &str)] = &[
    (
        "Agatha's Soul Cauldron: ability 1 (Static)",
        "it lends activated abilities of creature cards exiled with the Cauldron to creatures you \
         control with +1/+1 counters on them, and generated positions exile no creature card with \
         an activated ability; the card's hand-written scenarios exercise it",
    ),
    (
        "Agatha's Soul Cauldron: ability 3 (Triggered)",
        "it is a reflexive triggered ability that fires only when ability 2 resolves and exiles a \
         creature card, and generated scenarios do not resolve ability 2 onto a creature card in \
         a graveyard; the rules library's triggers::REFLEXIVE scenarios exercise it",
    ),
    (
        "Arcane Signet: ability 0 (Mana)",
        "it adds mana of a color in its controller's commander's color identity, and generated \
         scenarios are two-player games without commanders, where that identity is undefined and \
         the ability adds nothing, so no generated position taps it for mana; the \
         `vellum_rules` multiplayer `commander_identity` tests make that mana on Commander tables",
    ),
    (
        "Bloodrock Cyclops: ability 0 (Static)",
        "generated scenarios stop before combat, so they never declare attackers; the rules \
         library's combat::MUST_ATTACK scenarios exercise it",
    ),
    (
        "Bolt Bend: ability 0 (Static)",
        "generated scenarios never put a creature with power 4 or greater on the caster's side, \
         so the cost reduction never applies; the card's hand-written scenarios cast it reduced",
    ),
    (
        "Brisela, Voice of Nightmares: ability 0 (Static)",
        "the combined back face of a meld pair is never a card in a hand or a deck, so the \
         generator has no scenario of it; the card's hand-written scenarios meld it from Gisela \
         and Bruna and try the opponent's casts",
    ),
    (
        "Bruna, the Fading Light: ability 0 (Triggered)",
        "the cast trigger needs an Angel or Human creature card in its caster's graveyard to \
         target, which no generated position puts there; the card's hand-written scenarios do",
    ),
    (
        "Caustic Bronco: ability 1 (Activated)",
        "saddle 3 taps other creatures with total power 3 or more, and the creatures a generated \
         position puts beside the Mount have less; the card's hand-written scenarios saddle it \
         with a 3-power creature, twice, and not with a 2-power one",
    ),
    (
        "Cavern of Souls: ability 2 (Mana)",
        "its mana pays only for a creature spell of the type the land chose as it entered, and a \
         generated position puts the land onto the battlefield having chosen none; the card's \
         hand-written scenarios play it, choose Human and cast a Human with that mana",
    ),
    (
        "City of Traitors: ability 0 (Triggered)",
        "it triggers when its controller plays another land, and generated positions play no \
         land after it is on the battlefield; the card's hand-written scenario exercises it",
    ),
    (
        "Command Tower: ability 0 (Mana)",
        "it adds mana of a color in its controller's commander's color identity, and generated \
         scenarios are two-player games without commanders, where that identity is undefined and \
         the ability adds nothing, so no generated position taps it for mana; the \
         `vellum_rules` multiplayer `commander_identity` tests make that mana on Commander tables",
    ),
    (
        "Devourer of Destiny: ability 0 (Static)",
        "the opening-hand action is taken between the mulligans and the first turn, which generated \
         scenarios begin after; the card's hand-written scenarios exercise it",
    ),
    (
        "Devourer of Destiny: ability 1 (Triggered)",
        "it is the delayed trigger that the opening-hand action creates for the owner's first \
         upkeep, so only a game that reveals the card reaches it; the card's hand-written \
         scenarios exercise it",
    ),
    (
        "Dread Return: casting option 0 (Flashback { cost: ManaCost { generic: 0, symbols: [0, 0, 0, 0, 0, 0], x: 0 }, parts: [Chosen(Sacrifice, Chosen { zone: Battlefield, filter: Types(Types(4)), other: false, measure: Count(3) })] })",
        "the generated graveyard payment for a flashback cost sacrifices permanents only one at a \
         time and its positions hold no three creatures; the card's hand-written scenario \
         flashes it back by sacrificing three",
    ),
    (
        "Dread: ability 1 (Triggered)",
        "it triggers from a graveyard when the card is put there, and generated scenarios of a \
         creature on the battlefield end with it still there; the card's hand-written scenarios \
         discard it, destroy it and exile it before the trigger resolves",
    ),
    (
        "Eldrazi Temple: ability 1 (Mana)",
        "its mana pays only for a colorless Eldrazi spell or an ability of a colorless Eldrazi, \
         and no generated position casts one with it; the card's hand-written scenarios cast \
         Eldrazi Devastator with four Temples and show another spell is never offered",
    ),
    (
        "Emperor of Bones: ability 3 (Triggered)",
        "it fires when ability 2 adapts the creature after the beginning-of-combat trigger has \
         exiled a creature card with it, and generated scenarios exile nothing with the card; \
         its hand-written scenarios exile an opposing creature, adapt and attack with it",
    ),
    (
        "Emrakul, the Aeons Torn: ability 4 (Triggered)",
        "it triggers from a graveyard when the card is put there, and generated scenarios of a \
         creature on the battlefield end with it still there; the card's hand-written scenarios \
         sacrifice it to annihilator and mill it",
    ),
    (
        "Fiery Temper: ability 1 (Replacement)",
        "madness exiles the card as a player discards it from hand, and generated openings cast \
         the card from hand and discard nothing; the card's hand-written scenarios discard it \
         to Thirst for Discovery",
    ),
    (
        "Fiery Temper: casting option 0 (Madness(ManaCost { generic: 0, symbols: [0, 0, 0, 1, 0, 0], x: 0 }))",
        "the madness cast is offered only as the exile trigger of a discard resolves, which no \
         generated opening reaches; the card's hand-written scenarios cast it so",
    ),
    (
        "Gemstone Caverns: ability 0 (Static)",
        "the opening-hand action is taken between the mulligans and the first turn, which generated \
         scenarios begin after; the card's hand-written scenarios exercise it",
    ),
    (
        "Gisela, the Broken Blade: ability 0 (Triggered)",
        "its end step trigger needs a Bruna, the Fading Light its controller owns and controls, \
         which no generated position has; the card's hand-written scenarios meld the pair",
    ),
    (
        "Glacial Chasm: ability 3 (Replacement)",
        "it prevents damage dealt to its controller, and generated positions deal no damage to a \
         player; the card's hand-written scenarios deal damage with Lightning Bolt and Hill Giant",
    ),
    (
        "Glacial Ray: ability 1 (Static)",
        "splice acts as another Arcane spell is cast with the card in hand, and generated \
         openings cast the card itself; the card's hand-written scenarios splice it onto \
         Through the Breach",
    ),
    (
        "Gut, True Soul Zealot: ability 1 (Static)",
        "it is the choose a Background commander keyword, which works in no zone of a game with no \
         commanders, so no scenario of any kind exercises it",
    ),
    (
        "Hardened Scales: ability 0 (Replacement)",
        "it replaces +1/+1 counters put on a creature, and no prop or generated position puts \
         any; the rules library's scenarios for the card put them with The Wandering Emperor and \
         Adaptive Shimmerer",
    ),
    (
        "Kaito, Bane of Nightmares: ability 0 (Activated)",
        "it is ninjutsu, which needs an unblocked attacker once blockers are declared, and \
         generated scenarios stop before combat; the card's hand-written scenarios activate it",
    ),
    (
        "Forth Eorlingas!: ability 1 (Triggered)",
        "generated cast scenarios do not play combat after the spell resolves; the card's \
         hand-written scenarios exercise the delayed combat damage trigger",
    ),
    (
        "Leyline of Abundance: ability 0 (Static)",
        "the opening-hand action is taken between the mulligans and the first turn, which generated \
         scenarios begin after; the card's hand-written scenarios exercise it",
    ),
    (
        "Leyline of Abundance: ability 1 (ManaChange)",
        "its extra mana requires tapping a creature for mana, and the generated positions pay \
         with basic lands; a hand-written scenario uses Gold Myr to pay for the Leyline's ability",
    ),
    (
        "Leyline of the Void: ability 0 (Static)",
        "the opening-hand action is taken between the mulligans and the first turn, which generated \
         scenarios begin after; the card's hand-written scenarios exercise it",
    ),
    (
        "Living End: ability 2 (Triggered)",
        "it is the suspend trigger that casts the card when its last time counter comes off, and \
         the generator has no witness that suspends a card and waits through its upkeeps; the \
         card's hand-written scenarios and the rules library's suspend tests exercise it",
    ),
    (
        "Living End: ability 3 (Spell)",
        "a card with no mana cost cannot be cast from hand, so the spell resolves only after \
         suspend casts it for free, which no generated scenario reaches; the card's hand-written \
         scenarios exercise it",
    ),
    (
        "Magda, Brazen Outlaw: ability 2 (Activated)",
        "its cost sacrifices five Treasures, and a generated position has no Treasure tokens to \
         sacrifice; the card's hand-written scenarios sacrifice five and find an artifact",
    ),
    (
        "Magda, the Hoardmaster: ability 1 (Activated)",
        "it costs three sacrificed Treasures at sorcery speed, and generated positions give the \
         card no Treasures; its hand-written scenarios make Treasures with crimes and activate it",
    ),
    (
        "Marionette Apprentice: ability 1 (Triggered)",
        "it triggers when another creature or artifact its controller controls dies, and the \
         generated scenarios destroy only the card itself, never the Servo its fabricate makes; \
         the rules library's keywords::fabricate scenarios exercise it",
    ),
    (
        "Mox Opal: ability 0 (Mana)",
        "its mana ability may be activated only while its controller controls three or more \
         artifacts, and a generated position gives the Mox at most one artifact beside it; the \
         card's hand-written scenarios give it three artifacts and two",
    ),
    (
        "Outland Liberator: ability 1 (Static)",
        "daybound transforms the creature only when it becomes night, and generated scenarios \
         neither start at day or night nor play a whole turn to its end, so it never becomes \
         night; the card's hand-written scenarios and the rules library's turn::DAY_BECOMES_NIGHT \
         pass a turn with no spells and exercise it",
    ),
    (
        "Frenzied Trapbreaker: ability 2 (Static)",
        "nightbound transforms the creature only when it becomes day, which needs night and then \
         two spells cast in one turn, and generated scenarios set neither; the card's \
         hand-written scenarios cast two spells at night and exercise it",
    ),
    (
        "Myr Retriever: ability 0 (Triggered)",
        "its death trigger needs another artifact in its controller's graveyard, which the \
         generated death scenario does not provide; the card's hand-written scenario does",
    ),
    (
        "Narcomoeba: ability 0 (Triggered)",
        "it triggers only when it is put into its owner's graveyard from the library, which no \
         generated position does; the card's hand-written scenarios reveal it with Balustrade \
         Spy",
    ),
    (
        "Lure: ability 1 (Static)",
        "generated scenarios stop before combat, so they never declare blockers; the rules \
         library's combat::MUST_BLOCK scenarios exercise it",
    ),
    (
        "Lurrus of the Dream-Den: ability 0 (Static)",
        "the companion ability works only for a card revealed before the game, and generated \
         positions reveal none; the card's hand-written scenarios reveal it and take the {3} \
         special action",
    ),
    (
        "Lurrus of the Dream-Den: ability 1 (Static)",
        "no generated position puts a permanent card with mana value 2 or less into the \
         graveyard of Lurrus's controller; the card's hand-written scenarios cast one from there",
    ),
    (
        "Mogg Flunkies: ability 0 (Static)",
        "generated scenarios stop before combat, so they never declare attackers or blockers; \
         the card's hand-written scenarios exercise both",
    ),
    (
        "Murktide Regent: ability 1 (Triggered)",
        "it triggers when an instant or sorcery card leaves its controller's graveyard while it is \
         on the battlefield, and no generated position moves such a card then; the card's \
         hand-written scenarios shuffle a graveyard into a library under it",
    ),
    (
        "Nethergoyf: ability 1 (Static)",
        "it is the escape ability, which only marks that the card may be cast from a graveyard, \
         and the generated scenarios cast it from the hand; the card's hand-written scenarios \
         escape it",
    ),
    (
        "Nethergoyf: casting option 0 (Escape { cost: ManaCost { generic: 2, symbols: [0, 0, 1, 0, 0, 0], x: 0 }, parts: [Chosen(Exile, Chosen { zone: Graveyard, filter: Any, other: true, measure: CardTypes(4) })] })",
        "no generated position puts Nethergoyf in a graveyard with four other card types; the \
         card's hand-written scenarios escape it with four and with five",
    ),
    (
        "Palace Jailer: ability 2 (Triggered)",
        "it is the delayed ability that returns the exiled creature when an opponent becomes the \
         monarch, and generated scenarios never have an opponent take the monarch after the \
         exile; the card's hand-written scenarios exercise it",
    ),
    (
        "Panglacial Wurm: ability 0 (Static)",
        "the generator does not start the card in a library and play a search; the card's \
         hand-written scenarios cast it during the search",
    ),
    (
        "Silkweaver Elite: ability 0 (Triggered)",
        "its revolt trigger needs a permanent its controller controlled to have left the \
         battlefield earlier in the turn, which no generated position does before casting it; the \
         rules library's zones::REVOLT scenarios exercise it",
    ),
    (
        "Simian Spirit Guide: ability 0 (Mana)",
        "it works only in its owner's hand, and generated positions pay for no spell with a card \
         in hand; the card's hand-written scenario exercises it",
    ),
    (
        "Through the Breach: ability 1 (Static)",
        "splice acts as another Arcane spell is cast with the card in hand, and generated \
         openings cast the card itself; the card's hand-written scenarios splice it onto \
         Glacial Ray",
    ),
    (
        "Urza's Saga: ability 1 (Triggered)",
        "it is the chapter II trigger, which needs a lore counter placed after the Saga has \
         entered, and generated positions stop in the turn the Saga enters; the card's \
         hand-written scenarios play every chapter",
    ),
    (
        "Urza's Saga: ability 2 (Triggered)",
        "it is the chapter III trigger, which needs two lore counters placed after the Saga \
         has entered, and generated positions stop in the turn the Saga enters; the card's \
         hand-written scenarios play every chapter",
    ),
    (
        "Skullclamp: ability 1 (Triggered)",
        "generated positions do not attach the Equipment before its creature dies; the card's \
         hand-written scenario equips a creature and checks the two cards drawn when it dies",
    ),
    (
        "Skyknight Squire: ability 1 (Static)",
        "it turns on at three +1/+1 counters, and a generated scenario adds one counter at most, \
         since a witness adds permanents beside the card and never counters on it; the card's \
         hand-written scenario starts it with two and enters a creature",
    ),
    (
        "Smuggler's Copter: ability 0 (Triggered)",
        "generated attack scenarios do not crew the Vehicle before declaring attackers; the \
         card's hand-written scenario crews it, attacks, and checks the draw and discard",
    ),
    (
        "Smuggler's Copter: ability 1 (Triggered)",
        "generated combat scenarios do not crew the Vehicle before declaring blockers; the \
         card's hand-written scenario crews it, blocks, and checks the draw and discard",
    ),
    (
        "Student of Warfare: ability 1 (Static)",
        "its level 2-6 symbol needs two level counters, and a generated scenario levels up \
         once, since a witness adds permanents beside the card and never counters on it; the \
         card's hand-written scenarios start it with level counters and level it up twice",
    ),
    (
        "Student of Warfare: ability 2 (Static)",
        "its level 7+ symbol needs seven level counters, which no generated scenario puts on \
         it, as for its level 2-6 symbol",
    ),
    (
        "Warmaker Gunship: ability 2 (Static)",
        "its 6+ station symbol needs six charge counters, and a generated scenario stations it \
         once with a creature of less power, since a witness adds permanents beside the card \
         and never counters on it; the card's hand-written scenarios station it twice with \
         3-power creatures and start one with six counters",
    ),
    (
        "Taunting Elf: ability 0 (Static)",
        "generated scenarios stop before combat, so they never declare blockers; the card's \
         hand-written scenario exercises it",
    ),
    (
        "Tamiyo, Inquisitive Student: ability 1 (Triggered)",
        "it triggers on the third card its controller draws in a turn, and generated scenarios \
         draw at most two cards in one turn; the card's hand-written scenario exercises it",
    ),
    (
        "Tamiyo, Seasoned Scholar: ability 3 (Triggered)",
        "it is the delayed trigger that ability 0 grants, which fires when a creature attacks its \
         controller; generated scenarios do not run a combat after a loyalty activation, and \
         the card's hand-written scenario exercises it",
    ),
    (
        "Terminus: ability 1 (Triggered)",
        "miracle's ability triggers as its own card is revealed while it is drawn, which no recipe \
         of another object reaches; the card's hand-written scenario draws it first in a turn and \
         casts it",
    ),
    (
        "Terminus: casting option 0 (Miracle(ManaCost { generic: 0, symbols: [1, 0, 0, 0, 0, 0], x: 0 }))",
        "priority never offers the miracle cost, only miracle's triggered ability does, and no \
         generated scenario draws the card as the first of a turn; the card's hand-written \
         scenario casts it for {W}",
    ),
];

/// `check` of each card's generated scenarios, the cards shared among threads: the failures,
/// in the order of the cards.
fn each_card(
    check: impl Fn(&'static CardDef, &'static [Scenario]) -> Vec<String> + Sync,
) -> Vec<String> {
    let cards = derive::all();
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let chunk = cards.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = cards
            .chunks(chunk)
            .map(|chunk| {
                let check = &check;
                scope.spawn(move || {
                    chunk
                        .iter()
                        .flat_map(|&(name, scenarios)| check(card(name), scenarios))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a check panicked"))
            .collect()
    })
}

fn card(name: &str) -> &'static CardDef {
    CARDS
        .get(name)
        .unwrap_or_else(|| panic!("{name} is not a card"))
}

#[test]
fn the_cards_with_a_rust_body_are_listed() {
    assert_eq!(derive::custom(), CUSTOM);
}

/// Every card but those with a Rust body has generated scenarios, and each passes in the
/// strict runner under each numbering of the slots, as a hand-written one must.
#[test]
fn generated_scenarios_pass_in_every_slot_order() {
    let generated: Vec<&str> = derive::all().iter().map(|&(name, _)| name).collect();
    let expected: Vec<&str> = CARDS
        .cards()
        .iter()
        .map(|def| def.name)
        .filter(|name| !CUSTOM.contains(name))
        .collect();
    assert_eq!(generated, expected);
    let failures = each_card(|def, scenarios| {
        let mut failures: Vec<String> = scenarios
            .iter()
            .filter_map(|s| plays_alike_in_every_slot_order(def.name, s))
            .collect();
        // The combined back face of a meld pair is never a card in a hand or deck, so the
        // generator has no position to start it from.
        if scenarios.is_empty() && def.shape != vellum_card::definition::Shape::Melded {
            failures.push(format!("{} has no generated scenario", def.name));
        }
        failures
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Generation reads the definition and nothing else: generated again, a card's scenarios
/// are the same.
#[test]
fn generating_twice_gives_the_same_scenarios() {
    let json = |scenarios: &[Scenario]| {
        let scenarios: Vec<Json<Scenario>> = scenarios.iter().map(Json).collect();
        serde_json::to_string(&scenarios).expect("serializes")
    };
    let failures = each_card(|def, scenarios| {
        let again = derive::for_card(def).scenarios;
        if json(&again) == json(scenarios) {
            Vec::new()
        } else {
            vec![format!(
                "{} generates other scenarios the second time",
                def.name
            )]
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Start each permission with an ordinary game action. A successful cast must have used
/// it: Snapcaster's spell is exiled on resolution and the Spellbinder's opponent adds a
/// second copy of the creature to the battlefield.
#[test]
fn generated_openings_use_permissions_from_graveyard_and_exile() {
    use crate::{names, props};
    use vellum_engine::Zone;
    use vellum_scenario::{P0, P1};
    use vellum_scenario_types::{ME, THEM};

    let cases = [
        (
            names::SNAPCASTER_MAGE,
            P0,
            props::SORCERY.card,
            ME.has(Zone::Exile, props::SORCERY.card, 1),
        ),
        (
            names::ELITE_SPELLBINDER,
            P1,
            props::VANILLA.card,
            THEM.controls(props::VANILLA.card, 2),
        ),
    ];
    for (source, caster, spell, assertion) in cases {
        let generated = derive::for_card(card(source));
        let used = generated.scenarios.iter().any(|scenario| {
            if !scenario.actions.iter().any(|action| matches!(
                action, vellum_scenario::Action::Cast { player, card, .. } if *player == caster && *card == spell
            )) {
                return false;
            }
            let mut actions = scenario.actions.to_vec();
            actions.push(assertion);
            vellum_scenario::run(&CARDS, &scenario.actions(Vec::leak(actions))).is_ok()
        });
        assert!(
            used,
            "{source} never generated a successful cast with the permission"
        );
    }
}

#[test]
fn generated_scenarios_pay_for_a_targeted_reflexive_ability() {
    use optional_payment::PAYER;
    use vellum_engine::{CardTable, DecisionKind};
    use vellum_scenario::{Action, P0, Pick};

    static TEST_CARDS: &[&CardDef] = &[&PAYER];
    let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, TEST_CARDS)));
    let generated = derive::for_card_with(cards, &PAYER);
    assert!(generated.failures.is_empty(), "{:?}", generated.failures);
    let mut paid = false;
    let mut declined = false;
    let mut could_not_pay = false;
    for scenario in &generated.scenarios {
        let payment = scenario.actions.iter().position(|action| {
            matches!(
                action,
                Action::Answer {
                    kind: DecisionKind::YesNo,
                    ..
                }
            )
        });
        if scenario.setup.players[P0.index()].counters.is_empty() {
            assert!(payment.is_none(), "{}", scenario.name);
            could_not_pay |= scenario.actions.iter().any(|action| {
                matches!(
                    action,
                    Action::Answer {
                        kind: DecisionKind::Attacker,
                        pick: Pick::Card { .. },
                        ..
                    }
                )
            });
            continue;
        }
        let Some(payment) = payment else { continue };
        coverage::start();
        vellum_scenario::run(cards, scenario).unwrap();
        let hits = coverage::take();
        let reached_reflexive = hits.contains(&address(&PAYER.front().abilities[1]));
        match scenario.actions[payment] {
            Action::Answer {
                pick: Pick::Yes, ..
            } => {
                assert!(reached_reflexive, "{}", scenario.name);
                paid |= scenario.actions[payment + 1..].iter().any(|action| {
                    matches!(
                        action,
                        Action::Answer {
                            kind: DecisionKind::Target,
                            ..
                        }
                    )
                });
            }
            Action::Answer { pick: Pick::No, .. } => {
                assert!(!reached_reflexive, "{}", scenario.name);
                declined = true;
            }
            _ => unreachable!("a payment is answered with yes or no"),
        }
    }
    assert!(
        paid && declined && could_not_pay,
        "paid: {paid}, declined: {declined}, could not pay: {could_not_pay}"
    );
}

#[test]
fn generated_scenarios_resolve_delays_created_by_spells_and_activations() {
    use vellum_card::prelude::*;
    use vellum_engine::{CardTable, Zone};
    use vellum_scenario::{Action, Pick, prelude::ME};

    static SPELL: CardDef = Face::EMPTY
        .named("Test Spell with a Delayed Draw")
        .types(Types::SORCERY)
        .cost(mana("{U}"))
        .abilities(&[
            Ability::spell().effect(&may(you(), &delay(1))),
            Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You).next())
                .effect(&draw(you(), 1)),
        ])
        .card();
    static ARTIFACT: CardDef = Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .named("Test Artifact with a Delayed Draw")
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::activated(tap_and_sacrifice()).effect(&may(you(), &delay(1))),
            Ability::triggered(&Trigger::next_turn_step(TurnStep::Upkeep)).effect(&draw(you(), 1)),
        ])
        .card();
    static TEST_CARDS: &[&CardDef] = &[&SPELL, &ARTIFACT];
    let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, TEST_CARDS)));
    for (def, upkeep) in [(&SPELL, 5), (&ARTIFACT, 4)] {
        let generated = derive::for_card_with(cards, def);
        assert!(generated.failures.is_empty(), "{:?}", generated.failures);
        let mut accepted = false;
        let mut declined = false;
        for scenario in generated.scenarios {
            let Some(pick) = scenario.actions.iter().find_map(|action| match action {
                Action::Answer {
                    pick: pick @ (Pick::Yes | Pick::No),
                    ..
                } => Some(pick),
                _ => None,
            }) else {
                continue;
            };
            let mut actions = scenario.actions.to_vec();
            let paid = matches!(pick, Pick::Yes);
            let casts = actions
                .iter()
                .filter(|a| matches!(a, Action::Cast { .. }))
                .count();
            let hand = scenario.setup.players[0].hand.len() - casts + usize::from(paid);
            actions.push(ME.has_cards(Zone::Hand, u8::try_from(hand).unwrap()));
            let trace =
                vellum_scenario::trace(cards, &scenario.actions(Vec::leak(actions))).unwrap();
            let end = trace.last().unwrap();
            if paid {
                assert_eq!(
                    (end.turn, end.step),
                    (upkeep, TurnStep::Upkeep),
                    "{}",
                    scenario.name
                );
                accepted = true;
            } else {
                assert_eq!(
                    (end.turn, end.step),
                    (scenario.setup.turn, scenario.setup.step),
                    "{}",
                    scenario.name
                );
                declined = true;
            }
        }
        assert!(accepted && declined, "{}", def.name);
    }
}

#[test]
fn a_next_turn_delay_waits_through_an_additional_upkeep_this_turn() {
    use vellum_card::prelude::*;
    use vellum_engine::CardTable;
    use vellum_scenario::prelude::{ME, P0, Resolve, advance_to};

    const NAME: &str = "Test Additional Upkeep with a Next-Turn Delay";
    static SPELL: CardDef = Face::EMPTY
        .named(NAME)
        .types(Types::INSTANT)
        .cost(mana("{U}"))
        .abilities(&[
            Ability::spell().effect(&sequence(&[
                Effect::AdditionalStep(TurnStep::Upkeep),
                delay(1),
            ])),
            Ability::triggered(&Trigger::next_turn_step(TurnStep::Upkeep))
                .effect(&gain_life(you(), 1)),
        ])
        .card();
    const SCENARIO: Scenario =
        Scenario::new("The next turn's upkeep follows an extra upkeep this turn")
            .at(3, P0, TurnStep::Upkeep)
            .battlefield(P0, &[crate::names::ISLAND])
            .hand(P0, &[NAME])
            .actions(&[
                ME.casts(NAME),
                Resolve,
                advance_to(3, TurnStep::Draw),
                ME.life(20),
                advance_to(4, TurnStep::Upkeep),
                Resolve,
                ME.life(21),
            ]);
    static TEST_CARDS: &[&CardDef] = &[&SPELL];
    let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, TEST_CARDS)));
    vellum_scenario::run(cards, &SCENARIO).unwrap();
}

#[test]
fn generated_casts_return_each_named_payment_candidate() {
    use vellum_card::prelude::*;
    use vellum_engine::{CardTable, DecisionKind};
    use vellum_scenario::{Action, P0, Pick, Slots, prelude::ME};

    static SPELL: CardDef = Face::EMPTY
        .named("Test Return-Cost Counterspell")
        .types(Types::INSTANT)
        .cost(mana("{1}{U}"))
        .abilities(&[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))])
        .casting(&[CastingOption::Alternative {
            condition: None,
            cost: ManaCost::NONE,
            parts: &[CostPart::return_to_hand(Filter::Subtype(Subtype::Island))],
        }])
        .card();

    static TEST_CARDS: &[&CardDef] = &[&SPELL];
    let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, TEST_CARDS)));
    let generated = derive::for_card_with(cards, &SPELL);
    assert!(generated.failures.is_empty(), "{:?}", generated.failures);

    let mut returned = std::collections::BTreeSet::new();
    for scenario in generated.scenarios {
        let Some(card) = scenario.actions.iter().find_map(|action| match *action {
            Action::Answer {
                player: P0,
                kind: DecisionKind::ChooseObject,
                pick: Pick::Card { card },
            } => Some(card),
            _ => None,
        }) else {
            continue;
        };
        let mut actions = scenario.actions.to_vec();
        actions.push(ME.has(Zone::Hand, card, 1));
        let remaining = scenario.setup.players[0]
            .permanents
            .iter()
            .filter(|permanent| permanent.card == card)
            .count()
            - 1;
        actions.push(ME.controls(card, u8::try_from(remaining).unwrap()));
        let scenario = scenario.actions(Vec::leak(actions));
        let dealt = vellum_scenario::trace_with(cards, &scenario, Slots::Dealt).unwrap();
        for slots in Slots::ALL {
            let trace = vellum_scenario::trace_with(cards, &scenario, slots).unwrap();
            assert_eq!(
                format!("{trace:?}"),
                format!("{dealt:?}"),
                "{}",
                scenario.name
            );
        }
        returned.insert(card);
    }
    assert!(
        returned.len() >= 2,
        "generated return payments: {returned:?}"
    );
}

/// The abilities and casting options of `def`'s faces, each named for a report, with the
/// address coverage records it by.
fn parts_of(def: &'static CardDef) -> Vec<(String, usize)> {
    let mut parts = Vec::new();
    for (f, face) in def.faces.iter().enumerate() {
        let name = if f == 0 { def.name } else { face.name };
        for (i, a) in face.abilities.iter().enumerate() {
            parts.push((format!("{name}: ability {i} ({:?})", a.kind()), address(a)));
        }
        for (i, option) in face.casting.iter().enumerate() {
            let what = format!("{name}: casting option {i} ({option:?})");
            parts.push((what, address(option)));
        }
    }
    parts
}

/// Each ability and casting option of a generated card is exercised by one of its own
/// generated scenarios (architecture §17.3), but those [`UNREACHED`] lists.
#[test]
fn every_ability_of_a_generated_card_is_exercised_by_its_generated_scenarios() {
    let failures = each_card(|def, scenarios| {
        // A dungeon's generated scenarios venture into it once, from a card that ventures, so
        // they reach only its first room. Its hand-written scenarios play the other rooms.
        if def
            .front()
            .types
            .contains(vellum_engine::card::Types::DUNGEON)
        {
            return Vec::new();
        }
        coverage::start();
        for scenario in scenarios {
            // `generated_scenarios_pass_in_every_slot_order` reports failures.
            let _ = vellum_scenario::run(&CARDS, scenario);
        }
        let hits = coverage::take();
        let mut failures = Vec::new();
        for (what, address) in parts_of(def) {
            let listed = UNREACHED.iter().any(|&(u, _)| u == what);
            match (hits.contains(&address), listed) {
                (false, false) => failures.push(format!("no generated scenario exercises {what}")),
                (true, true) => {
                    failures.push(format!("a generated scenario exercises {what}: unlist it"));
                }
                _ => {}
            }
        }
        failures
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
