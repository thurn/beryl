//! Predefined tokens more than one card creates, and the names of the tokens that another
//! card's scenarios or the rules library's name. Such a token's definition stays in the file of
//! the card that creates it.

use crate::{Token, TokenBack};
use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    add_counters, create_tapped_tokens, create_tokens, draw, gain_life, lose_life, scry, sequence,
    this, those, you,
};
use vellum_card::phrases::whenever_attacks;
use vellum_card::{
    Ability, Amount, Army, CardDef, Condition, Cost, CostPart, CounterKind, Effect, Filter,
    KeywordEffect, Keywords, LayerSpec, ManaColor, ManaCost, ManaSet, Modification, Objects,
    Players, Subtype, TargetSpec, Trigger, Types, Zone, card, card_with_shape,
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
pub const SHARK_TOKEN: &str = "Shark Token";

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

/// "When this Equipment enters, create [token], then attach this Equipment to it": the
/// triggered ability living weapon and job select stand for, given the steps that create the
/// token and attach this Equipment to it ([`attach_to_new_token_steps`]). A const fn cannot
/// make a static of its argument, so each token's steps are a static of their own. Batterskull,
/// Nettlecyst and Warrior's Sword have such an ability.
pub const fn attach_to_new_token(steps: &'static Effect) -> Ability {
    Ability::triggered(&vellum_card::Trigger::ENTERS).effect(steps)
}

/// The two steps of [`attach_to_new_token`]: one `token` is created, then this Equipment is
/// attached to it. Two tokens made by an effect such as Doubling Season's get the Equipment on
/// one of them.
pub const fn attach_to_new_token_steps(token: &'static CardDef) -> [Effect; 2] {
    [
        create_tokens(you(), token, 1),
        Effect::Attach {
            objects: this(),
            to: those(),
        },
    ]
}

/// Living weapon ([CR 702.92a](https://yawgatog.com/resources/magic-rules/#R70292a)): "Living
/// weapon is a triggered ability. 'Living weapon' means 'When this Equipment enters, create a 0/0
/// black Phyrexian Germ creature token, then attach this Equipment to it.'" It lives here, not in
/// `vellum_card`'s `phrases`, because it names [`PHYREXIAN_GERM`], which `vellum_card` cannot see.
/// Batterskull, Nettlecyst and Skinwing have it.
pub const fn living_weapon() -> Ability {
    attach_to_new_token(&LIVING_WEAPON)
}

static LIVING_WEAPON_STEPS: [Effect; 2] = attach_to_new_token_steps(&PHYREXIAN_GERM);
static LIVING_WEAPON: Effect = sequence(&LIVING_WEAPON_STEPS);

// Token printings as made by: Warrior's Sword

/// The 1/1 colorless Hero creature token that job select creates. The store has a 3/2 white
/// Hero token with vigilance too, so the line above chooses the printing job select's cards
/// link.
pub static HERO: CardDef = Token::HeroToken.card();

/// The Hero token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const HERO_TOKEN: &str = "Hero Token";

/// Job select ([CR 702.182a](https://yawgatog.com/resources/magic-rules/#R702182a)): "Job select
/// is a triggered ability. 'Job select' means 'When this Equipment enters, create a 1/1
/// colorless Hero creature token, then attach this Equipment to it.'" Warrior's Sword, Black
/// Mage's Rod and Bard's Bow have it.
pub const fn job_select() -> Ability {
    attach_to_new_token(&JOB_SELECT)
}

static JOB_SELECT_STEPS: [Effect; 2] = attach_to_new_token_steps(&HERO);
static JOB_SELECT: Effect = sequence(&JOB_SELECT_STEPS);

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

/// The Incubator token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const INCUBATOR_TOKEN: &str = "Incubator Token";

/// The predefined Incubator token
/// ([CR 111.10i](https://yawgatog.com/resources/magic-rules/#R11110i)): "An Incubator token is a
/// double-faced token. Its front face is a colorless Incubator artifact with “{2}: Transform
/// this token.” Its back face is a 0/0 colorless Phyrexian artifact creature named Phyrexian
/// Token." Transforming it keeps its counters, which a Phyrexian made by incubating 0 lacks, so
/// it dies as a 0/0.
pub static INCUBATOR: CardDef = card_with_shape(
    INCUBATOR_TOKEN,
    Shape::Transforming,
    &[
        Token::IncubatorToken.abilities(&[Ability::activated(Cost::mana(ManaCost::generic(2)))
            .effect(&Effect::Transform(Objects::This))]),
        TokenBack::IncubatorToken,
    ],
);

/// Incubate ([`KeywordEffect::Incubate`]): "Incubate N" creates an [`INCUBATOR`] with N +1/+1
/// counters on it, as "Incubate 2." (Blighted Burgeoning) or "Incubate X, where X is the number
/// of creatures exiled this way." (Sunfall) say. A const fn cannot make a static of its
/// argument, so the card's definition takes a reference to what this returns:
/// `Effect::Keyword(&incubate(Amount::Fixed(2)))`. It lives here, not in `vellum_card`'s
/// `phrases`, because it names [`INCUBATOR`], which `vellum_card` cannot see.
pub const fn incubate(count: Amount) -> KeywordEffect {
    KeywordEffect::Incubate {
        player: Players::You,
        count,
        token: &INCUBATOR,
    }
}

/// "Create a [Role] token attached to [object]" ([`KeywordEffect::CreateAttached`]), as "Create
/// a Monster Role token attached to it." (Monstrous Rage) or "create a Cursed Role token attached
/// to target creature" (Cursed Courtier, Charmed Clothier) say. The card's definition takes a
/// reference to what this returns: `Effect::Keyword(&create_role(&MONSTER_ROLE, target()))`.
pub const fn create_role(role: &'static CardDef, to: Objects) -> KeywordEffect {
    KeywordEffect::CreateAttached {
        player: Players::You,
        token: role,
        to,
    }
}

/// A Role's "Enchant creature": the enchant ability is the target of its spell ability, which a
/// token, never cast, keeps only to say what it may enchant (see CR 303.4f).
const ENCHANT_CREATURE: Ability = Ability::spell().target(&TargetSpec::creature());

/// What a Role's static ability does to the creature it enchants.
const fn enchanted(modifications: &'static [Modification]) -> LayerSpec {
    LayerSpec {
        affected: Objects::AttachedTo,
        condition: None,
        modifications,
    }
}

/// The Cursed Role token
/// ([CR 111.10j](https://yawgatog.com/resources/magic-rules/#R11110j)): "A Cursed Role token is a
/// colorless Aura Role enchantment token named Cursed with enchant creature and “Enchanted
/// creature has base power and toughness 1/1.”"
pub static CURSED_ROLE: CardDef = Token::Cursed
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[Modification::SetBasePt(
            &Amount::Fixed(1),
            &Amount::Fixed(1),
        )])),
    ])
    .card();

/// The Monster Role token
/// ([CR 111.10k](https://yawgatog.com/resources/magic-rules/#R11110k)): "A Monster Role token is a
/// colorless Aura Role enchantment token named Monster with enchant creature and “Enchanted
/// creature gets +1/+1 and has trample.”"
pub static MONSTER_ROLE: CardDef = Token::Monster
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[
            Modification::ModifyPt(1, 1),
            Modification::AddKeywords(Keywords::TRAMPLE),
        ])),
    ])
    .card();

/// The Sorcerer Role token
/// ([CR 111.10n](https://yawgatog.com/resources/magic-rules/#R11110n)): "A Sorcerer Role token is
/// a colorless Aura Role enchantment token named Sorcerer with enchant creature and “Enchanted
/// creature gets +1/+1 and has ‘Whenever this creature attacks, scry 1.’”"
pub static SORCERER_ROLE: CardDef = Token::Sorcerer
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[
            Modification::ModifyPt(1, 1),
            Modification::grant(0),
        ])),
    ])
    .grants(&[whenever_attacks(&scry(you(), 1))])
    .card();

/// The enchantments "you control", counted by the Virtuous Role's ability.
static ENCHANTMENTS_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[
        Filter::Types(Types::ENCHANTMENT),
        Filter::Whose(&Players::You),
    ]),
});

/// The Virtuous Role token
/// ([CR 111.10p](https://yawgatog.com/resources/magic-rules/#R11110p)): "A Virtuous Role token is
/// a colorless Aura Role enchantment token named Virtuous with enchant creature and “Enchanted
/// creature gets +1/+1 for each enchantment you control.”" The Role counts itself.
pub static VIRTUOUS_ROLE: CardDef = Token::Virtuous
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[Modification::ModifyPtBy(
            &ENCHANTMENTS_YOU_CONTROL,
            &ENCHANTMENTS_YOU_CONTROL,
        )])),
    ])
    .card();

/// The Wicked Role token
/// ([CR 111.10q](https://yawgatog.com/resources/magic-rules/#R11110q)): "A Wicked Role token is a
/// colorless Aura Role enchantment token named Wicked with enchant creature, “Enchanted
/// creature gets +1/+1,” and “When this token is put into a graveyard from the battlefield,
/// each opponent loses 1 life.”"
pub static WICKED_ROLE: CardDef = Token::Wicked
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[Modification::ModifyPt(1, 1)])),
        Ability::triggered(&Trigger::DIES).effect(&lose_life(Players::EachOpponent, 1)),
    ])
    .card();

/// "If its toughness is 3 or less", the Young Hero Role's intervening "if".
static TOUGHNESS_AT_MOST_3: Condition = Condition::Is(Objects::This, Filter::ToughnessAtMost(3));

/// The Young Hero Role token
/// ([CR 111.10r](https://yawgatog.com/resources/magic-rules/#R11110r)): "A Young Hero Role token is
/// a colorless Aura Role enchantment token named Young Hero with enchant creature and “Enchanted
/// creature has ‘Whenever this creature attacks, if its toughness is 3 or less, put a +1/+1
/// counter on it.’”"
pub static YOUNG_HERO_ROLE: CardDef = Token::YoungHero
    .abilities(&[
        ENCHANT_CREATURE,
        Ability::static_ability(&enchanted(&[Modification::grant(0)])),
    ])
    .grants(&[Ability::triggered(&Trigger::ATTACKS)
        .only_if(&TOUGHNESS_AT_MOST_3)
        .effect(&add_counters(this(), CounterKind::PlusOne, 1))])
    .card();

// Token printings as made by: Into the Flood Maw

/// The Fish token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const FISH_TOKEN: &str = "Fish Token";

/// The 1/1 blue Fish creature token "Gift a tapped Fish" gives (see CR 702.174f).
pub static FISH: CardDef = Token::FishToken.card();

// Token printings as made by: Octomancer

/// The Octopus token's name: its subtype plus the word "Token"
/// ([CR 111.4](https://yawgatog.com/resources/magic-rules/#R1114)).
pub const OCTOPUS_TOKEN: &str = "Octopus Token";

/// The 8/8 blue Octopus creature token "Gift an Octopus" gives (see CR 702.174i).
pub static OCTOPUS: CardDef = Token::OctopusToken.card();

/// "Gift a card" ([CR 702.174e]): "the effect is “The chosen player draws a card.”" The
/// effect of [`Ability::gift_enters`] or [`Effect::gift_promised`], as Scrapshooter's and
/// Wear Down's.
///
/// [CR 702.174e]: https://yawgatog.com/resources/magic-rules/#R702174e
pub static GIFT_A_CARD: Effect = draw(Players::GiftRecipient, 1);

/// "Gift a Food" ([CR 702.174d]): "the effect is “The chosen player creates a Food token.”"
/// Crumb and Get It's and Valley Rally's.
///
/// [CR 702.174d]: https://yawgatog.com/resources/magic-rules/#R702174d
pub static GIFT_A_FOOD: Effect = create_tokens(Players::GiftRecipient, &FOOD, 1);

/// "Gift a tapped Fish" ([CR 702.174f]): "the effect is “The chosen player creates a tapped
/// 1/1 blue Fish creature token.”" Into the Flood Maw's and Starforged Sword's.
///
/// [CR 702.174f]: https://yawgatog.com/resources/magic-rules/#R702174f
pub static GIFT_A_TAPPED_FISH: Effect = create_tapped_tokens(Players::GiftRecipient, &FISH, 1);

/// "Gift an extra turn" ([CR 702.174g]): "the effect is “The chosen player takes an extra turn
/// after this one.”" Perch Protection's.
///
/// [CR 702.174g]: https://yawgatog.com/resources/magic-rules/#R702174g
pub static GIFT_AN_EXTRA_TURN: Effect = Effect::ExtraTurn(Players::GiftRecipient, None);

/// "Gift a Treasure" ([CR 702.174h]): "the effect is “The chosen player creates a Treasure
/// token.”" Blooming Blast's and Bilbo's Gambit's.
///
/// [CR 702.174h]: https://yawgatog.com/resources/magic-rules/#R702174h
pub static GIFT_A_TREASURE: Effect = create_tokens(Players::GiftRecipient, &TREASURE, 1);

/// "Gift an Octopus" ([CR 702.174i]): "the effect is “The chosen player creates an 8/8 blue
/// Octopus creature token.”" Octomancer's.
///
/// [CR 702.174i]: https://yawgatog.com/resources/magic-rules/#R702174i
pub static GIFT_AN_OCTOPUS: Effect = create_tokens(Players::GiftRecipient, &OCTOPUS, 1);

// Token printings as made by: Shark Typhoon

/// The blue Shark creature token with flying that Shark Typhoon creates X/X
/// ([`vellum_card::Effect::CreateSizedTokens`]): its power and toughness are each the X it was
/// created with ([`Ability::sized_by_x`]). Other cards that create an X/X Shark, such as
/// Shark Typhoon's Commander printings, share it.
pub static SHARK: CardDef = Token::SharkToken
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::sized_by_x()])
    .card();
