//! Predefined tokens more than one card creates, and the names of the tokens that another
//! card's scenarios or the rules library's name. Such a token's definition stays in the file of
//! the card that creates it.

use crate::Token;
use beryl_card::effect::build::{create_tokens, draw, gain_life, you};
use beryl_card::{
    Ability, Army, CardDef, Cost, CostPart, Effect, ManaColor, ManaCost, ManaSet, Subtype, card,
};

/// A token's name where the effect creating it gives none
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)): "If the spell or ability
/// doesn't specify the name of the token, its name is the same as its subtype(s) plus the word
/// 'Token.'"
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

/// Investigate ([CR 701.36a](https://yawgatog.com/resources/magic-rules/#R70136a)): "To
/// investigate means 'Create a Clue token.'" It lives here, not in `beryl_card`'s `phrases`,
/// because it names [`CLUE`], which `beryl_card` cannot see.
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

/// The 0/0 black Orc Army token created by amass Orcs.
pub static ORC_ARMY: CardDef = Token::OrcArmyToken.card();
/// The 0/0 black Zombie Army token created by amass Zombies.
pub static ZOMBIE_ARMY: CardDef = Token::ZombieArmyToken.card();
/// The 0/0 black Goblin Army token created by amass Goblins.
pub static GOBLIN_ARMY: CardDef = Token::GoblinArmyToken.card();

pub const ORCS: Army = Army::new(Subtype::Orc, &ORC_ARMY);
pub const ZOMBIES: Army = Army::new(Subtype::Zombie, &ZOMBIE_ARMY);
pub const GOBLINS: Army = Army::new(Subtype::Goblin, &GOBLIN_ARMY);
