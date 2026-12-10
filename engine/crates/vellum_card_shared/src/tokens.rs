//! Predefined tokens more than one card creates, and the names of the tokens that another
//! card's scenarios or the rules library's name. Such a token's definition stays in the file of
//! the card that creates it.

use crate::Token;
use vellum_card::effect::build::{create_tokens, draw, gain_life, sequence, this, those, you};
use vellum_card::{
    Ability, Amount, Army, CardDef, Cost, CostPart, Effect, Filter, KeywordEffect, LayerSpec,
    ManaColor, ManaCost, ManaSet, Modification, Objects, Players, Subtype, Types, Zone, card,
};

/// A token's name where the effect creating it gives none
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)): "If the spell or ability
/// doesn't specify the name of the token, its name is the same as its subtype(s) plus the word
/// 'Token.'"
pub const HUMAN_KNIGHT_TOKEN: &str = "Human Knight Token";
pub const HUMAN_TOKEN: &str = "Human Token";
pub const INSECT_TOKEN: &str = "Insect Token";
pub const MAP_TOKEN: &str = "Map Token";
pub const ROGUE_TOKEN: &str = "Rogue Token";
pub const SAMURAI_TOKEN: &str = "Samurai Token";

/// The Food token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const FOOD_TOKEN: &str = "Food Token";

/// The predefined Food token
/// ([CR 111.10b](https://yawgatog.com/resources/magic-rules/#R11110b)): "A Food token is a
/// colorless Food artifact token with "{2}, {T}, Sacrifice this token: You gain 3 life.""
pub static FOOD: CardDef = card(
    FOOD_TOKEN,
    &[Token::FoodToken.abilities(&[Ability::activated(Cost::of(
        ManaCost::generic(2),
        &[CostPart::TAP, CostPart::SACRIFICE],
    ))
    .effect(&gain_life(you(), 3))])],
);

/// The Clue token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const CLUE_TOKEN: &str = "Clue Token";

/// The predefined Clue token
/// ([CR 111.10f](https://yawgatog.com/resources/magic-rules/#R11110f)): "A Clue token is a
/// colorless Clue artifact token with "{2}, Sacrifice this token: Draw a card.""
pub static CLUE: CardDef = card(
    CLUE_TOKEN,
    &[Token::ClueToken.abilities(&[Ability::activated(Cost::of(
        ManaCost::generic(2),
        &[CostPart::SACRIFICE],
    ))
    .effect(&draw(you(), 1))])],
);

/// Investigate ([CR 701.16a](https://yawgatog.com/resources/magic-rules/#R70116a)):
/// "“Investigate” means “Create a Clue token.”" It lives here, not in `vellum_card`'s `phrases`,
/// because it names [`CLUE`], which `vellum_card` cannot see.
pub const fn investigate() -> Effect {
    create_tokens(you(), &CLUE, 1)
}

/// The Treasure token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const TREASURE_TOKEN: &str = "Treasure Token";

/// The predefined Treasure token
/// ([CR 111.10a](https://yawgatog.com/resources/magic-rules/#R11110a)): "A Treasure token is a
/// colorless Treasure artifact token with "{T}, Sacrifice this token: Add one mana of any
/// color."" Its ability is a mana ability
/// ([CR 605.1a](https://yawgatog.com/resources/magic-rules/#R6051a)): "it doesn't require a
/// target ..., it could add mana to a player's mana pool when it resolves, it's not a loyalty
/// ability ..., and its cost and effect don't move any card to or from a library."
pub static TREASURE: CardDef = card(
    TREASURE_TOKEN,
    &[Token::TreasureToken.abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]),
        // W, U, B, R and G.
        ManaSet {
            colors: 0b1_1111,
            amount: 1,
        },
    )])],
);

/// The Eldrazi Spawn token created by spells and abilities that give it a mana ability.
pub static ELDRAZI_SPAWN: CardDef = Token::EldraziSpawnToken
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::SACRIFICE]),
        ManaSet::one(ManaColor::Colorless),
    )])
    .card();

/// The 1/1 Eldrazi Scion token that can be sacrificed for colorless mana.
pub static ELDRAZI_SCION: CardDef = Token::EldraziScionToken
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::SACRIFICE]),
        ManaSet::one(ManaColor::Colorless),
    )])
    .card();

/// The 0/0 black Orc Army token created by amass Orcs.
pub static ORC_ARMY: CardDef = Token::OrcArmyToken.card();
/// The 0/0 black Zombie Army token created by amass Zombies.
pub static ZOMBIE_ARMY: CardDef = Token::ZombieArmyToken.card();
/// The 0/0 black Goblin Army token created by amass Goblins.
pub static GOBLIN_ARMY: CardDef = Token::GoblinArmyToken.card();

pub const ORCS: Army = Army::new(Subtype::Orc, &ORC_ARMY);
pub const ZOMBIES: Army = Army::new(Subtype::Zombie, &ZOMBIE_ARMY);
pub const GOBLINS: Army = Army::new(Subtype::Goblin, &GOBLIN_ARMY);

/// The artifacts "you control", counted by the Construct token's ability.
static ARTIFACTS_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
});

/// The ability of the 0/0 colorless Construct artifact creature token of Urza's Saga and Urza,
/// Lord High Artificer: "This token gets +1/+1 for each artifact you control." The count is
/// read as the layers apply ([CR 613.4c]), so the token grows and shrinks as artifacts come
/// and go. Each card file starts its own Construct token and adds this ability,
/// because the store's printings of a Construct token differ and only a card file's link to
/// its own token chooses one.
///
/// [CR 613.4c]: https://yawgatog.com/resources/magic-rules/#R6134c
pub const CONSTRUCT_ABILITY: Ability = Ability::static_ability(&CONSTRUCT_LAYER);

static CONSTRUCT_LAYER: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[Modification::ModifyPtBy(
        &ARTIFACTS_YOU_CONTROL,
        &ARTIFACTS_YOU_CONTROL,
    )],
};

/// The Phyrexian Germ token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const PHYREXIAN_GERM_TOKEN: &str = "Phyrexian Germ Token";

/// The 0/0 black Phyrexian Germ creature token that living weapon creates.
pub static PHYREXIAN_GERM: CardDef = Token::PhyrexianGermToken.card();

/// Living weapon ([CR 702.92a](https://yawgatog.com/resources/magic-rules/#R70292a)): "Living
/// weapon is a triggered ability. 'Living weapon' means 'When this Equipment enters, create a 0/0
/// black Phyrexian Germ creature token, then attach this Equipment to it.'" It lives here, not in
/// `vellum_card`'s `phrases`, because it names [`PHYREXIAN_GERM`], which `vellum_card` cannot see.
pub const fn living_weapon() -> Ability {
    Ability::triggered(&vellum_card::Trigger::ENTERS).effect(&LIVING_WEAPON)
}

/// Living weapon's effect: the Germ is created, then the Equipment is attached to it.
static LIVING_WEAPON_STEPS: [Effect; 2] = [
    create_tokens(you(), &PHYREXIAN_GERM, 1),
    Effect::Attach {
        objects: this(),
        to: those(),
    },
];

static LIVING_WEAPON: Effect = sequence(&LIVING_WEAPON_STEPS);

/// The Servo token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const SERVO_TOKEN: &str = "Servo Token";

/// The 1/1 colorless Servo artifact creature token that fabricate creates.
pub static SERVO: CardDef = Token::ServoToken.card();

/// The largest N of fabricate: no printed card's is above 3.
pub const FABRICATE_MOST: u8 = 5;

const FABRICATE_ENTRIES: usize = FABRICATE_MOST as usize + 1;

/// Fabricate's instructions, by N.
static FABRICATE_CHOICES: [KeywordEffect; FABRICATE_ENTRIES] = {
    let mut choices = [KeywordEffect::Fabricate {
        count: 0,
        token: &SERVO,
    }; FABRICATE_ENTRIES];
    let mut n = 0;
    while n < FABRICATE_ENTRIES {
        choices[n] = KeywordEffect::Fabricate {
            count: n as u8,
            token: &SERVO,
        };
        n += 1;
    }
    choices
};

/// Fabricate's effects, by N.
static FABRICATE_EFFECTS: [Effect; FABRICATE_ENTRIES] = {
    let mut effects = [Effect::Keyword(&FABRICATE_CHOICES[0]); FABRICATE_ENTRIES];
    let mut n = 0;
    while n < FABRICATE_ENTRIES {
        effects[n] = Effect::Keyword(&FABRICATE_CHOICES[n]);
        n += 1;
    }
    effects
};

/// Fabricate N ([CR 702.123a](https://yawgatog.com/resources/magic-rules/#R702123a)):
/// "Fabricate is a triggered ability. “Fabricate N” means “When this permanent enters, you may
/// put N +1/+1 counters on it. If you don't, create N 1/1 colorless Servo
/// artifact creature tokens.”" It lives here, not in `vellum_card`'s `phrases`, because it names
/// [`SERVO`], which `vellum_card` cannot see. A card with it lists [`SERVO`] among its tokens.
/// N runs from 0 to [`FABRICATE_MOST`]; a larger N fails to build. Marionette Apprentice,
/// Glint-Sleeve Artisan and Angel of Invention have it.
pub const fn fabricate(n: u8) -> Ability {
    assert!(n <= FABRICATE_MOST, "fabricate runs from 0 to 5");
    Ability::triggered(&vellum_card::Trigger::ENTERS).effect(&FABRICATE_EFFECTS[n as usize])
}
