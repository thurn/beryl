//! Static abilities written as data no card has yet: each entry is read for what it says,
//! through the path the cards' own instances take, and what the engine has no path for is
//! refused as the card table is built.

use vellum_card::effect::build::{draw, lose_game, modify, sequence, target, win_game, you};
use vellum_card::{
    Amount, Comparison, Condition, Duration, Effect, Governed, Objects, Players, RuleChange,
    SpecIx, When,
};
use vellum_kernel::replacement::Unreplaced;
use vellum_kernel::rule_changes::Unchecked;
use vellum_kernel::static_ability::Unapplied;
use vellum_kernel::table::TableError;

use crate::facade::card::{Ability, CardDef, Face, LayerSpec, Modification, Replacement, Types};
use crate::facade::filter::Filter;
use crate::facade::game::Game;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::{
    CardTable, GameTable, Large, Outcome, Profile, Scratch, State, continuous::layers,
    continuous::rule_change, zones::drawing,
};
use vellum_kernel::format::Format;

use super::LAND;
use super::events::{find, with_game};
use crate::facade::continuous;

/// "The number of creatures you control".
pub(super) static CREATURES: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
});

/// "The number of artifacts you control".
static ARTIFACTS: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
});

/// A 0/3 creature with these abilities.
const fn creature(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(3),
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// A static ability of the permanent itself, with no condition, that sets its power:
/// `sets` is that one modification, [`Modification::SetPower`].
const fn power_is(sets: &'static [Modification]) -> LayerSpec {
    LayerSpec {
        affected: Objects::This,
        condition: None,
        modifications: sets,
    }
}

/// "This creature's power is equal to twice the number of artifacts you control."
static SMITH: CardDef = CardDef {
    name: "Test Smith",
    shape: vellum_card::definition::Shape::Single,
    faces: &[creature(&[Ability::static_ability(&power_is(&[
        Modification::SetPower(&Amount::Times(2, &ARTIFACTS)),
    ]))])],
    tokens: &[],
};

/// "Enchanted creature's power is equal to the number of artifacts you control": not
/// characteristic-defining, so layer 7b's.
static MANTLE: CardDef = CardDef {
    name: "Test Mantle",
    shape: vellum_card::definition::Shape::Single,
    faces: &[creature(&[Ability::static_ability(&LayerSpec {
        affected: Objects::AttachedTo,
        ..power_is(&[Modification::SetPower(&ARTIFACTS)])
    })])],
    tokens: &[],
};

/// "This creature's power is equal to the number of cards in your hand": nothing the layers
/// have in hand as they apply.
static SCHOLAR: CardDef = CardDef {
    name: "Test Scholar",
    shape: vellum_card::definition::Shape::Single,
    faces: &[creature(&[Ability::static_ability(&power_is(&[
        Modification::SetPower(&Amount::Count(&Objects::All {
            zone: Zone::Hand,
            filter: Filter::Whose(&Players::You),
        })),
    ]))])],
    tokens: &[],
};

/// "Target creature's power becomes the number of artifacts you control until end of
/// turn": a number locked in as the effect begins.
static REFORGE: CardDef = CardDef {
    name: "Test Reforge",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&sequence(&[
            draw(you(), 1),
            modify(
                target(),
                &[Modification::SetPower(&ARTIFACTS)],
                Duration::EndOfTurn,
            ),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static POWER_CARDS: CardTable =
    CardTable::new(&[&LAND, &DOOM, &SMITH, &MANTLE, &SCHOLAR, &REFORGE]);

/// [CR 613.4a](https://yawgatog.com/resources/magic-rules/#R6134a): "Layer 7a: Effects from
/// characteristic-defining abilities that define power and/or toughness are applied." The
/// amount is whatever the ability says, read each time the layers apply and for the
/// permanent's controller.
#[test]
fn a_defined_power_is_any_amount_the_layers_read_as_they_apply() {
    let deck: &[(u8, &str)] = &[(1, "Test Smith"), (2, "Test Doom"), (7, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, &POWER_CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let enters = |s: &mut State, player, card| {
        let slot = find(s, &t, player, card);
        s.board().place(slot, Zone::Battlefield).unwrap();
        layers::refresh(s, &t, &mut crate::facade::replacement::event::Sink::off()).unwrap();
        slot
    };
    let smith = enters(&mut s, Seat::P0, "Test Smith");
    assert_eq!(s.derived(smith).power, 0);
    // An artifact its controller controls counts twice, and an opponent's not at all.
    enters(&mut s, Seat::P0, "Test Doom");
    assert_eq!(s.derived(smith).power, 2);
    enters(&mut s, Seat::P1, "Test Doom");
    assert_eq!(s.derived(smith).power, 2);
    enters(&mut s, Seat::P0, "Test Doom");
    assert_eq!(s.derived(smith).power, 4);
}

/// The card table refuses a power set to an amount where the engine has no path for it:
/// layer 7b, an amount locked in by a resolving effect, and an amount the layers cannot
/// read.
#[test]
fn a_table_refuses_a_set_power_the_engine_cannot_do() {
    for (card, unapplied) in [
        ("Test Mantle", Unapplied::SetPower),
        ("Test Reforge", Unapplied::SetPower),
        ("Test Scholar", Unapplied::Amount),
    ] {
        let table = GameTable::new(
            Format::CONSTRUCTED,
            &POWER_CARDS,
            [&[(1, card)], &[(1, "Test Land")]],
        );
        assert_eq!(table.err(), Some(TableError::Static { card, unapplied }));
    }
}

/// The face of a permanent with these abilities, and no other characteristic.
const fn face(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::ARTIFACT,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// "If you would draw a card, you lose the game instead": no condition, and a loss.
static DOOM: CardDef = CardDef {
    name: "Test Doom",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[Ability::replacing(&Replacement::draws(
        Players::You,
    ))
    .effect(&lose_game(you()))])],
    tokens: &[],
};

/// "If you would draw a card, each opponent wins the game instead."
static GIFT: CardDef = CardDef {
    name: "Test Gift",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[Ability::replacing(&Replacement::draws(
        Players::You,
    ))
    .effect(&win_game(Players::EachOpponent))])],
    tokens: &[],
};

/// "If you would draw a card, draw two cards instead": instructions, whose draws it does not
/// replace again (CR 614.5).
static WINDFALL: CardDef = CardDef {
    name: "Test Windfall",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[Ability::replacing(&Replacement::draws(
        Players::You,
    ))
    .effect(&draw(you(), 2))])],
    tokens: &[],
};

/// "If you would draw a card, target player wins the game instead": a static ability has
/// no target.
static FAVOR: CardDef = CardDef {
    name: "Test Favor",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[Ability::replacing(&Replacement::draws(
        Players::You,
    ))
    .effect(&Effect::WinGame(Players::Target(SpecIx::new(0))))])],
    tokens: &[],
};

static DRAW_CARDS: CardTable = CardTable::new(&[&LAND, &DOOM, &GIFT, &WINDFALL, &FAVOR]);

/// A game in the first player's main phase with `card` on the battlefield under their
/// control.
fn with_permanent(card: &'static str) -> (GameTable, State, Slot) {
    with_permanent_of(&DRAW_CARDS, card)
}

/// [`with_permanent`], of the cards in `cards`.
fn with_permanent_of(cards: &'static CardTable, card: &'static str) -> (GameTable, State, Slot) {
    let deck: &[(u8, &str)] = &[(1, card), (9, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, cards, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let permanent = find(&s, &t, Seat::P0, card);
    s.board().place(permanent, Zone::Battlefield).unwrap();
    layers::refresh(
        &mut s,
        &t,
        &mut crate::facade::replacement::event::Sink::off(),
    )
    .unwrap();
    (t, s, permanent)
}

fn hand(s: &State, player: Seat) -> u32 {
    s.zone(ZoneKey::Of(player, Zone::Hand)).count()
}

/// [CR 614.11](https://yawgatog.com/resources/magic-rules/#R61411): "Some effects replace
/// card draws." A replacement with no condition replaces a draw from a full library, what
/// it says instead is done whichever it is, and it is its controller's draws it replaces.
#[test]
fn a_draw_is_replaced_by_what_any_replacement_says_instead() {
    for (card, winner) in [("Test Doom", Seat::P1), ("Test Gift", Seat::P1)] {
        let (t, mut s, _) = with_permanent(card);
        let mut x = Scratch::new();
        // The opponent's draw is their own.
        let before = hand(&s, Seat::P1);
        drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P1, 1).unwrap();
        assert_eq!((hand(&s, Seat::P1), s.outcome()), (before + 1, None));
        // The controller's is replaced: no card is drawn, and the game ends as it says.
        let before = hand(&s, Seat::P0);
        drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P0, 2).unwrap();
        assert_eq!(hand(&s, Seat::P0), before, "{card}");
        assert_eq!(s.outcome(), Some(Outcome::Win(winner)), "{card}");
    }
}

/// [CR 614.5](https://yawgatog.com/resources/magic-rules/#R6145): "A replacement effect
/// doesn't invoke itself repeatedly; it gets only one opportunity to affect an event or any
/// modified events that may replace that event." Each of the controller's draws is replaced by
/// two, which it does not replace again: two draws become four cards. The opponent's are their
/// own.
#[test]
fn a_draw_replaced_by_draws_is_not_replaced_again() {
    let (t, mut s, _) = with_permanent("Test Windfall");
    let mut x = Scratch::new();
    let before = hand(&s, Seat::P0);
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P0, 2).unwrap();
    assert_eq!(hand(&s, Seat::P0), before + 4);
    assert!(x.events.applied.is_empty(), "no draw is being made");
    let before = hand(&s, Seat::P1);
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P1, 1).unwrap();
    assert_eq!(hand(&s, Seat::P1), before + 1);
}

/// The card table refuses a draw replacement the engine has no code to do, so none runs as
/// a draw that silently happens anyway.
#[test]
fn a_table_refuses_a_draw_replacement_the_engine_cannot_do() {
    let card = "Test Favor";
    let table = GameTable::new(
        Format::CONSTRUCTED,
        &DRAW_CARDS,
        [&[(1, card)], &[(1, "Test Land")]],
    );
    assert_eq!(
        table.err(),
        Some(TableError::Replacement {
            card,
            unreplaced: Unreplaced::Players
        })
    );
}

/// An instant, a sorcery and a creature spell, as faces a rule change is asked about.
const fn spell(types: Types) -> Face {
    Face {
        types,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}
static INSTANT: Face = spell(Types::INSTANT);
static SORCERY: Face = spell(Types::SORCERY);
static CREATURE: Face = spell(Types::CREATURE);

/// A static ability that makes `rule`.
const fn makes(rule: &'static RuleChange) -> Ability {
    Ability::rule_change(rule)
}

/// "Each player can cast spells only any time they could cast a sorcery."
static CURFEW_RULE: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CastSpells(Filter::Any),
    when: When::OnlyAsSorcery,
};
static CURFEW: CardDef = CardDef {
    name: "Test Curfew",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[makes(&CURFEW_RULE)])],
    tokens: &[],
};

/// "You may cast creature spells as though they had flash."
static AMBUSH_RULE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::CastSpells(Filter::Types(Types::CREATURE)),
    when: When::AsInstant,
};
static AMBUSH: CardDef = CardDef {
    name: "Test Ambush",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[makes(&AMBUSH_RULE)])],
    tokens: &[],
};

/// "Until end of turn, each opponent can cast instant spells only any time they could cast
/// a sorcery.", which an ability's effect starts.
static HUSH_RULE: RuleChange = RuleChange {
    players: Players::EachOpponent,
    what: Governed::CastSpells(Filter::Types(Types::INSTANT)),
    when: When::OnlyAsSorcery,
};
static HUSH: CardDef = CardDef {
    name: "Test Hush",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[
        Ability::activated(vellum_card::Cost::NONE).starting(&HUSH_RULE)
    ])],
    tokens: &[],
};

/// "You may activate this permanent's loyalty abilities any time you could cast an
/// instant.", as long as a condition of the ability that says it holds.
static REGENT_RULE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::ActivateLoyaltyAbilities(Objects::This),
    when: When::AsInstant,
};
/// "As long as you have no cards in hand": read of its controller's own zone.
static REGENT: CardDef = CardDef {
    name: "Test Regent",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[makes(&REGENT_RULE).only_if(&Condition::Compare(
        Amount::Count(&Objects::All {
            zone: Zone::Hand,
            filter: Filter::Whose(&Players::You),
        }),
        Comparison::Equal,
        Amount::Fixed(0),
    ))])],
    tokens: &[],
};
/// "As long as this permanent is tapped": read in a scene.
static SLEEPER_RULE: RuleChange = REGENT_RULE;
static SLEEPER: CardDef = CardDef {
    name: "Test Sleeper",
    shape: vellum_card::definition::Shape::Single,
    faces: &[face(&[
        makes(&SLEEPER_RULE).only_if(&Condition::Is(Objects::This, Filter::Tapped))
    ])],
    tokens: &[],
};

static RULE_CARDS: CardTable = CardTable::new(&[&LAND, &CURFEW, &AMBUSH, &HUSH, &REGENT, &SLEEPER]);

/// [CR 613.11](https://yawgatog.com/resources/magic-rules/#R61311): "Some continuous effects
/// affect game rules rather than objects." A static ability changes the rule for the
/// players it names, read for its controller, and for the spells its filter accepts.
#[test]
fn a_static_rule_change_governs_the_players_and_the_spells_it_names() {
    let (t, s, _) = with_permanent_of(&RULE_CARDS, "Test Curfew");
    for player in [Seat::P0, Seat::P1] {
        assert!(rule_change::cast_only_as_sorcery(&s, &t, player, &INSTANT));
        assert!(!rule_change::cast_as_instant(&s, &t, player, &SORCERY));
    }
    let (t, s, _) = with_permanent_of(&RULE_CARDS, "Test Ambush");
    assert!(rule_change::cast_as_instant(&s, &t, Seat::P0, &CREATURE));
    assert!(!rule_change::cast_as_instant(&s, &t, Seat::P0, &SORCERY));
    assert!(!rule_change::cast_as_instant(&s, &t, Seat::P1, &CREATURE));
    assert!(!rule_change::cast_only_as_sorcery(
        &s,
        &t,
        Seat::P1,
        &INSTANT
    ));
}

/// A resolving ability starts the rule change it names for the players it names as it
/// resolves (here each opponent of the ability's controller, player 0), for as long as it says
/// (CR 611.2a).
#[test]
fn an_effect_starts_any_rule_change_its_ability_names() {
    let (t, mut s, hush) = with_permanent_of(&RULE_CARDS, "Test Hush");
    let mut x = Scratch::new();
    with_game(&t, &mut s, &mut x, hush, |game, resolution| {
        continuous::change_rule(
            game,
            resolution,
            &HUSH_RULE,
            crate::facade::PlayerSet::only(Seat::P1),
            crate::facade::state::Duration::EndOfTurn,
        )
        .unwrap();
    });
    assert!(rule_change::cast_only_as_sorcery(
        &s,
        &t,
        Seat::P1,
        &INSTANT
    ));
    assert!(!rule_change::cast_only_as_sorcery(
        &s,
        &t,
        Seat::P1,
        &CREATURE
    ));
    assert!(!rule_change::cast_only_as_sorcery(
        &s,
        &t,
        Seat::P0,
        &INSTANT
    ));
    s.expire(crate::facade::state::Duration::EndOfTurn);
    layers::refresh(&mut s, &t, &mut x.events).unwrap();
    assert!(!rule_change::cast_only_as_sorcery(
        &s,
        &t,
        Seat::P1,
        &INSTANT
    ));
}

/// A permanent's own rule change applies as long as the condition of the ability that
/// makes it holds, whatever the condition: one read of its controller's zones, and one
/// read in a scene.
#[test]
fn a_rule_change_of_a_permanents_own_applies_as_long_as_its_condition_holds() {
    let (t, mut s, regent) = with_permanent_of(&RULE_CARDS, "Test Regent");
    assert_eq!(
        hand(&s, Seat::P0) == 0,
        rule_change::loyalty_as_instant(&s, &t, regent)
    );
    for card in crate::fixture_slots(s.zone(ZoneKey::Of(Seat::P0, Zone::Hand))) {
        s.board().place(card, Zone::Graveyard).unwrap();
    }
    assert!(rule_change::loyalty_as_instant(&s, &t, regent));

    let (t, mut s, sleeper) = with_permanent_of(&RULE_CARDS, "Test Sleeper");
    assert!(!rule_change::loyalty_as_instant(&s, &t, sleeper));
    s.board().set_tapped(sleeper, true);
    assert!(rule_change::loyalty_as_instant(&s, &t, sleeper));
}

#[test]
fn a_static_rule_does_not_treat_a_hand_of_256_cards_as_empty() {
    let lands = [(128, LAND.name), (128, LAND.name)];
    let regents = [(1, REGENT.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &RULE_CARDS, [&lands, &regents]).unwrap();
    let mut s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    let regent = find(&s, &t, Seat::P1, REGENT.name);
    s.board().place(regent, Zone::Battlefield).unwrap();
    s.board().set_controller(regent, Seat::P0);
    layers::refresh(&mut s, &t, &mut Scratch::new().events).unwrap();
    assert!(rule_change::loyalty_as_instant(&s, &t, regent));

    let library = s.zone(ZoneKey::Of(Seat::P0, Zone::Library));
    for card in crate::fixture_slots(library) {
        s.board().place(card, Zone::Hand).unwrap();
    }
    assert_eq!(s.zone(ZoneKey::Of(Seat::P0, Zone::Hand)).count(), 256);
    assert!(!rule_change::loyalty_as_instant(&s, &t, regent));
}

/// "Target player can cast spells only any time they could cast a sorcery": a static
/// ability has no target.
static NAMED_RULE: RuleChange = RuleChange {
    players: Players::Target(SpecIx::new(0)),
    ..CURFEW_RULE
};
/// "Each opponent can cast tapped spells only ...": more than a spell's own
/// characteristics.
static TAPPED_RULE: RuleChange = RuleChange {
    what: Governed::CastSpells(Filter::Tapped),
    ..CURFEW_RULE
};
/// "You may activate loyalty abilities of planeswalkers you control any time you could
/// cast an instant": other permanents' abilities.
static COURT_RULE: RuleChange = RuleChange {
    what: Governed::ActivateLoyaltyAbilities(Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::Types(Types::PLANESWALKER),
    }),
    ..REGENT_RULE
};
/// "You may activate this permanent's loyalty abilities only any time you could cast a
/// sorcery": the timing the rules have already.
static IDLE_RULE: RuleChange = RuleChange {
    when: When::OnlyAsSorcery,
    ..REGENT_RULE
};
static REFUSED_RULES: [(&str, Ability, Unchecked); 6] = [
    ("Test Named", makes(&NAMED_RULE), Unchecked::Players),
    ("Test Tapped", makes(&TAPPED_RULE), Unchecked::Filter),
    ("Test Court", makes(&COURT_RULE), Unchecked::Rule),
    ("Test Idle", makes(&IDLE_RULE), Unchecked::Rule),
    // A rule for players, as long as a condition the layers do not read holds.
    (
        "Test Vigil",
        makes(&CURFEW_RULE).only_if(&Condition::EnteredThisTurn(Objects::This)),
        Unchecked::Condition,
    ),
    // An effect that would start a rule change asked of a permanent.
    (
        "Test Decree",
        Ability::activated(vellum_card::Cost::NONE).starting(&REGENT_RULE),
        Unchecked::Rule,
    ),
];

/// The card table refuses a rule change the engine has no check for, so none is in a game
/// and changes nothing.
#[test]
fn a_table_refuses_a_rule_change_the_engine_cannot_check() {
    for (name, ability, unchecked) in &REFUSED_RULES {
        // A card table is a static, as its cards are: one made for the test and never
        // freed.
        let abilities: &'static [Ability] = std::slice::from_ref(ability);
        let card: &'static CardDef = Box::leak(Box::new(CardDef {
            name,
            shape: vellum_card::definition::Shape::Single,
            faces: Box::leak(Box::new([face(abilities)])),
            tokens: &[],
        }));
        let cards: &'static [&'static CardDef] = Box::leak(Box::new([&LAND, card]));
        let cards: &'static CardTable = Box::leak(Box::new(CardTable::new(cards)));
        let table = GameTable::new(
            Format::CONSTRUCTED,
            cards,
            [&[(1, *name)], &[(1, "Test Land")]],
        );
        let refused = TableError::Rule {
            card: name,
            unchecked: *unchecked,
        };
        assert_eq!(table.err(), Some(refused), "{name}");
    }
}

/// "This permanent is an artifact in addition to its other types": an ability to grant whose
/// effect is in layer 4, before the layer 6 that grants it.
static BECOMES_AN_ARTIFACT: Ability = Ability::static_ability(&LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[Modification::AddTypes(Types::ARTIFACT)],
});

/// "This creature's power is equal to the number of artifacts you control": an ability to
/// grant whose amount the layers read as they apply.
static COUNTS_ARTIFACTS: Ability =
    Ability::static_ability(&power_is(&[Modification::SetPower(&ARTIFACTS)]));

/// "Has [the face's first grant]".
static GRANT_FIRST: [Modification; 1] = [Modification::grant(0)];

/// "[Permanents `filter` accepts] have [the face's first grant]".
const fn grants_to(filter: Filter) -> LayerSpec {
    LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter,
        },
        condition: None,
        modifications: &GRANT_FIRST,
    }
}

/// An enchantment's face with these abilities and grants.
const fn granter(abilities: &'static [Ability], grants: &'static [Ability]) -> Face {
    Face {
        types: Types::ENCHANTMENT,
        abilities,
        grants,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// "Creatures have 'This permanent is an artifact in addition to its other types.'"
static FOUNDRY: CardDef = CardDef {
    name: "Test Foundry",
    shape: vellum_card::definition::Shape::Single,
    faces: &[granter(
        &[Ability::static_ability(&grants_to(Filter::Types(
            Types::CREATURE,
        )))],
        &[BECOMES_AN_ARTIFACT],
    )],
    tokens: &[],
};

/// "Nonartifact creatures have 'This permanent is an artifact in addition to its other
/// types.'": a creature granted it is an artifact, and so is not granted it.
static PARADOX: CardDef = CardDef {
    name: "Test Paradox",
    shape: vellum_card::definition::Shape::Single,
    faces: &[granter(
        &[Ability::static_ability(&grants_to(Filter::All(&[
            Filter::Types(Types::CREATURE),
            Filter::Not(&Filter::Types(Types::ARTIFACT)),
        ])))],
        &[BECOMES_AN_ARTIFACT],
    )],
    tokens: &[],
};

/// "Creatures have 'This creature's power is equal to the number of artifacts you
/// control.'"
static RECKONER: CardDef = CardDef {
    name: "Test Reckoner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[granter(
        &[Ability::static_ability(&grants_to(Filter::Types(
            Types::CREATURE,
        )))],
        &[COUNTS_ARTIFACTS],
    )],
    tokens: &[],
};

static GRANT_CARDS: CardTable = CardTable::new(&[&LAND, &SMITH, &FOUNDRY, &PARADOX, &RECKONER]);

/// A game in the first player's main phase with Test Smith, a 0/3 creature, and then
/// `granter` on the battlefield under their control. Returns the Smith.
fn granted_by(granter: &'static str) -> (State, GameTable, Slot) {
    let deck: &[(u8, &str)] = &[(1, "Test Smith"), (1, granter), (8, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, &GRANT_CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let smith = find(&s, &t, Seat::P0, "Test Smith");
    let source = find(&s, &t, Seat::P0, granter);
    for slot in [smith, source] {
        s.board().place(slot, Zone::Battlefield).unwrap();
        layers::refresh(
            &mut s,
            &t,
            &mut crate::facade::replacement::event::Sink::off(),
        )
        .unwrap();
    }
    (s, t, smith)
}

/// An ability granted in layer 6 whose effect belongs to layer 4 is found only after layer 4
/// has applied ([CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters,
/// ability-removing effects, and effects that say an object can't have an ability are
/// applied." The layers run again with it present, and the creature is an artifact, which
/// it counts for its own power.
///
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
#[test]
fn an_ability_granted_in_layer_6_applies_its_effect_in_an_earlier_layer() {
    let (s, t, smith) = granted_by("Test Foundry");
    assert!(s.derived(smith).types.contains(Types::ARTIFACT));
    assert!(s.derived(smith).types.contains(Types::CREATURE));
    assert_eq!(s.derived(smith).power, 2);
    assert!(t.can(crate::facade::table::Capability::GrantsLayerEffect));
}

/// An ability whose grant its own effect undoes would have the layers run forever: they run
/// three times and keep the third run's results, in which the creature is granted the
/// ability and is no artifact.
#[test]
fn the_layers_run_at_most_three_times_for_granted_abilities() {
    let (s, _, smith) = granted_by("Test Paradox");
    assert!(!s.derived(smith).types.contains(Types::ARTIFACT));
    assert!(s.granted_ability(smith, 0).is_some());
}

/// The card table refuses a granted ability whose amount the layers read as they apply: they
/// read such an amount by its ability's place on its permanent's face.
#[test]
fn a_table_refuses_a_granted_ability_that_reads_an_amount() {
    let card = "Test Reckoner";
    let table = GameTable::new(
        Format::CONSTRUCTED,
        &GRANT_CARDS,
        [&[(1, card)], &[(1, "Test Land")]],
    );
    assert_eq!(
        table.err(),
        Some(TableError::Static {
            card,
            unapplied: Unapplied::GrantedAmount
        })
    );
}
