//! What the rollout policy knows about each card of a game (architecture §19.1, decision
//! D21): a value and a few flags of card knowledge, each flag derived from what the card's
//! definition says its abilities do. [`Knowledge::Estimate`] estimates every
//! value from the definition ([`crate::estimate`]); [`Knowledge::Tuned`] takes hand-tuned
//! values for the supported decks from the per-deck overlay ([`crate::overlay`]). Built once per game, indexed by game-table
//! index (§6.4), so a decision reads it with one load.

use vellum_engine::card::{
    Ability, AbilityKind, Behavior, CardDef, CardShape, Condition, Duration, Effect, Face,
    Keywords, Modification, Objects, Players, SpecIx, TriggerEvent, Types,
};
use vellum_engine::query::DefinitionKey;
use vellum_engine::{CardId, CardIx, GameTable, LargeCardIx, Zone};

use crate::estimate::estimate;
use crate::overlay;

/// One card's entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardInfo {
    pub value: i16,
    pub wheel: bool,
    /// Bit `i`: ability `i` of the front face, a spell ability, can end the turn
    /// ([`Effect::ends_turn`]).
    pub ends_turn: u8,
    pub never_cast: bool,
    /// Bit `i`: ability `i` of the front face targets to help its controller.
    pub friendly: u8,
    /// Bit `i`: never activate ability `i` of the front face.
    pub never: u8,
    /// Bit `i`: ability `i` of the front face draws its controller cards. In the shared-deck
    /// format they come from the library both players draw from, which the policy's
    /// `may_draw` allows for.
    pub draws: u8,
    /// Bit `i`: all ability `i` of the front face does is return its first target to its
    /// owner's hand ([`Effect::only_returns_target_to_hand`]).
    pub bounces: u8,
    /// Bit `i`: ability `i` may return another creature we control to protect its source.
    pub bounce_to_protect: u8,
    /// Bit `i`: ability `i` of the front face wins by drawing the library empty: its
    /// controller's, which in the shared-deck format is the shared one, so the flag means the
    /// same there.
    pub empties: u8,
    /// Bit `i`: ability `i` of the front face waits until its controller's creatures have
    /// attacked, as reconfigure's unattach does, which would take its bonus off one.
    pub after_combat: u8,
    /// Whether a face of it wins instead of losing by drawing from an empty library, as
    /// Jace, Wielder of Mysteries does.
    pub wins_instead: bool,
}

impl CardInfo {
    pub fn friendly(self, ability: u8) -> bool {
        ability < 8 && self.friendly & (1 << ability) != 0
    }

    pub fn never(self, ability: u8) -> bool {
        ability < 8 && self.never & (1 << ability) != 0
    }

    pub fn draws(self, ability: u8) -> bool {
        ability < 8 && self.draws & (1 << ability) != 0
    }

    pub fn bounces(self, ability: u8) -> bool {
        ability < 8 && self.bounces & (1 << ability) != 0
    }

    pub fn bounce_to_protect(self, ability: u8) -> bool {
        ability < 8 && self.bounce_to_protect & (1 << ability) != 0
    }

    pub fn empties(self, ability: u8) -> bool {
        ability < 8 && self.empties & (1 << ability) != 0
    }

    pub fn after_combat(self, ability: u8) -> bool {
        ability < 8 && self.after_combat & (1 << ability) != 0
    }

    /// Whether ability `i` is scored by a rule of its own: [`CardInfo::bounce_to_protect`] or
    /// [`CardInfo::after_combat`], one test for both.
    pub fn scored_apart(self, ability: u8) -> bool {
        ability < 8 && (self.bounce_to_protect | self.after_combat) & (1 << ability) != 0
    }
}

/// Every card's entry, by game index.
#[derive(Clone, Debug)]
pub struct CardValues {
    /// The first 255, flat: every index of a [`vellum_engine::Small`] game, which reads its
    /// row with no bounds check.
    cards: [CardInfo; CardIx::COUNT],
    /// The rows past them, of a table only a wider layout numbers.
    more: Vec<CardInfo>,
}

/// Where card knowledge comes from, from the most general to the most hand-made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Knowledge {
    /// Every card's value estimated from what its definition says it does
    /// ([`crate::estimate`]), and its flags derived from its definition: all the AI knows of
    /// a deck nobody has tuned for. Its family name is `estimate`.
    Estimate,
    /// The derived flags with the per-deck overlay applied on top ([`crate::overlay`]): the
    /// values, the cards never cast and the abilities never activated that were hand-tuned
    /// on games of the WU Control mirror, a deck since removed. A card with no overlay entry, such as a token, is valued by
    /// what its face shows ([`shown`]), as it was when the overlay was tuned. A game whose
    /// cards the overlay does not tune, basic lands aside, is valued as [`Knowledge::Estimate`]
    /// values it. Its family name is `tuned`.
    #[default]
    Tuned,
    /// The tuned overlay's flags with card values and score thresholds fitted to
    /// the search's paired overrides. Its family name is `fitted`.
    Fitted,
}

impl CardValues {
    /// The hand-tuned values ([`Knowledge::Tuned`]).
    pub fn new(t: &GameTable) -> CardValues {
        Self::with(t, Knowledge::Tuned)
    }

    /// The values of the tier `knowledge`.
    pub fn with(t: &GameTable, knowledge: Knowledge) -> CardValues {
        let overrides = if knowledge == Knowledge::Fitted {
            overlay::fitted::VALUES
        } else {
            &[]
        };
        Self::with_overrides(t, knowledge, overrides)
    }

    /// The values of the tier `knowledge`, with `overrides` replacing the values of the cards
    /// they name. A table the overlay tunes no card of, other than a basic land, is a game of
    /// decks nobody has tuned for, such as the shared-deck format's Dandân deck: every tier
    /// values it as [`Knowledge::Estimate`] does, with no override, since the overrides were
    /// fitted to the tuned decks too.
    pub(crate) fn with_overrides(
        t: &GameTable,
        knowledge: Knowledge,
        overrides: &[(&str, i16)],
    ) -> Self {
        let (knowledge, overrides) = if overlay::tunes(t) {
            (knowledge, overrides)
        } else {
            (Knowledge::Estimate, &[][..])
        };
        let mut cards = [CardInfo::default(); CardIx::COUNT];
        let mut more = Vec::new();
        for card in t.indices::<LargeCardIx>() {
            let def = t.def(card);
            let mut row = info(def, knowledge);
            if let Some(&(_, value)) = overrides.iter().find(|(name, _)| *name == def.name) {
                row.value = value;
            }
            match cards.get_mut(card.index()) {
                Some(flat) => *flat = row,
                None => more.push(row),
            }
        }
        CardValues { cards, more }
    }

    /// The row at a game index.
    #[inline]
    fn row(&self, index: usize) -> CardInfo {
        match self.cards.get(index) {
            Some(&info) => info,
            None => self.more[index - CardIx::COUNT],
        }
    }

    #[inline]
    pub fn get(&self, card: impl CardId) -> CardInfo {
        self.row(card.index())
    }

    /// What is known of the definition an object's values are read from
    /// ([`vellum_engine::State::copiable`]).
    #[inline]
    pub fn of<C: CardId>(&self, key: DefinitionKey<C>) -> CardInfo {
        self.row(key.index())
    }
}

/// What `knowledge` knows of the card `def`.
pub(crate) fn info(def: &CardDef, knowledge: Knowledge) -> CardInfo {
    let mut info = derive(def);
    match knowledge {
        Knowledge::Estimate => info.value = estimate(def),
        Knowledge::Tuned | Knowledge::Fitted => {
            info.value = by_shape(def, shown);
            overlay::apply(def, &mut info);
        }
    }
    info
}

/// The flags the card's abilities' effect data states, with no value yet. A flag of ability `i` is read from the front face, as the policy
/// reads it, and only for the first eight abilities, which the bits hold.
#[allow(
    clippy::disallowed_methods,
    reason = "card values are read from the front face, as the policy reads them"
)]
fn derive(def: &CardDef) -> CardInfo {
    let front = def.front();
    let bits = |fact: fn(&Ability, &Effect) -> bool| {
        front
            .abilities
            .iter()
            .take(8)
            .enumerate()
            .filter(|(_, a)| effect(a).is_some_and(|e| fact(a, e)))
            .fold(0, |bits, (i, _)| bits | 1 << i)
    };
    let abilities = || def.faces.iter().flat_map(|f| f.abilities);
    CardInfo {
        value: 0,
        wheel: abilities()
            .any(|a| a.kind() == AbilityKind::Spell && effect(a).is_some_and(Effect::wheels)),
        ends_turn: bits(|a, e| a.kind() == AbilityKind::Spell && e.ends_turn()),
        never_cast: false,
        friendly: bits(helps_first_target),
        never: 0,
        draws: bits(draws),
        bounces: bits(|a, e| {
            !a.targets().is_empty() && e.only_returns_target_to_hand(SpecIx::new(0))
        }),
        bounce_to_protect: bits(|a, e| a.kind() == AbilityKind::Activated && bounces_to_protect(e)),
        empties: bits(|_, e| e.wins_by_drawing_out()),
        after_combat: bits(|a, _| a.is_reconfigure_unattach()),
        wins_instead: abilities().any(vellum_engine::wins_instead_of_drawing),
    }
}

/// An optional return of another creature whose only payoff is indestructibility for its source.
fn bounces_to_protect(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Sequence([
            Effect::Choose {
                player: Players::You,
                among: Objects::Other(Objects::InZoneOf {
                    zone: Zone::Battlefield,
                    players: Players::You,
                    filter: vellum_engine::filter::Filter::Types(Types::CREATURE),
                }),
                optional: true,
                ..
            },
            Effect::ReturnToHand(Objects::Those),
            Effect::If {
                condition: Condition::Did,
                then: Effect::Modify {
                    objects: Objects::This,
                    modifications: [Modification::AddKeywords(Keywords::INDESTRUCTIBLE)],
                    duration: Duration::EndOfTurn,
                },
                otherwise: None,
            },
        ])
    )
}

/// The ability's effect data, or none for a Rust body, which nothing can read.
fn effect(a: &Ability) -> Option<&'static Effect> {
    match a.body() {
        Behavior::Data(effect) => Some(effect),
        Behavior::Custom(_) => None,
    }
}

/// Whether the ability takes cards from its controller's library
/// ([`Effect::takes_from_own_library`]) at its controller's choice: a spell or an activated
/// ability, or a triggered ability that triggers at the beginning of a step or phase, which
/// keeps taking cards every turn once its permanent is cast, as "At the beginning of each
/// opponent's upkeep, manifest dread" does. Such an ability is worth nothing while the
/// library runs low and an empty library would lose (`Policy::may_draw`), and such a
/// trigger makes its permanent not worth casting then. A trigger on another event, such as
/// "When this enters, draw a card", takes cards once or only when its controller acts, and
/// is not counted.
fn draws(a: &Ability, e: &Effect) -> bool {
    let chosen = match a.kind() {
        AbilityKind::Spell | AbilityKind::Activated => true,
        AbilityKind::Triggered => a.trigger().is_some_and(|trigger| {
            matches!(
                trigger.event,
                TriggerEvent::Step(_) | TriggerEvent::FirstStep(_) | TriggerEvent::MainPhase
            )
        }),
        _ => false,
    };
    chosen && e.takes_from_own_library()
}

/// Whether the ability's first target is one its effect helps ([`Effect::helps_target`]),
/// so it belongs on its controller's side although its filter allows either side.
fn helps_first_target(a: &Ability, e: &Effect) -> bool {
    !a.targets().is_empty() && e.helps_target(SpecIx::new(0))
}

/// A card's value from the value of each of its faces (`face_value`), combined by its shape
/// so that no card with two faces is valued as its front alone:
///
/// - An Adventure or a prepared card gives its owner both faces, the spell and then the
///   creature, so it is worth both together.
/// - A transforming or flipping card starts as its front and may become its back, so it is
///   worth the mean of the two.
/// - A split, modal double-faced or prototype card is cast as one of its faces (or, with
///   fuse, as the combined spell), so it is worth its best face.
///
/// A card with one face is worth that face, so the values of single-faced cards, the only
/// kind the decks it was tuned on held, are what they were.
pub(crate) fn by_shape(def: &CardDef, face_value: impl Fn(&Face) -> i16) -> i16 {
    let faces = def.faces.iter().map(&face_value);
    match def.shape {
        CardShape::Adventure | CardShape::Prepared => faces.fold(0, i16::saturating_add),
        CardShape::Transforming | CardShape::Flip => {
            let sum: i32 = faces.map(i32::from).sum();
            let mean = sum / i32::try_from(def.faces.len().max(1)).unwrap_or(1);
            i16::try_from(mean).unwrap_or(i16::MAX)
        }
        CardShape::Single
        | CardShape::Modal
        | CardShape::Split { .. }
        | CardShape::Meld { .. }
        | CardShape::Melded
        | CardShape::Designation(_)
        | CardShape::Inherent => faces.max().unwrap_or(0),
    }
}

/// A value from what the face shows, for cards and tokens the overlay has no value for under
/// [`Knowledge::Tuned`]: a creature by its stats and evasion, a planeswalker by its loyalty,
/// anything else by its mana value. The tuned agents' rollouts depend on it, so it stays as
/// it was when the overlay was tuned (the champion benchmark's `decisions_never_change`);
/// [`crate::estimate`] reads much more of a card.
fn shown(face: &Face) -> i16 {
    let mana_value = i16::from(face.cost.mana_value());
    if face.types.intersects(Types::CREATURE) {
        let stats = i16::from(face.power.unwrap_or(0)) + i16::from(face.toughness.unwrap_or(0));
        let flying = if face.keywords.intersects(Keywords::FLYING) {
            5
        } else {
            0
        };
        4 * stats + 3 * mana_value + flying
    } else if face.types.intersects(Types::PLANESWALKER) {
        15 * i16::from(face.loyalty.unwrap_or(0))
    } else if face.types.intersects(Types::LAND) {
        10
    } else {
        5 + 4 * mana_value
    }
}
