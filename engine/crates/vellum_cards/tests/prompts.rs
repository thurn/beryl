//! What every decision says of its prompt ([`vellum_engine::card::Prompt`]), as the cards'
//! scenarios reach it: a consumer folds a run of picks into one prompt from the record alone,
//! so the record must keep to the rules its shape and part set.

use vellum_cards::props::Prop;
use vellum_cards::{CARDS, names};
use vellum_engine::card::{Part, Place, Purpose, Shape};
use vellum_engine::layout::Queue;
use vellum_engine::state::Pending;
use vellum_engine::{
    Bitboard, Candidates, CardTable, Decision, DecisionKind, GameTable, Layout, Opt, Scratch, Seat,
    State, Zone, ZoneKey, view,
};
#[path = "fixtures/optional_payment.rs"]
mod optional_payment;

use vellum_scenario::prelude::{ME, P0, P1, Resolve, THEM, TurnStep, advance_to, stack};
use vellum_scenario::{Action, DecisionVisitor, Pick, Scenario, visit_with_layout};

#[test]
fn generated_evoke_scenarios_answer_the_enters_trigger_in_both_orders() {
    let card = CARDS.get(names::SUBTLETY).expect("Subtlety is implemented");
    let generated = vellum_cards::derive::for_card(card);
    assert!(generated.failures.is_empty(), "{:?}", generated.failures);

    for ability in [0, 1] {
        assert!(
            generated.scenarios.iter().any(|scenario| {
                let ordered = scenario.actions.iter().position(|action| {
                    matches!(
                        action,
                        Action::Answer {
                            pick: Pick::Trigger { card: names::SUBTLETY, ability: chosen },
                            ..
                        } if *chosen == ability
                    )
                });
                let Some(ordered) = ordered else {
                    return false;
                };
                if !scenario.actions[ordered + 1..].iter().any(|action| {
                    matches!(
                        action,
                        Action::Answer {
                            kind: DecisionKind::YesNo,
                            ..
                        }
                    )
                }) {
                    return false;
                }
                let mut actions = scenario.actions.to_vec();
                actions.push(ME.has(Zone::Graveyard, names::SUBTLETY, 1));
                actions.push(ME.has(Zone::Exile, Prop::UntargetedSpell, 1));
                actions.push(ME.library_top(&[Prop::Vanilla]));
                vellum_scenario::run(&CARDS, &scenario.actions(Vec::leak(actions))).is_ok()
            }),
            "no evoked Subtlety scenario with ability {ability} stacked first"
        );
    }
}

/// Every decision the scenarios reach, with the state it is asked in. For a question a
/// resolving spell or ability asks, the state includes the effects resolved so far.
fn decisions(scenarios: &[Scenario], mut each: impl FnMut(&str, &State, &Decision)) {
    for scenario in scenarios {
        vellum_scenario::visit(&CARDS, scenario, |t, s, d| {
            each(scenario.name, view(s, t, &mut Scratch::new()), d);
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The objects a decision's candidates name, for picks among objects.
fn offered<L: Layout>(d: &Decision<L>) -> Bitboard<L::Slot> {
    match &d.candidates {
        Candidates::Objects(cards) => *cards,
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => d
            .candidates
            .options()
            .filter_map(|o| match o {
                Opt::Object(slot) => Some(slot),
                _ => None,
            })
            .collect(),
    }
}

#[test]
fn every_decision_says_a_prompt_its_shape_and_part_allow() {
    for &(card, scenarios) in vellum_cards::scenarios() {
        for scenario in scenarios {
            let mut check = CheckPrompt {
                card,
                scenario: scenario.name,
                ..CheckPrompt::default()
            };
            visit_with_layout(&CARDS, scenario, &mut check).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}

#[derive(Default)]
struct CheckPrompt<'a> {
    card: &'a str,
    scenario: &'a str,
    prev_yes_no: bool,
    previous_hand: Option<(Seat, u32)>,
    prev_resolving: bool,
}

impl DecisionVisitor for CheckPrompt<'_> {
    fn decision<L: Layout>(&mut self, table: &GameTable, state: &State<L>, d: &Decision<L>) {
        let Self {
            card,
            scenario,
            prev_yes_no,
            previous_hand,
            prev_resolving,
        } = self;
        let at = format!("{card} / {scenario}: {d:?}");
        let (shape, part) = (d.prompt.shape(), d.prompt.part);
        let mut scratch = Scratch::new();
        let visible = view(state, table, &mut scratch);
        let hand_count = visible.zone(ZoneKey::Of(d.player, Zone::Hand)).count();
        // A card drawn after a yes/no can itself be chosen: discarded, or one of Sylvan
        // Library's "two cards in your hand drawn this turn". The choice must wait until that
        // card is in the hand, so the questions cannot be folded into one.
        let drew_before_choice =
            previous_hand.is_some_and(|(player, count)| player == d.player && hand_count > count);
        // UI Conventions, exception 3 ("No question before a choice"): a standalone yes/no
        // ("may") must not be followed directly by a choice that the same ability makes
        // (`Search` is excluded here because declining to search skips the shuffle).
        // A trigger's targets are announced after the ability that asked for payment
        // finishes resolving, and a spell that a resolving ability casts because its owner said yes
        // (madness) has its targets chosen as it is cast. The target belongs to the new stack entry.
        let announces_trigger = (*prev_resolving
            && d.prompt.purpose == Purpose::Target
            && matches!(state.pending(), Pending::Casting(c) if c.triggered()))
            || (d.prompt.purpose == Purpose::Target
                && matches!(state.pending(), Pending::Resolving(_)));
        if *prev_yes_no
            && !announces_trigger
            && d.prompt.purpose != Purpose::Mulligan
            && d.prompt.purpose != Purpose::Search
            && !drew_before_choice
            && !matches!(d.kind, DecisionKind::Priority | DecisionKind::YesNo)
        {
            panic!("yes/no question followed directly by a choice: {at}");
        }
        *prev_yes_no = d.kind == DecisionKind::YesNo && shape == Shape::YesNo;
        *previous_hand = (*prev_yes_no).then_some((d.player, hand_count));
        *prev_resolving = matches!(state.pending(), Pending::Resolving(_));
        // Each part belongs to the shapes whose runs have it.
        let fits = match part {
            Part::Pick => !matches!(shape, Shape::Split),
            Part::Whether | Part::Instead | Part::Count => shape == Shape::Pick,
            Part::First | Part::Second => shape == Shape::Split,
            Part::Aim => shape == Shape::Declare,
            Part::Plan => shape == Shape::Pay,
            Part::CostedMode => shape == Shape::Mode,
        };
        assert!(fits, "{part:?} is no part of {shape:?}: {at}");
        // A yes or no is a prompt of that shape, or opens a pick's run.
        if d.kind == DecisionKind::YesNo {
            assert!(
                shape == Shape::YesNo || matches!(part, Part::Whether | Part::Instead),
                "{at}"
            );
        }
        // The object set is what the shape and part say it is, and nothing elsewhere.
        match (shape, part) {
            (_, Part::Whether | Part::Instead | Part::Aim) => {
                assert!(!d.about.is_empty(), "nothing to pick among or aim: {at}");
            }
            (Shape::YesNo | Shape::Mode, _) => {}
            (Shape::Pick, Part::Pick) if d.prompt.purpose == Purpose::EnterAsCopy => {
                // The entering object supplies the prompt's name. Only other objects can be copied.
                assert_eq!(d.about.count(), 1, "missing entering object: {at}");
                assert!(
                    (offered(d) & d.about).is_empty(),
                    "source is a candidate: {at}"
                );
            }
            // The pick after a `Whether` keeps the set its candidates stand for.
            _ => assert!(
                (offered(d) & !d.about).is_empty() || d.about.is_empty(),
                "{at}"
            ),
        }
        // A split names where its first cards go.
        if shape == Shape::Split {
            assert_ne!(d.prompt.places[0], Place::None, "{at}");
        }
    }
}

#[test]
fn payment_precedes_the_target_of_a_new_reflexive_ability() {
    use optional_payment::{PAYER, PAYER_NAME};
    use vellum_card::CounterKind;
    use vellum_scenario::Counters;

    const SCENARIO: Scenario =
        Scenario::new("Pay energy, then choose the reflexive ability's target")
            .at(1, P0, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[PAYER_NAME])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .player_counters(
                P0,
                &[Counters {
                    kind: CounterKind::Energy,
                    count: 3,
                }],
            )
            .actions(&[
                ME.attacks_with(PAYER_NAME),
                Resolve,
                ME.yes(),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.player_counters(CounterKind::Energy, 0),
                THEM.counters(Prop::Vanilla, CounterKind::PlusOne, 1),
            ]);
    check_fixture(&PAYER, &SCENARIO);
}

#[test]
#[should_panic(expected = "yes/no question followed directly by a choice")]
fn a_foldable_choice_in_the_same_resolution_is_rejected() {
    use vellum_card::prelude::*;
    const CHOOSER_NAME: &str = "Test Optional Choice";
    static CHOOSER: CardDef = Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .named(CHOOSER_NAME)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::activated(Cost::NONE).effect(&may(
            you(),
            &sequence(&[
                choose(
                    you(),
                    permanents(Filter::Types(Types::CREATURE)),
                    Prompt::new(Purpose::Choose).most(1),
                ),
                Effect::Tap(those()),
            ]),
        ))])
        .card();

    const SCENARIO: Scenario =
        Scenario::new("A standalone may asks who to tap in the same resolution")
            .battlefield(P0, &[CHOOSER_NAME, Prop::Vanilla, Prop::Flier])
            .actions(&[
                Action::activate(P0, CHOOSER_NAME, 0),
                Resolve,
                ME.yes(),
                ME.picks(Prop::Vanilla),
            ]);
    check_fixture(&CHOOSER, &SCENARIO);
}

fn check_fixture(def: &'static vellum_card::CardDef, scenario: &Scenario) {
    let cards = Box::leak(Box::new(CardTable::overriding(
        &CARDS,
        Vec::leak(vec![def]),
    )));
    let mut check = CheckPrompt {
        card: def.name,
        scenario: scenario.name,
        ..CheckPrompt::default()
    };
    visit_with_layout(cards, scenario, &mut check).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_discard_run_counts_down_and_its_alternative_names_the_basic_lands() {
    let mut instead = false;
    let mut left = Vec::new();
    decisions(&[THIRST], |_, s, d| {
        if d.prompt.purpose != Purpose::Discard {
            return;
        }
        if d.prompt.part == Part::Instead {
            // Two cards, unless one of these: every one a card in the player's hand.
            assert_eq!(d.prompt.most, 2);
            assert!((d.about & !s.zone(ZoneKey::Of(d.player, Zone::Hand))).is_empty());
            instead = true;
        } else {
            left.push(d.prompt.most);
        }
    });
    assert!(instead, "no scenario offers the basic land");
    assert!(left.contains(&2), "no scenario discards two: {left:?}");
    assert!(left.iter().all(|&most| (1..=2).contains(&most)), "{left:?}");
}

#[test]
fn a_look_keeps_its_cards_from_the_yes_or_no_through_the_pick() {
    let mut picked = false;
    for scenario in [TRAINER, SPELLBINDER] {
        let mut whether = None;
        decisions(&[scenario], |_, s, d| {
            if d.prompt.purpose != Purpose::Look {
                return;
            }
            // The cards lie together in one player's library or hand: where any one of them
            // is, the rest are.
            let mut about = vellum_engine::Slot::all().filter(|&slot| (d.about).contains(slot));
            let first = s.object(about.next().expect("cards to look at"));
            assert!(matches!(first.zone(), Zone::Library | Zone::Hand));
            assert!(
                (d.about
                    & !s.zone(ZoneKey::Of(
                        first
                            .owner()
                            .expect("a card in a hand or library of its own"),
                        first.zone()
                    )))
                .is_empty()
            );
            if d.prompt.part == Part::Whether {
                whether = Some(d.about);
            } else {
                assert_eq!(Some(d.about), whether, "the pick's set is the question's");
                assert!((offered(d) & !d.about).is_empty());
                picked = true;
            }
        });
    }
    assert!(picked, "no look reached its pick");
}

const THIRST: Scenario =
    Scenario::new("Thirst for Discovery: discarding two cards with a basic land in hand")
        .battlefield(P0, &[names::ISLAND; 3])
        .hand(P0, &[names::THIRST_FOR_DISCOVERY])
        .library(
            P0,
            &[
                names::PLAINS,
                Prop::Artifact,
                names::COUNTERSPELL,
                names::ISLAND,
            ],
        )
        .actions(&[
            ME.casts(names::THIRST_FOR_DISCOVERY),
            Resolve,
            ME.no(),
            ME.picks(Prop::Artifact),
            ME.picks(names::PLAINS),
            ME.has(Zone::Graveyard, Prop::Artifact, 1),
            ME.has(Zone::Graveyard, names::PLAINS, 1),
            ME.has(Zone::Hand, names::COUNTERSPELL, 1),
        ]);

const TRAINER: Scenario = Scenario::new("Thundertrap Trainer takes a spell")
    .hand(P0, &[names::THUNDERTRAP_TRAINER])
    .battlefield(P0, &[names::ISLAND; 2])
    .library(
        P0,
        &[
            names::PLAINS,
            Prop::Instant,
            Prop::Flier,
            names::OUST,
            Prop::Artifact,
        ],
    )
    .library(P1, &[names::PLAINS])
    .actions(&[
        ME.casts(names::THUNDERTRAP_TRAINER),
        Resolve,
        Resolve,
        ME.yes(),
        ME.deciding(DecisionKind::ChooseObject, 2),
        ME.picks(names::OUST),
        ME.has(Zone::Hand, names::OUST, 1),
        ME.has_cards(Zone::Library, 4),
        advance_to(3, TurnStep::PrecombatMain),
        ME.has(Zone::Hand, Prop::Artifact, 1),
    ]);

const SPELLBINDER: Scenario = Scenario::new("Spellbinder's card costs its owner {2} more")
    .hand(P0, &[names::ELITE_SPELLBINDER])
    .battlefield(P0, &[names::PLAINS; 3])
    .hand(P1, &[Prop::Artifact, names::ISLAND])
    .battlefield(P1, &[names::PLAINS; 3])
    .library(P1, &[names::ISLAND])
    .actions(&[
        ME.casts(names::ELITE_SPELLBINDER),
        Resolve,
        stack(1),
        Resolve,
        ME.yes(),
        THEM.has(Zone::Exile, Prop::Artifact, 1),
        THEM.has(Zone::Hand, Prop::Artifact, 0),
        advance_to(2, TurnStep::PrecombatMain),
        THEM.deciding(DecisionKind::Priority, 4),
        THEM.casts(Prop::Artifact),
        THEM.tapped(names::PLAINS, 3),
        Resolve,
        THEM.controls(Prop::Artifact, 1),
    ]);
