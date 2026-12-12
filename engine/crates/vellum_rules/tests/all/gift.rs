//! Gift ([CR 702.174a]): the promise chosen as a spell is cast, and the gift its opponent gets
//! as the permanent enters or the spell resolves, played with test cards of each form.
//!
//! [CR 702.174a]: https://yawgatog.com/resources/magic-rules/#R702174a

use vellum_card::effect::build::{
    counter, create_tapped_tokens, create_tokens, destroy, draw, return_to_battlefield, sequence,
    target, you,
};
use vellum_card::render::render;
use vellum_card::{
    CastingKind, CastingOption, Condition, Effect, Filter, Players, TargetSpec, Trigger, mana,
};

use super::cast::{CRYPT, Game, ISLAND, cast};
use crate::facade::card::{Ability, CardDef, Castings, Face, FaceIx, Types};
use crate::facade::ids::Slot;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

static GIVE_CARD: Effect = draw(Players::GiftRecipient, 1);

/// A 1/1 colorless test token.
static PAWN: CardDef = CardDef {
    name: "Test Pawn Token",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }],
};

static BOON_STEPS: [Effect; 2] = [Effect::gift_promised(&GIVE_CARD), draw(you(), 1)];
static TOKEN_STEPS: [Effect; 2] = [Effect::gift_promised(&GIVE_PAWN), draw(you(), 1)];
static TAPPED_STEPS: [Effect; 2] = [Effect::gift_promised(&GIVE_TAPPED_PAWN), draw(you(), 1)];

static GIVE_PAWN: Effect = create_tokens(Players::GiftRecipient, &PAWN, 1);
static GIVE_TAPPED_PAWN: Effect = create_tapped_tokens(Players::GiftRecipient, &PAWN, 1);

/// {U} 2/2 creature. Gift a card. "When this creature enters, if the gift was promised,
/// destroy target artifact an opponent controls." Scrapshooter's form.
static SHOOTER: CardDef = CardDef {
    name: "Test Gift Shooter",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        casting: &[CastingOption::Gift],
        abilities: &[
            Ability::gift_enters(&GIVE_CARD),
            Ability::triggered(&Trigger::ENTERS)
                .only_if(&Condition::Paid(CastingKind::Gift))
                .target(&TargetSpec::permanent(Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::Whose(&Players::EachOpponent),
                ])))
                .effect(&destroy(target())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Instant. Gift a card. "Draw a card." The instant form: the gift comes first.
static BOON: CardDef = CardDef {
    name: "Test Gift Boon",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Gift],
        abilities: &[Ability::spell().effect(&sequence(&BOON_STEPS))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Sorcery. Gift a token. "Draw a card." A gift of a token.
static TOKEN_GIFT: CardDef = CardDef {
    name: "Test Gift Token",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[&PAWN],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::SORCERY,
        casting: &[CastingOption::Gift],
        abilities: &[Ability::spell().effect(&sequence(&TOKEN_STEPS))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Sorcery. Gift a tapped token. "Draw a card." A gift of a tapped token.
static TAPPED_GIFT: CardDef = CardDef {
    name: "Test Gift Tapped Token",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[&PAWN],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::SORCERY,
        casting: &[CastingOption::Gift],
        abilities: &[Ability::spell().effect(&sequence(&TAPPED_STEPS))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Instant. "Counter target spell."
static NEGATE: CardDef = CardDef {
    name: "Test Gift Negate",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static COPY: Effect = Effect::CopySpell {
    spells: target(),
    count: vellum_card::Amount::Fixed(1),
    except: None,
    new_targets: true,
};

/// {U} Instant. "Copy target instant or sorcery spell. You may choose new targets for the
/// copy."
static TWIN: CardDef = CardDef {
    name: "Test Gift Twin",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::one(
                vellum_card::TargetKind::Spell,
                Filter::Types(Types::INSTANT.union(Types::SORCERY)),
            ))
            .effect(&COPY)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Sorcery. "Return target creature card from your graveyard to the battlefield."
static RAISE: CardDef = CardDef {
    name: "Test Gift Raise",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .target(&TargetSpec::graveyard_card(Filter::Types(Types::CREATURE)))
            .effect(&return_to_battlefield(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[
    &ISLAND,
    &CRYPT,
    &SHOOTER,
    &BOON,
    &TOKEN_GIFT,
    &TAPPED_GIFT,
    &NEGATE,
    &TWIN,
    &RAISE,
]);

const DECK: &Decklist = &[
    (30, "Test Island"),
    (2, "Test Crypt"),
    (2, "Test Gift Shooter"),
    (2, "Test Gift Boon"),
    (2, "Test Gift Token"),
    (2, "Test Gift Tapped Token"),
    (2, "Test Gift Negate"),
    (2, "Test Gift Twin"),
    (2, "Test Gift Raise"),
];

/// The face's only casting option, the gift, paid.
const PROMISED: Castings = Castings::only(0);

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn promise(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: PROMISED,
    }
}

fn hand(g: &Game, player: crate::facade::ids::Seat) -> u32 {
    g.s.zone(ZoneKey::Of(player, Zone::Hand)).count()
}

fn islands(g: &mut Game, n: usize) {
    for _ in 0..n {
        g.give(g.me, ISLAND.name, Zone::Battlefield);
    }
}

/// Passes and answers every question with its first option until the stack is empty.
fn settle(g: &mut Game) {
    for _ in 0..40 {
        if g.s.stack().is_empty() && g.current().kind == DecisionKind::Priority {
            return;
        }
        g.choose(Choice(0));
    }
    panic!("the stack did not empty");
}

#[test]
fn gift_renders_its_keyword_line_for_each_form() {
    assert_eq!(
        render(&SHOOTER),
        "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, \
         when it enters, they draw a card.)\nWhen this creature enters, if the gift was \
         promised, destroy target artifact an opponent controls."
    );
    assert_eq!(
        render(&BOON),
        "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, \
         they draw a card before its other effects.)\nDraw a card."
    );
    let tapped = render(&TAPPED_GIFT);
    assert!(
        tapped.starts_with("Gift a tapped ")
            && tapped.ends_with("before its other effects.)\nDraw a card."),
        "{tapped}"
    );
}

#[test]
fn a_promised_gift_permanent_gives_its_gift_and_its_promised_ability() {
    let mut g = game();
    islands(&mut g, 1);
    let relic = g.give(g.them, CRYPT.name, Zone::Battlefield);
    let shooter = g.give(g.me, SHOOTER.name, Zone::Hand);
    let (mine, theirs) = (hand(&g, g.me), hand(&g, g.them));
    g.pick(promise(shooter));
    let spell = g.s.stack().last().unwrap().spell().unwrap();
    assert_eq!(
        g.s.gift_to(spell.slot),
        Some(g.them),
        "the opponent is promised"
    );
    settle(&mut g);
    assert_eq!(g.s.object(shooter).zone(), Zone::Battlefield);
    assert_eq!(hand(&g, g.them), theirs + 1, "the opponent draws the gift");
    assert_eq!(hand(&g, g.me), mine - 1, "the caster draws nothing");
    assert_eq!(
        g.s.object(relic).zone(),
        Zone::Graveyard,
        "the promise's ability"
    );
}

#[test]
fn an_unpromised_gift_permanent_does_neither() {
    let mut g = game();
    islands(&mut g, 1);
    let relic = g.give(g.them, CRYPT.name, Zone::Battlefield);
    let shooter = g.give(g.me, SHOOTER.name, Zone::Hand);
    let theirs = hand(&g, g.them);
    g.pick(cast(shooter));
    settle(&mut g);
    assert_eq!(g.s.object(shooter).zone(), Zone::Battlefield);
    assert_eq!(hand(&g, g.them), theirs);
    assert_eq!(g.s.object(relic).zone(), Zone::Battlefield);
}

/// A gift permanent put onto the battlefield without being cast was never promised, so
/// neither of its abilities conditioned on the promise does anything.
#[test]
fn a_gift_permanent_not_cast_was_not_promised() {
    let mut g = game();
    islands(&mut g, 1);
    let relic = g.give(g.them, CRYPT.name, Zone::Battlefield);
    let shooter = g.give(g.me, SHOOTER.name, Zone::Graveyard);
    let raise = g.give(g.me, RAISE.name, Zone::Hand);
    let theirs = hand(&g, g.them);
    g.pick(cast(raise));
    settle(&mut g);
    assert_eq!(g.s.object(shooter).zone(), Zone::Battlefield);
    assert_eq!(g.s.gift_to(shooter), None);
    assert_eq!(hand(&g, g.them), theirs);
    assert_eq!(g.s.object(relic).zone(), Zone::Battlefield);
}

/// The gift of an instant happens before its other effects (CR 702.174j), and goes to the
/// opponent, never the caster.
#[test]
fn a_promised_instant_gives_its_gift_first() {
    let mut g = game();
    islands(&mut g, 1);
    let boon = g.give(g.me, BOON.name, Zone::Hand);
    let (mine, theirs) = (hand(&g, g.me), hand(&g, g.them));
    g.pick(promise(boon));
    settle(&mut g);
    assert_eq!(hand(&g, g.them), theirs + 1);
    assert_eq!(hand(&g, g.me), mine - 1 + 1);
}

#[test]
fn an_unpromised_instant_gives_nothing() {
    let mut g = game();
    islands(&mut g, 1);
    let boon = g.give(g.me, BOON.name, Zone::Hand);
    let (mine, theirs) = (hand(&g, g.me), hand(&g, g.them));
    g.pick(cast(boon));
    settle(&mut g);
    assert_eq!(hand(&g, g.them), theirs);
    assert_eq!(hand(&g, g.me), mine - 1 + 1);
}

/// CR 702.174j: "If the spell is countered or otherwise leaves the stack before resolving, the
/// gift effect doesn't happen."
#[test]
fn a_countered_promised_spell_gives_no_gift() {
    let mut g = game();
    islands(&mut g, 1);
    g.give(g.them, ISLAND.name, Zone::Battlefield);
    let negate = g.give(g.them, NEGATE.name, Zone::Hand);
    let boon = g.give(g.me, BOON.name, Zone::Hand);
    let theirs = hand(&g, g.them);
    g.pick(promise(boon));
    // The caster passes; the opponent counters the spell.
    g.choose(Choice(0));
    g.pick(cast(negate));
    settle(&mut g);
    assert_eq!(g.s.object(boon).zone(), Zone::Graveyard);
    assert_eq!(
        hand(&g, g.them),
        theirs - 1,
        "only the counterspell left their hand"
    );
}

/// A copy of a spell whose gift was promised was promised too, to the same opponent (see
/// CR 707.10): its opponent gets a gift from each.
#[test]
fn a_copy_of_a_promised_spell_gives_the_gift_again() {
    let mut g = game();
    islands(&mut g, 2);
    let boon = g.give(g.me, BOON.name, Zone::Hand);
    let twin = g.give(g.me, TWIN.name, Zone::Hand);
    let (mine, theirs) = (hand(&g, g.me), hand(&g, g.them));
    g.pick(promise(boon));
    g.pick(cast(twin));
    settle(&mut g);
    assert_eq!(
        hand(&g, g.them),
        theirs + 2,
        "a gift from the copy and the spell"
    );
    assert_eq!(hand(&g, g.me), mine - 2 + 2);
}

/// A gift of a token is created under the opponent's control, tapped where the gift says so.
#[test]
fn a_token_gift_is_the_opponents() {
    for (card, tapped) in [(&TOKEN_GIFT, false), (&TAPPED_GIFT, true)] {
        let mut g = game();
        islands(&mut g, 1);
        let spell = g.give(g.me, card.name, Zone::Hand);
        g.pick(promise(spell));
        settle(&mut g);
        let pawns: Vec<Slot> =
            crate::fixture_slots(g.s.zone(ZoneKey::Of(g.them, Zone::Battlefield)))
                .into_iter()
                .filter(|&slot| g.s.definition_name(&g.t, slot) == PAWN.name)
                .collect();
        assert_eq!(pawns.len(), 1, "{}", card.name);
        assert_eq!(g.s.controller(pawns[0]), g.them);
        assert_eq!(g.s.object(pawns[0]).is_tapped(), tapped, "{}", card.name);
    }
}

/// Only the gift permanent's own entering triggers its gift: a land played after it gives
/// nothing.
#[test]
fn another_permanent_entering_gives_no_gift() {
    let mut g = game();
    islands(&mut g, 1);
    g.give(g.them, CRYPT.name, Zone::Battlefield);
    let shooter = g.give(g.me, SHOOTER.name, Zone::Hand);
    let island = g.give(g.me, ISLAND.name, Zone::Hand);
    g.pick(promise(shooter));
    // The destroy goes on the stack first, so the gift resolves first.
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::TriggerOrder);
    g.choose(Choice(1));
    settle(&mut g);
    let theirs = hand(&g, g.them);
    g.pick(Opt::PlayLand(island));
    assert!(g.s.stack().is_empty(), "{:?}", g.s.stack());
    settle(&mut g);
    assert_eq!(hand(&g, g.them), theirs);
}
