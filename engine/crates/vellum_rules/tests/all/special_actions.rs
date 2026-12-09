//! Plot and foretell, special actions taken from the hand, and the casts of the plotted and
//! foretold cards from exile on later turns. Tested through priority decisions with test-only
//! cards.

use vellum_card::effect::build::gain_life;
use vellum_card::{PermitStatus, Players, RuleChange, SpellCost, Words};

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Face, FaceIx, ManaCost, Types,
};
use crate::facade::decision::{Choice, Decision, Opt};
use crate::facade::filter::{Evaluate, Filter};
use crate::facade::ids::Slot;
use crate::facade::state::{Continuous, Duration, Permission, TurnStep, Zone};
use crate::facade::{CardTable, Decklist, Observation, Profile};

const W: ManaCost = ManaCost::new(0, [1, 0, 0, 0, 0, 0]);
/// {3}{W}{W}: more than the test's lands pay, so a cast that pays nothing shows.
const EXPENSIVE: ManaCost = ManaCost::new(3, [2, 0, 0, 0, 0, 0]);

static GAIN_THREE: vellum_card::Effect = gain_life(Players::You, 3);

/// An instant with "Plot {W}": plotted, it is still cast only as a sorcery.
static PLOTTER: CardDef = vellum_card::definition::card(
    "Test Plotter",
    &[Face {
        types: Types::INSTANT,
        cost: EXPENSIVE,
        abilities: &[Ability::spell().effect(&GAIN_THREE), Ability::plot(W)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An instant with "Foretell {W}".
static FORETELLER: CardDef = vellum_card::definition::card(
    "Test Foreteller",
    &[Face {
        types: Types::INSTANT,
        cost: EXPENSIVE,
        abilities: &[Ability::spell().effect(&GAIN_THREE), Ability::foretell()],
        casting: &[CastingOption::Foretell(W)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A creature with "Foretell {W}", which face down in exile is no creature card.
static FORETOLD_BEAR: CardDef = vellum_card::definition::card(
    "Test Foretold Bear",
    &[Face {
        types: Types::CREATURE,
        cost: EXPENSIVE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::foretell()],
        casting: &[CastingOption::Foretell(W)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An instant with neither plot nor foretell, which an effect may make plotted.
static PLAIN_INSTANT: CardDef = vellum_card::definition::card(
    "Test Plain Instant",
    &[Face {
        types: Types::INSTANT,
        cost: EXPENSIVE,
        abilities: &[Ability::spell().effect(&GAIN_THREE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Noncreature spells cost {1} more to cast.", as Thalia, Guardian of Thraben says.
static TAX_RULE: RuleChange = RuleChange::spell_costs(
    Players::EachPlayer,
    Filter::Not(&Filter::Types(Types::CREATURE)),
    SpellCost::More(1),
);
static TAX: CardDef = vellum_card::definition::card(
    "Test Tax",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &PLOTTER,
    &FORETELLER,
    &FORETOLD_BEAR,
    &PLAIN_INSTANT,
    &TAX,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Plotter"),
    (2, "Test Foreteller"),
    (2, "Test Foretold Bear"),
    (2, "Test Plain Instant"),
    (2, "Test Tax"),
];
const FORETELL: Castings = Castings::only(0);

/// A game with the starting player in their main phase, holding `name` in hand and `lands`
/// untapped lands.
fn holding(name: &str, lands: usize) -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, name, Zone::Hand);
    for _ in 0..lands {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    (g, slot)
}

/// The special action of the card in `slot` the decision offers, if any.
fn action_of(d: &Decision, slot: Slot) -> Option<Opt> {
    (0..d.len())
        .filter_map(|i| d.candidates.option(Choice(i as u16)))
        .find(|o| matches!(o, Opt::Activate { slot: s, .. } if *s == slot))
}

fn offers_action(g: &mut Game, slot: Slot) -> bool {
    action_of(&g.current(), slot).is_some()
}

/// Takes the special action of the card in `slot`, which must be offered.
fn take_action(g: &mut Game, slot: Slot) {
    let d = g.decide();
    let action = action_of(&d, slot).unwrap_or_else(|| panic!("no special action in {d:?}"));
    g.pick(action);
}

/// The casts of the card in `slot` the open decision offers.
fn casts_of(g: &mut Game, slot: Slot) -> Vec<Castings> {
    let d = g.current();
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Cast { slot: s, costs, .. }) if s == slot => Some(costs),
            _ => None,
        })
        .collect()
}

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

/// Plays on, passing, until the next turn begins.
fn to_next_turn(g: &mut Game) {
    let turn = g.s.turn().number();
    for _ in 0..60 {
        g.decide();
        if g.s.turn().number() != turn {
            return;
        }
        g.choose(Choice(0));
        if g.s.turn().number() != turn {
            return;
        }
    }
    panic!("the test did not reach the next turn");
}

/// Plays on to the starting player's next turn and puts it in their main phase.
fn to_my_next_turn(g: &mut Game) {
    to_next_turn(g);
    if g.s.turn().active() != g.me {
        to_next_turn(g);
    }
    assert_eq!(g.s.turn().active(), g.me);
    g.main(g.me);
}

fn untap_all(g: &mut Game) {
    for slot in g.s.battlefield().to_vec() {
        g.s.board().set_tapped(slot, false);
    }
}

fn life(g: &Game) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(g.me).life())
}

#[test]
fn plot_is_taken_only_as_a_sorcery_and_keeps_priority() {
    let (mut g, slot) = holding(PLOTTER.name, 1);
    // CR 116.2k: "during their own turn while the stack is empty", in a main phase.
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_action(&mut g, slot));
    g.main(g.them);
    g.s.board().set_priority(g.me);
    assert!(!offers_action(&mut g, slot));
    g.main(g.me);
    assert!(offers_action(&mut g, slot));
    take_action(&mut g, slot);

    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    assert_eq!(g.s.object(slot).face(), FaceIx::FRONT);
    assert!(
        g.s.stack().is_empty(),
        "a special action doesn't use the stack"
    );
    assert_eq!(
        g.s.turn().priority(),
        g.me,
        "CR 116.3: the player keeps priority"
    );
    let permission = g.s.cast_permissions().next().expect("a plotted permission");
    assert_eq!(permission.terms.status, PermitStatus::Plotted);
    assert!(permission.terms.free);
    // Plotted on this turn, so not cast on it.
    assert!(casts_of(&mut g, slot).is_empty());
}

#[test]
fn a_plotted_card_is_cast_free_as_a_sorcery_on_a_later_turn() {
    let (mut g, slot) = holding(PLOTTER.name, 1);
    take_action(&mut g, slot);
    to_next_turn(&mut g);
    // The opponent's turn: an instant, but plotted, so cast only as a sorcery (CR 702.170d).
    g.s.board().set_priority(g.me);
    assert!(casts_of(&mut g, slot).is_empty());

    to_my_next_turn(&mut g);
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(casts_of(&mut g, slot).is_empty());
    g.main(g.me);
    // No land is untapped: the cast pays nothing.
    for land in g.s.battlefield().to_vec() {
        g.s.board().set_tapped(land, true);
    }
    let casts = casts_of(&mut g, slot);
    assert_eq!(casts.len(), 1, "{casts:?}");
    let before = life(&g);
    g.pick(cast_with(slot, casts[0]));
    g.pass_both();
    assert_eq!(life(&g), before + 3);
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
}

#[test]
fn a_card_without_plot_made_plotted_is_cast_as_a_plotted_card() {
    let (mut g, slot) = holding(PLAIN_INSTANT.name, 0);
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Exile,
        crate::facade::replacement::event::Reason::Exile,
    )
    .unwrap();
    let source = g.s.definition(slot).record(&g.t).0;
    let turn = g.s.turn().number();
    let card = g.s.object_ref(slot);
    g.s.start_effect(
        source,
        Continuous::Cast(
            card,
            Permission {
                unavailable_on_turn: Some(turn),
                free: true,
                status: PermitStatus::Plotted,
                ..Permission::new(g.me)
            },
        ),
        Duration::Indefinite,
    )
    .unwrap();
    assert!(casts_of(&mut g, slot).is_empty());
    to_my_next_turn(&mut g);
    let casts = casts_of(&mut g, slot);
    assert_eq!(casts.len(), 1, "{casts:?}");
    g.pick(cast_with(slot, casts[0]));
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
}

#[test]
fn foretell_is_taken_any_time_in_its_owners_turn_and_hides_the_card() {
    let (mut g, slot) = holding(FORETELLER.name, 2);
    // CR 116.2h: "any time they have priority during their turn".
    g.main(g.them);
    g.s.board().set_priority(g.me);
    assert!(!offers_action(&mut g, slot));
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(offers_action(&mut g, slot));
    take_action(&mut g, slot);

    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    assert_eq!(g.s.object(slot).face(), FaceIx::DOWN);
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.turn().priority(), g.me);
    assert_eq!(g.s.turn().step(), TurnStep::BeginningOfCombat);
    // CR 406.3 and CR 702.143a: the owner may look at it, the opponent can't.
    assert!(Observation::new(&g.s, g.me).card(slot).is_some());
    assert!(Observation::new(&g.s, g.them).card(slot).is_none());
    let permission =
        g.s.cast_permissions()
            .next()
            .expect("a foretold permission");
    assert_eq!(permission.terms.status, PermitStatus::Foretold);
    assert!(
        casts_of(&mut g, slot).is_empty(),
        "not on the turn it was foretold"
    );
}

#[test]
fn a_foretold_card_is_cast_only_later_and_only_for_its_foretell_cost() {
    let (mut g, slot) = holding(FORETELLER.name, 2);
    take_action(&mut g, slot);
    to_next_turn(&mut g);
    untap_all(&mut g);
    g.s.board().set_priority(g.me);
    // The opponent's turn: an instant may be cast, for {W} and not its mana cost.
    assert_eq!(casts_of(&mut g, slot), vec![FORETELL]);
    let before = life(&g);
    g.pick(cast_with(slot, FORETELL));
    assert_eq!(
        g.s.object(slot).face(),
        FaceIx::FRONT,
        "turned face up as it is cast"
    );
    assert!(Observation::new(&g.s, g.them).card(slot).is_some());
    g.pass_both();
    assert_eq!(life(&g), before + 3);
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
}

#[test]
fn a_card_face_down_in_exile_has_no_characteristics() {
    let (mut g, slot) = holding(FORETOLD_BEAR.name, 2);
    let creature = Filter::Types(Types::CREATURE);
    assert!(creature.matches(&g.s, &g.t, slot, g.me, &Words::NONE));
    take_action(&mut g, slot);
    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    // CR 406.3: "exiled face down" cards have no characteristics.
    assert!(!creature.matches(&g.s, &g.t, slot, g.me, &Words::NONE));
    assert!(!creature.matches(&g.s, &g.t, slot, g.them, &Words::NONE));
}

#[test]
fn a_spell_cost_increase_applies_to_the_foretold_spell_and_not_to_foretelling() {
    let (mut g, slot) = holding(FORETELLER.name, 2);
    g.give(g.me, TAX.name, Zone::Battlefield);
    // Foretelling is no spell: it costs {2} with the tax in play.
    take_action(&mut g, slot);
    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    to_my_next_turn(&mut g);
    untap_all(&mut g);
    // The foretold spell costs {1}{W} under the tax: one land pays only {W}.
    let lands: Vec<_> =
        g.s.battlefield()
            .iter()
            .copied()
            .filter(|&s| g.s.definition_name(&g.t, s) == LAND.name)
            .collect();
    g.s.board().set_tapped(lands[0], true);
    assert!(casts_of(&mut g, slot).is_empty());
    g.s.board().set_tapped(lands[0], false);
    assert_eq!(casts_of(&mut g, slot), vec![FORETELL]);
    assert!(index_of(&g.current(), cast_with(slot, FORETELL)).is_some());
}

/// "Exile target card. It becomes plotted.", the permission a card's effect may grant.
static MAKES_PLOTTED: CardDef = vellum_card::definition::card(
    "Test Plot Maker",
    &[Face {
        types: Types::SORCERY,
        cost: W,
        abilities: &[
            Ability::spell().effect(&vellum_card::effect::build::sequence(&[
                vellum_card::effect::build::exile(vellum_card::Objects::This),
                vellum_card::effect::build::permit_cast(
                    Players::You,
                    vellum_card::Objects::Those,
                    vellum_card::Duration::Indefinite,
                    vellum_card::CastTerms::PLOTTED,
                ),
            ])),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

#[test]
fn plot_and_foretell_render_their_keyword_lines() {
    let render = |def: &CardDef| vellum_card::render::render_face(def, FaceIx::FRONT);
    assert_eq!(
        render(&PLOTTER),
        "You gain 3 life.\nPlot {W} (You may pay {W} and exile this card from your hand. Cast \
         it as a sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)"
    );
    assert_eq!(
        render(&FORETELLER),
        "You gain 3 life.\nForetell {W} (During your turn, you may pay {2} and exile this card \
         from your hand face down. Cast it on a later turn for its foretell cost.)"
    );
    assert_eq!(
        render(&MAKES_PLOTTED),
        "Exile Test Plot Maker. It becomes plotted."
    );
}
