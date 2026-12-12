//! The characteristics a face has besides its cost and abilities: card types, supertypes,
//! subtypes, colors and keyword abilities, each a bit set.

macro_rules! bitset {
    ($(#[$meta:meta])* $name:ident($repr:ty) { $($(#[$fmeta:meta])* $flag:ident = $bit:expr),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub struct $name(pub $repr);

        impl $name {
            pub const NONE: $name = $name(0);
            $($(#[$fmeta])* pub const $flag: $name = $name(1 << $bit);)*

            /// Every member with the name of its constant, in the order written, so that a
            /// tool can name each member ([`crate::render`]) and a new member is named the
            /// moment it is added: `FIRST_STRIKE` is "first strike".
            pub const NAMED: &[($name, &str)] = &[$(($name::$flag, stringify!($flag))),*];

            #[must_use]
            pub const fn union(self, other: $name) -> $name {
                $name(self.0 | other.0)
            }

            pub fn contains(self, other: $name) -> bool {
                self.0 & other.0 == other.0
            }

            pub fn intersects(self, other: $name) -> bool {
                self.0 & other.0 != 0
            }

            /// Whether it has no member: a colorless object's colors.
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// The members of `self` not in `other`.
            #[must_use]
            pub const fn minus(self, other: $name) -> $name {
                $name(self.0 & !other.0)
            }
        }
    };
}

bitset! {
    /// Card types ([CR 300.1](https://yawgatog.com/resources/magic-rules/#R3001)), those the
    /// pool's cards have: a test holds them to the catalogs and every pool card's type line
    /// (`vellum_card_build`'s `printed::TYPES`). The low byte holds every type a permanent can
    /// have, so a permanent's types fit a byte
    /// ([CR 110.4](https://yawgatog.com/resources/magic-rules/#R1104)): "There are six
    /// permanent types: artifact, battle, creature, enchantment, land, and planeswalker.
    /// Instant and sorcery cards can't enter the battlefield and thus can't be permanents.
    /// Some kindred cards can enter the battlefield and some can't".
    Types(u16) {
        ARTIFACT = 0,
        BATTLE = 1,
        CREATURE = 2,
        ENCHANTMENT = 3,
        KINDRED = 4,
        LAND = 5,
        PLANESWALKER = 6,
        INSTANT = 8,
        SORCERY = 9,
        CONSPIRACY = 10,
        DUNGEON = 11,
    }
}

impl Types {
    /// The six types a permanent card may have (see CR 110.4).
    pub const PERMANENT: Types = Types::ARTIFACT
        .union(Types::BATTLE)
        .union(Types::CREATURE)
        .union(Types::ENCHANTMENT)
        .union(Types::LAND)
        .union(Types::PLANESWALKER);

    /// The five types a nonland permanent card may have, as Six's "nonland permanent cards in
    /// your graveyard" and Wrenn and Six's emblem read them (see CR 110.4).
    pub const NONLAND_PERMANENT: Types = Types::ARTIFACT
        .union(Types::BATTLE)
        .union(Types::CREATURE)
        .union(Types::ENCHANTMENT)
        .union(Types::PLANESWALKER);
}

/// Assigns one distinct card type to each card added to a choice.
#[derive(Clone, Copy, Debug, Default)]
pub struct DistinctTypes {
    assigned: [Types; u16::BITS as usize],
}

impl DistinctTypes {
    /// Adds a card if the assignment can include it. Earlier cards may change types.
    pub fn try_add(&mut self, types: Types) -> bool {
        let mut tried = Types::NONE;
        self.assign(types, &mut tried)
    }

    /// Whether the assignment can include another card of these types.
    pub fn accepts(mut self, types: Types) -> bool {
        self.try_add(types)
    }

    fn assign(&mut self, types: Types, tried: &mut Types) -> bool {
        loop {
            let untried = types.minus(*tried);
            if untried == Types::NONE {
                return false;
            }
            let index = untried.0.trailing_zeros() as usize;
            *tried = tried.union(Types(1 << index));
            let previous = self.assigned[index];
            // Free an occupied type by finding a new type for its current card.
            if previous == Types::NONE || self.assign(previous, tried) {
                self.assigned[index] = types;
                return true;
            }
        }
    }
}

bitset! {
    /// Supertypes ([CR 205.4a](https://yawgatog.com/resources/magic-rules/#R2054a)), those the
    /// pool's cards have, held to them as [`Types`] is.
    Supertypes(u8) {
        BASIC = 0,
        LEGENDARY = 1,
        SNOW = 2,
        WORLD = 3,
    }
}

bitset! {
    /// Colors ([CR 105.1](https://yawgatog.com/resources/magic-rules/#R1051)): "There are five
    /// colors in the Magic game: white, blue, black, red, and green."
    Colors(u8) {
        WHITE = 0,
        BLUE = 1,
        BLACK = 2,
        RED = 3,
        GREEN = 4,
    }
}

impl Colors {
    /// Each of the five colors alone, in the rules' order
    /// ([CR 105.1](https://yawgatog.com/resources/magic-rules/#R1051)): "There are five colors
    /// in the Magic game: white, blue, black, red, and green." The one list a choice of a color
    /// offers, by place: a prompt's candidate `n` is `EACH[n]`.
    pub const EACH: [Colors; 5] = [
        Colors::WHITE,
        Colors::BLUE,
        Colors::BLACK,
        Colors::RED,
        Colors::GREEN,
    ];

    /// Each color's name, as `EACH` lists them.
    pub const NAMES: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];
}

bitset! {
    /// Keyword abilities, one bit each. The cards that need them add them.
    Keywords(u64) {
        /// [CR 702.7a](https://yawgatog.com/resources/magic-rules/#R7027a): "First strike is
        /// a static ability that modifies the rules for the combat damage step."
        FIRST_STRIKE = 0,
        /// [CR 702.4a](https://yawgatog.com/resources/magic-rules/#R7024a): "Double strike is
        /// a static ability that modifies the rules for the combat damage step."
        DOUBLE_STRIKE = 15,
        /// [CR 702.22a](https://yawgatog.com/resources/magic-rules/#R70222a): "Banding is
        /// a static ability that modifies the rules for combat."
        BANDING = 21,
        SHADOW = 31,
        /// [CR 702.131a](https://yawgatog.com/resources/magic-rules/#R702131a): "Ascend on an
        /// instant or sorcery spell represents a spell ability."
        ASCEND = 32,
        /// [CR 702.111b](https://yawgatog.com/resources/magic-rules/#R702111b): "A creature
        /// with menace can’t be blocked except by two or more creatures."
        MENACE = 22,
        /// [CR 702.9b](https://yawgatog.com/resources/magic-rules/#R7029b): "A creature with
        /// flying can't be blocked except by creatures with flying and/or reach."
        FLYING = 8,
        /// [CR 702.17b](https://yawgatog.com/resources/magic-rules/#R70217b): "A creature
        /// with flying can't be blocked except by creatures with flying and/or reach."
        REACH = 9,
        /// [CR 702.20b](https://yawgatog.com/resources/magic-rules/#R70220b): "Attacking
        /// doesn't cause creatures with vigilance to tap."
        VIGILANCE = 10,
        /// [CR 702.8a](https://yawgatog.com/resources/magic-rules/#R7028a): "'Flash' means
        /// 'You may play this card any time you could cast an instant.'"
        FLASH = 1,
        /// [CR 702.10b](https://yawgatog.com/resources/magic-rules/#R70210b): "If a creature
        /// has haste, it can attack even if it hasn't been controlled by its controller
        /// continuously since their most recent turn began."
        /// [CR 702.10c](https://yawgatog.com/resources/magic-rules/#R70210c) says the same of
        /// its activated abilities whose cost includes the tap symbol or the untap symbol.
        HASTE = 2,
        /// [CR 702.66a](https://yawgatog.com/resources/magic-rules/#R70266a): "Delve is a
        /// static ability that functions while the spell with delve is on the stack. 'Delve'
        /// means 'For each generic mana in this spell's total cost, you may exile a card from
        /// your graveyard rather than pay that mana.'"
        DELVE = 3,
        /// [CR 702.51a](https://yawgatog.com/resources/magic-rules/#R70251a): "Convoke is a
        /// static ability that functions while the spell with convoke is on the stack.
        /// 'Convoke' means 'For each colored mana in this spell's total cost, you may tap an
        /// untapped creature of that color you control rather than pay that mana. For each
        /// generic mana in this spell's total cost, you may tap an untapped creature you
        /// control rather than pay that mana.'"
        CONVOKE = 4,
        /// [CR 702.126a](https://yawgatog.com/resources/magic-rules/#R702126a): "Improvise is
        /// a static ability that functions while the spell with improvise is on the stack.
        /// 'Improvise' means 'For each generic mana in this spell's total cost, you may tap an
        /// untapped artifact you control rather than pay that mana.'"
        IMPROVISE = 5,
        /// [CR 702.19b](https://yawgatog.com/resources/magic-rules/#R70219b): "The
        /// controller of an attacking creature with trample first assigns damage to the
        /// creature(s) blocking it. Once all those blocking creatures are assigned lethal
        /// damage, any excess damage is assigned as its controller chooses among those
        /// blocking creatures and the player, planeswalker, or battle the creature is
        /// attacking."
        TRAMPLE = 11,
        /// [CR 702.15b](https://yawgatog.com/resources/magic-rules/#R70215b): "Damage dealt by
        /// a source with lifelink causes that source's controller, or its owner if it has no
        /// controller, to gain that much life (in addition to any other results that damage
        /// causes)."
        LIFELINK = 12,
        /// [CR 702.2a](https://yawgatog.com/resources/magic-rules/#R7022a): "Deathtouch is a
        /// static ability."
        DEATHTOUCH = 23,
        /// [CR 702.12b](https://yawgatog.com/resources/magic-rules/#R70212b): "A permanent
        /// with indestructible can't be destroyed. Such permanents aren't destroyed by lethal
        /// damage, and they ignore the state-based action that checks for lethal damage (see
        /// rule 704.5g)."
        INDESTRUCTIBLE = 13,
        /// [CR 702.73a](https://yawgatog.com/resources/magic-rules/#R70273a): "Changeling is a
        /// characteristic-defining ability. 'Changeling' means 'This object is every creature
        /// type.'" The bit only shows the keyword in the rules text. What it does is in the
        /// face's printed subtypes, which `vellum_card_build` makes every creature type for a
        /// face whose Oracle text has changeling. An effect that grants this bit alone would
        /// change no creature type.
        CHANGELING = 14,
        /// Landwalk for each basic land type, a bit each
        /// ([CR 702.14c](https://yawgatog.com/resources/magic-rules/#R70214c)): "A creature
        /// with landwalk can't be blocked as long as the defending player controls at least
        /// one land with the specified land type (as in “islandwalk”)". [`Keywords::LANDWALK`]
        /// names the land type of each.
        PLAINSWALK = 16,
        ISLANDWALK = 17,
        SWAMPWALK = 18,
        MOUNTAINWALK = 19,
        FORESTWALK = 20,
        /// The intrinsic mana ability of each basic land type, a bit each, in the order of
        /// the mana it makes, W, U, B, R, G ([CR 305.6]): "An object with the land card type
        /// and a basic land type has the intrinsic ability '{T}: Add [mana symbol],' even if
        /// the text box doesn't actually contain that text or the object has no text box." No
        /// face names one: the layers give a land the ability of each basic land type it has
        /// and its face does not already write out ([`BasicLandTypes::mana`]), and an effect
        /// that removes all abilities removes it with the rest.
        ///
        /// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
        PLAINS_MANA = 24,
        ISLAND_MANA = 25,
        SWAMP_MANA = 26,
        MOUNTAIN_MANA = 27,
        FOREST_MANA = 28,
        /// [CR 702.18a](https://yawgatog.com/resources/magic-rules/#R70218a): “This permanent
        /// or player can’t be the target of spells or abilities.”
        SHROUD = 29,
        /// [CR 702.11b](https://yawgatog.com/resources/magic-rules/#R70211b): "“Hexproof” on
        /// a permanent means “This permanent can’t be the target of spells or abilities your
        /// opponents control.”"
        HEXPROOF = 6,
        /// [CR 702.114a](https://yawgatog.com/resources/magic-rules/#R702114a): "Devoid is a
        /// characteristic-defining ability. 'Devoid' means 'This object is colorless.'"
        DEVOID = 30,
        /// A variant of hexproof that only applies to white spells and sources (CR 702.11d).
        HEXPROOF_FROM_WHITE = 33,
        HEXPROOF_FROM_BLUE = 34,
        HEXPROOF_FROM_BLACK = 35,
        HEXPROOF_FROM_RED = 36,
        HEXPROOF_FROM_GREEN = 37,
        /// [CR 702.25a](https://yawgatog.com/resources/magic-rules/#R70225a): "'Flanking'
        /// means 'Whenever this creature becomes blocked by a creature without flanking, the
        /// blocking creature gets -1/-1 until end of turn.'" The bit answers "a creature
        /// without flanking"; the trigger is [`crate::Ability::flanking`], which a face with
        /// the bit also lists.
        FLANKING = 43,
        /// [CR 702.3b](https://yawgatog.com/resources/magic-rules/#R7023b): "A creature with
        /// defender can't attack."
        DEFENDER = 38,
        /// [CR 702.36b](https://yawgatog.com/resources/magic-rules/#R70236b): "A creature with
        /// fear can't be blocked except by artifact creatures and/or black creatures."
        FEAR = 39,
        /// [CR 702.13b](https://yawgatog.com/resources/magic-rules/#R70213b): "A creature with
        /// intimidate can't be blocked except by artifact creatures and/or creatures that
        /// share a color with it."
        INTIMIDATE = 40,
        /// [CR 702.118b](https://yawgatog.com/resources/magic-rules/#R702118b): "A creature
        /// with skulk can't be blocked by creatures with greater power."
        SKULK = 41,
        /// [CR 702.31b](https://yawgatog.com/resources/magic-rules/#R70231b): "A creature with
        /// horsemanship can't be blocked by creatures without horsemanship. A creature with
        /// horsemanship can block a creature with or without horsemanship."
        HORSEMANSHIP = 42,
        /// [CR 702.90b](https://yawgatog.com/resources/magic-rules/#R70290b): "Damage dealt to
        /// a player by a source with infect doesn’t cause that player to lose life. Rather, it
        /// causes that source’s controller to give the player that many poison counters. See
        /// rule 120.3." [CR 702.90c](https://yawgatog.com/resources/magic-rules/#R70290c):
        /// "Damage dealt to a creature by a source with infect isn’t marked on that creature.
        /// Rather, it causes that source’s controller to put that many -1/-1 counters on that
        /// creature. See rule 120.3."
        INFECT = 44,
        /// [CR 702.80a](https://yawgatog.com/resources/magic-rules/#R70280a): "Wither is a
        /// static ability. Damage dealt to a creature by a source with wither isn’t marked on
        /// that creature. Rather, it causes that source’s controller to put that many -1/-1
        /// counters on that creature. See rule 120.3."
        WITHER = 45,
    }
}

impl Keywords {
    /// The keywords that turn damage to a creature into -1/-1 counters (see CR 120.3d).
    pub const DAMAGE_AS_COUNTERS: Keywords = Keywords::INFECT.union(Keywords::WITHER);
}

/// Where the intrinsic mana abilities start among [`Keywords`]' bits.
const INTRINSIC_MANA_SHIFT: u32 = 24;

impl Keywords {
    /// Whether a card or permanent has all the named abilities. A card with a color
    /// variant of hexproof also matches a search for hexproof (CR 702.11e).
    pub fn matches(self, required: Keywords) -> bool {
        self.contains(required)
            || (required.contains(Self::HEXPROOF)
                && !self.hexproof_colors().is_empty()
                && self.contains(required.minus(Self::HEXPROOF)))
    }

    /// The hexproof abilities for these colors, in the same order as the bits of `Colors`.
    pub const fn hexproof_from(colors: Colors) -> Keywords {
        Keywords(((colors.0 & 0x1f) as u64) << 33)
    }

    /// The colors this set of keywords gives hexproof from.
    pub const fn hexproof_colors(self) -> Colors {
        Colors(((self.0 >> 33) & 0x1f) as u8)
    }

    /// A color defined by the object's copiable keyword abilities. A keyword granted in
    /// layer 6 is too late to define a color in layer 5 (see CR 613.1e, CR 613.1f).
    pub const fn color_definition(self) -> Option<Colors> {
        if self.0 & Self::DEVOID.0 != 0 {
            Some(Colors::NONE)
        } else {
            None
        }
    }

    /// The object's colors once its characteristic-defining keyword abilities apply.
    pub const fn define_colors(self, colors: Colors) -> Colors {
        match self.color_definition() {
            Some(defined) => defined,
            None => colors,
        }
    }

    /// Every intrinsic mana ability of a basic land type ([`Keywords::PLAINS_MANA`]).
    pub const INTRINSIC_MANA: Keywords = BasicLandTypes::ALL.mana();

    /// The kinds of mana the intrinsic mana abilities among `self` make, a bit per
    /// [`crate::ManaColor`] in its order: each makes one mana of its kind ([CR 305.6]).
    ///
    /// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
    pub const fn intrinsic_mana(self) -> u8 {
        (self.0 >> INTRINSIC_MANA_SHIFT).to_le_bytes()[0] & 0x1f
    }
}

bitset! {
    /// The basic land types ([CR 205.3i](https://yawgatog.com/resources/magic-rules/#R2053i)):
    /// "Of that list, Forest, Island, Mountain, Plains, and Swamp are the basic land types."
    /// In the order of the mana each one's intrinsic ability makes, W, U, B, R, G.
    BasicLandTypes(u8) {
        PLAINS = 0,
        ISLAND = 1,
        SWAMP = 2,
        MOUNTAIN = 3,
        FOREST = 4,
    }
}

impl BasicLandTypes {
    /// All five.
    pub const ALL: BasicLandTypes = BasicLandTypes(0x1f);

    /// Each basic land type with its subtype, in the set's order.
    pub const SUBTYPES: [(BasicLandTypes, Subtype); 5] = [
        (BasicLandTypes::PLAINS, Subtype::Plains),
        (BasicLandTypes::ISLAND, Subtype::Island),
        (BasicLandTypes::SWAMP, Subtype::Swamp),
        (BasicLandTypes::MOUNTAIN, Subtype::Mountain),
        (BasicLandTypes::FOREST, Subtype::Forest),
    ];

    /// The intrinsic mana ability of each type in the set ([`Keywords::PLAINS_MANA`]).
    pub const fn mana(self) -> Keywords {
        Keywords((self.0 as u64) << INTRINSIC_MANA_SHIFT)
    }

    /// The basic land types among `subtypes`.
    pub fn of(subtypes: Subtypes) -> BasicLandTypes {
        let mut set = BasicLandTypes::NONE;
        for (types, subtype) in BasicLandTypes::SUBTYPES {
            if subtypes.contains(subtype) {
                set = set.union(types);
            }
        }
        set
    }

    /// The basic land type of `subtype`, if it is one.
    pub fn of_subtype(subtype: Subtype) -> Option<BasicLandTypes> {
        BasicLandTypes::SUBTYPES
            .iter()
            .find(|&&(_, s)| s == subtype)
            .map(|&(types, _)| types)
    }

    /// The subtypes in the set, in its order.
    pub fn subtypes(self) -> impl Iterator<Item = Subtype> {
        BasicLandTypes::SUBTYPES
            .into_iter()
            .filter(move |&(types, _)| self.contains(types))
            .map(|(_, subtype)| subtype)
    }
}

impl Keywords {
    /// Each landwalk keyword with the land subtype it names
    /// ([CR 702.14a](https://yawgatog.com/resources/magic-rules/#R70214a)): "Landwalk is a
    /// generic term that appears within an object's rules text as “[type]walk,” where [type]
    /// is usually a land type". Those for the basic land types are all the engine has.
    pub const LANDWALK: [(Keywords, Subtype); 5] = [
        (Keywords::PLAINSWALK, Subtype::Plains),
        (Keywords::ISLANDWALK, Subtype::Island),
        (Keywords::SWAMPWALK, Subtype::Swamp),
        (Keywords::MOUNTAINWALK, Subtype::Mountain),
        (Keywords::FORESTWALK, Subtype::Forest),
    ];

    /// Every landwalk keyword.
    pub const ANY_LANDWALK: Keywords = Keywords::PLAINSWALK
        .union(Keywords::ISLANDWALK)
        .union(Keywords::SWAMPWALK)
        .union(Keywords::MOUNTAINWALK)
        .union(Keywords::FORESTWALK);

    /// The attacker's keywords that limit which creatures may block it, besides flying and
    /// shadow: landwalk, fear, intimidate, skulk and horsemanship. `can_block` tests an attacker
    /// against this set with one AND before it reads anything else, as it tested landwalk alone.
    pub const LIMITS_BLOCKERS: Keywords = Keywords::ANY_LANDWALK
        .union(Keywords::FEAR)
        .union(Keywords::INTIMIDATE)
        .union(Keywords::SKULK)
        .union(Keywords::HORSEMANSHIP);

    /// The keywords whose rules run in the attack and block declarations: defender, which
    /// keeps a creature from attacking, and the blocking restrictions of fear, intimidate,
    /// skulk and horsemanship.
    pub const DECLARATION_RULES: Keywords = Keywords::DEFENDER
        .union(Keywords::FEAR)
        .union(Keywords::INTIMIDATE)
        .union(Keywords::SKULK)
        .union(Keywords::HORSEMANSHIP);

    /// The land subtypes the landwalk keywords among `self` name.
    pub fn landwalk(self) -> Subtypes {
        let mut set = Subtypes::NONE;
        for (keyword, subtype) in Self::LANDWALK {
            if self.contains(keyword) {
                set = set.union(Subtypes::of(&[subtype]));
            }
        }
        set
    }
}

include!(concat!(env!("OUT_DIR"), "/subtypes.rs"));

impl Subtype {
    /// The position of this subtype in [`Self::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A set of [`Subtype`]s, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Subtypes(pub [u64; SUBTYPE_WORDS]);

impl Subtypes {
    pub const NONE: Subtypes = Subtypes([0; SUBTYPE_WORDS]);

    pub const fn of(subtypes: &[Subtype]) -> Subtypes {
        let mut bits = [0; SUBTYPE_WORDS];
        let mut i = 0;
        while i < subtypes.len() {
            let s = subtypes[i].index();
            bits[s >> 6] |= 1 << (s & 63);
            i += 1;
        }
        Subtypes(bits)
    }

    /// Every subtype of a card type. `Subtypes::every(Types::CREATURE)` is what a changeling
    /// is ([CR 702.73a](https://yawgatog.com/resources/magic-rules/#R70273a)): "Changeling is
    /// a characteristic-defining ability. “Changeling” means “This object is every creature
    /// type.”"
    pub const fn every(card_type: Types) -> Subtypes {
        let mut bits = [0; SUBTYPE_WORDS];
        let mut i = 0;
        while i < Subtype::ALL.len() {
            if Subtype::ALL[i].card_type().0 & card_type.0 != 0 {
                bits[i >> 6] |= 1 << (i & 63);
            }
            i += 1;
        }
        Subtypes(bits)
    }

    /// The subtypes in either set.
    #[must_use]
    pub const fn union(self, other: Subtypes) -> Subtypes {
        let mut bits = self.0;
        let mut i = 0;
        while i < SUBTYPE_WORDS {
            bits[i] |= other.0[i];
            i += 1;
        }
        Subtypes(bits)
    }

    /// Whether every subtype of `other` is in the set.
    pub fn contains_all(self, other: Subtypes) -> bool {
        self.0.iter().zip(other.0).all(|(a, b)| a & b == b)
    }

    /// The subtypes in the set but not in `other`.
    #[must_use]
    pub fn minus(self, other: Subtypes) -> Subtypes {
        let mut bits = self.0;
        for (a, b) in bits.iter_mut().zip(other.0) {
            *a &= !b;
        }
        Subtypes(bits)
    }

    pub const fn contains(self, subtype: Subtype) -> bool {
        let s = subtype.index();
        self.0[s >> 6] & (1 << (s & 63)) != 0
    }

    #[must_use]
    pub fn with(self, subtype: Subtype) -> Subtypes {
        let mut bits = self.0;
        let s = subtype.index();
        bits[s >> 6] |= 1 << (s & 63);
        Subtypes(bits)
    }

    /// The subtypes in the set, in [`Subtype`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Subtype> {
        self.0.into_iter().enumerate().flat_map(|(word, mut bits)| {
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let bit =
                    usize::try_from(bits.trailing_zeros()).expect("a bit index fits in usize");
                bits &= bits - 1;
                Some(Subtype::ALL[word * 64 + bit])
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Subtype, Subtypes, Types};

    /// A set lists what was put in it, in order, across words.
    #[test]
    fn a_set_lists_its_members() {
        let last = Subtype::ALL[Subtype::ALL.len() - 1];
        let set = Subtypes::of(&[last, Subtype::Island, Subtype::Plains]);
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            vec![Subtype::Island, Subtype::Plains, last]
        );
        assert!(set.contains(last) && !set.contains(Subtype::Aura));
    }

    /// CR 205.3m: creatures and kindreds share the creature types, and a changeling has
    /// every one of them and nothing else (CR 702.73a).
    #[test]
    fn every_creature_type() {
        let every = Subtypes::every(Types::CREATURE);
        assert!(every.contains(Subtype::TimeLord) && every.contains(Subtype::Human));
        assert!(!every.contains(Subtype::Island) && !every.contains(Subtype::Jace));
        assert!(Subtype::Human.card_type().contains(Types::KINDRED));
        assert_eq!(
            every.iter().count(),
            Subtype::ALL
                .iter()
                .filter(|s| s.card_type().intersects(Types::CREATURE))
                .count()
        );
        assert_eq!(Subtype::TimeLord.name(), "Time Lord");
        assert_eq!(Subtype::Treasure.card_type(), Types::ARTIFACT);
        assert_eq!(
            Subtype::Lesson.card_type(),
            Types::INSTANT.union(Types::SORCERY)
        );
    }
}
