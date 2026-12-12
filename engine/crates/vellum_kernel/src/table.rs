//! The static card table and the per-game table built from decks and sideboards (architecture §6.4,
//! decision D20).
//!
//! Implements: none. Builds card and deck indexes for a game.

use vellum_card::{
    AbilityKind, BasicLandTypes, CardDef, Colors, Face, FaceIx, ManaRestriction, PlayerDesignation,
    Words, Zone, ZoneSet,
};

use vellum_card::definition::Shape;

use crate::event::{EventKind, Listens, Replaces};
use crate::format::Format;
use crate::ids::{CardId, CardIx, LargeCardIx, Seat};
use crate::layout::{Layout, PerLayout};
use crate::listener::{self, Listener, Unmatched};
use crate::mana_memory;
use crate::payable::{self, Unpayable};
use crate::replacement::{self, Unreplaced};
use crate::rule_changes::{self, RuleChanges, Rules, Unchecked};
use crate::static_ability::{self, Unapplied};
use crate::subtypes::{GameSubtypes, SubtypeNumbers};
use listeners::{Indexed, found_where_they_work};
use lists::{Lists, gather_extra, gather_lists};

mod capability;
mod cards;
mod dungeons;
mod face_facts;
mod layer_faces;
mod listeners;
mod lists;
mod mana_abilities;
mod names;
mod ring;
mod rules;

pub use crate::payable::{ANY_COLOR, is_instant_mana, is_outlet_mana, outlet_part};
pub use capability::{Capabilities, Capability};
pub use cards::CardTable;
pub use face_facts::FaceFacts;
pub use layer_faces::LayerFace;
pub use mana_abilities::{
    has_dynamic_kinds, has_other_ability, is_costly, is_hand_mana, is_planned, is_priced,
    is_sacrificed, is_simple, is_tap_for_mana, is_tap_with_mana_price, removed_counter,
};

/// A decklist: how many of each card, by name.
pub type Decklist = [(u8, &'static str)];

/// Why a [`GameTable`] could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    /// A decklist names a card the [`CardTable`] does not have.
    UnknownCard(&'static str),
    /// A sideboard has more cards than the format allows: in the shared-deck format, any.
    SideboardTooLarge { player: Seat, count: usize },
    /// The shared-deck format takes one list, the shared library, as the first player's deck,
    /// and was given a second player's deck as well.
    SecondDeck { count: usize },
    /// A game of `count` seats, which its format does not allow ([`Format::seats`]), or a
    /// sideboard or commander for a seat that has no deck.
    Seats { count: usize },
    /// A seat's commander list holds `count` cards: in a Commander game it must hold one, and
    /// in a format without commanders ([`crate::format::DeckRole::Commander`]) none.
    Commander { player: Seat, count: usize },
    /// A card of the game, or a token or emblem one makes, has a triggered ability the engine
    /// has no code to match ([`listener::listens_to`]): it would never trigger, so no game
    /// is played with it.
    Trigger {
        card: &'static str,
        unmatched: Unmatched,
    },
    /// A card of the game, or a token or emblem one makes, has an ability other than a
    /// triggered one that says it works in a zone its kind is not found in
    /// ([`listener::found_where_it_works`]): it would work only where its kind does, so no
    /// game is played with it.
    Zone { card: &'static str },
    /// A card of the game, or a token or emblem one makes, grants an ability the engine
    /// does not read when it is granted ([`listener::read_when_granted`]): anything but an
    /// activated ability, a plain mana ability, toxic or a static ability the layers apply. It would
    /// silently do nothing, so no game is played with it.
    Granted { card: &'static str },
    /// A card of the game, or a token or emblem one makes, has a static ability whose
    /// continuous effect the layers have no code to apply ([`static_ability::applied`]): it
    /// would change nothing, so no game is played with it.
    Static {
        card: &'static str,
        unapplied: Unapplied,
    },
    /// A card of the game, or a token or emblem one makes, has a replacement effect the
    /// engine has no code to apply ([`replacement`]): the event would happen as if it were
    /// not there, so no game is played with it.
    Replacement {
        card: &'static str,
        unreplaced: Unreplaced,
    },
    /// A card of the game, or a token or emblem one makes, names a rule change the rules
    /// have no check for ([`rule_changes`]): it would change nothing, so no game is played
    /// with it.
    Rule {
        card: &'static str,
        unchecked: Unchecked,
    },
    /// A filter of a card of the game, or of a token or emblem one makes, names players the
    /// engine does not read in a filter ([`crate::filter::reads`]): "that player controls",
    /// "its owner controls".
    Players { card: &'static str },
    /// A card of the game, or a token or emblem one makes, creates a token or an emblem it
    /// does not list among what it creates ([`CardDef::tokens`]): the game would have no
    /// card for it, so no game is played with it.
    Unlisted {
        card: &'static str,
        creates: &'static str,
    },
    /// A card of the game, or a token or emblem one makes, has a cost the engine has no
    /// code to pay ([`payable`]): it would be played without paying it, so no game is played
    /// with it.
    Cost {
        card: &'static str,
        unpayable: Unpayable,
    },
    /// The cards of the game, with the tokens and emblems they make, print, ask about or
    /// give more subtypes than a state numbers ([`crate::subtypes::GAME_SUBTYPES`]).
    Subtypes { count: usize },
    /// A card of the game, or a token or emblem one makes, has a mana change
    /// ([`vellum_card::ManaChange`]) that the engine does not support yet.
    ManaChange { card: &'static str },
    /// A card uses [`vellum_card::Filter::ManaValueIs`] outside a cast trigger's subject.
    ManaValue { card: &'static str },
}

/// The format and card indices for a game. Search threads share the table read-only.
/// The same table serves every layout. [`crate::State::deal`] and
/// [`crate::State::try_relayout`] check that the layout can represent all its [`CardId`]s.
#[derive(Clone, Debug)]
pub struct GameTable {
    format: Format,
    cards: &'static CardTable,
    defs: Vec<&'static CardDef>,
    /// Each seat's deck as game indices, in decklist order: one list for each seat.
    decks: Vec<Vec<usize>>,
    /// Each seat's sideboard, as `decks` holds the decks.
    sideboards: Vec<Vec<usize>>,
    /// Each seat's commander, as `decks` holds the decks: empty in a format without commanders.
    commanders: Vec<Vec<usize>>,
    /// Each seat's commander's color identity, as a bit per color in [`vellum_card::Colors`]'
    /// order, established before the game begins ([`GameTable::commander_identity`]): empty in
    /// a format without commanders.
    pub(crate) commander_identities: Vec<Colors>,
    /// Per game index, the event kinds its triggered abilities listen to.
    listens: Vec<Listens>,
    /// Every kind any card of the game listens to.
    listens_any: Listens,
    /// Per game index, the kinds of event its static abilities replace, and
    /// [`Replaces::PLAYER_RULE_CHANGE`] if one of them changes a rule for players.
    replaces: Vec<Replaces>,
    /// Every kind any card of the game replaces, and whether any changes a rule for players.
    replaces_any: Replaces,
    /// Every triggered ability of the game's cards under the kind of event it listens to:
    /// each card's in turn, in the order its faces list them.
    listeners: Vec<Listener>,
    /// Per game index, where its listeners start in `listeners`, and after the last where
    /// they end.
    listeners_from: Vec<u32>,
    /// The triggered abilities that work in a zone of [`listener::AWAY`], as `listeners` holds
    /// those that work on the battlefield: an ability that works in both is in both.
    away_listeners: Vec<Listener>,
    /// Per game index, where its listeners start in `away_listeners`, and after the last
    /// where they end.
    away_from: Vec<u32>,
    /// Per game index, the zones of [`listener::AWAY`] in which some triggered ability of it
    /// works.
    works_away: Vec<ZoneSet>,
    /// Every zone any card of the game has a triggered ability that works in, but the
    /// battlefield.
    zones_away: ZoneSet,
    /// Every kind of event the abilities of `away_listeners` listen to, and those the triggered
    /// abilities copy exceptions give listen to ([`Capability::GivesTriggers`]), and those the
    /// triggered abilities continuous effects grant listen to ([`Capability::GrantsTriggers`]):
    /// all are matched apart from the faces of the battlefield's definitions.
    listens_away: Listens,
    /// `listens_any` and `listens_away` together: whether to match an event at all, in one AND.
    listens_anywhere: Listens,
    /// Each card's triggered abilities that a continuous effect grants other permanents, as
    /// [`GameTable::granted_trigger`] reads them ([`Capability::GrantsTriggers`]).
    granted: Indexed,
    /// Per game index, the facts of its first two faces.
    faces: Vec<[FaceFacts; 2]>,
    layer_faces: Vec<LayerFace>,
    /// Per game index, the rule changes the static abilities of its first two faces make.
    /// Apart from the facts, which the scans of every permanent copy and which stay two
    /// words.
    face_rules: Vec<[Rules; 2]>,
    /// Per game index, the rule changes the static abilities of any of its faces make.
    rules: Vec<Rules>,
    /// The game index of [`vellum_card::FACE_DOWN_COPY`], in the width of each layout's
    /// ([`GameTable::face_down_copy`]); index 0, never read, in a width that does not number
    /// it.
    face_down_copy: (CardIx, LargeCardIx),
    /// The game index of [`vellum_card::FACE_DOWN_WARD_CARD`] in the width of each layout's, if
    /// a card of the game can cloak or has disguise ([`GameTable::face_down_ward`]).
    face_down_ward: Option<(CardIx, LargeCardIx)>,
    /// Whether a card of the game has an activated ability that may do nothing
    /// ([`vellum_card::Ability::needs`]), so that no other game pays to check.
    needy: bool,
    /// A bit per [`Capability`] a card of the game has.
    capabilities: Capabilities,
    /// The rule changes the cards of the game name, numbered.
    rule_changes: RuleChanges,
    /// The mana restrictions the cards of the game name, numbered ([`crate::mana_memory`]).
    pub(crate) restrictions: Vec<&'static ManaRestriction>,
    /// The subtypes the cards of the game name, numbered.
    subtypes: SubtypeNumbers,
    /// Catalog numbers for the distinct names a player may choose ([`GameTable::names`]).
    names: Vec<usize>,
    /// Additional face names. Their catalog numbers start after the card indices.
    additional_face_names: Vec<&'static str>,
    /// Per game index, the printed subtypes of its first two faces by those numbers.
    face_subtypes: Vec<[GameSubtypes; 2]>,
    /// The abilities of each face whose presence depends on a Class level or solved Case.
    designated: Vec<[u64; 2]>,
    /// By [`PlayerDesignation::index`], the game index of the definition that holds the
    /// designation's abilities ([`vellum_card::Shape::Designation`]), in the width of each
    /// layout, if the game has it.
    designations: [Option<(CardIx, LargeCardIx)>; PlayerDesignation::ALL.len()],
    /// The game index of the definition that holds the inherent ability of speed
    /// ([`vellum_card::designations::SPEED`]), in the width of each layout, if the game has it.
    speed: Option<(CardIx, LargeCardIx)>,
    /// [`GameTable::batches`].
    batches: bool,
}

/// A card's replacement mask ([`Replaces`]), with the rule changes its abilities name numbered
/// in `rule_changes`; or the first of its abilities the engine has no code for.
fn replaced(def: &CardDef, rule_changes: &mut RuleChanges) -> Result<Replaces, TableError> {
    let replaces = replacement::check(def).map_err(|unreplaced| TableError::Replacement {
        card: def.name,
        unreplaced,
    })?;
    let changes =
        rule_changes::number(def, rule_changes).map_err(|unchecked| TableError::Rule {
            card: def.name,
            unchecked,
        })?;
    let mana_change = if def.faces.iter().any(|f| {
        f.abilities
            .iter()
            .any(|a| a.kind() == AbilityKind::ManaChange)
    }) {
        Replaces::MANA_CHANGE
    } else {
        Replaces::NONE
    };
    Ok(replaces | changes | mana_change)
}

/// Whether every token and emblem `def`'s effects create is one of `defs`, the cards of a
/// game: those its decks name and those they list among what they create.
fn listed(def: &CardDef, defs: &[&'static CardDef]) -> Result<(), TableError> {
    let mut unlisted = None;
    def.creates(&mut |made| {
        if !defs.iter().any(|d| std::ptr::eq(*d, made)) {
            unlisted.get_or_insert(made.name);
        }
    });
    def.gives(&mut |designation| {
        if !defs
            .iter()
            .any(|d| d.shape == Shape::Designation(designation))
        {
            unlisted.get_or_insert(designation_name(designation));
        }
    });
    match unlisted {
        Some(creates) => Err(TableError::Unlisted {
            card: def.name,
            creates,
        }),
        None => Ok(()),
    }
}

/// What a [`TableError::Unlisted`] names for a designation whose definition a game lacks.
fn designation_name(designation: PlayerDesignation) -> &'static str {
    match designation {
        PlayerDesignation::Monarch => "the monarch",
        PlayerDesignation::Initiative => "the initiative",
        PlayerDesignation::CitysBlessing => "the city's blessing",
    }
}

/// Whether the layers apply every static ability of each emblem `def` gives a player
/// ([`static_ability::check_emblem`]).
fn emblems_applied(def: &CardDef) -> Result<(), TableError> {
    let mut refused = Ok(());
    def.emblems(&mut |emblem| {
        if refused.is_ok() {
            refused =
                static_ability::check_emblem(emblem).map_err(|unapplied| TableError::Static {
                    card: emblem.name,
                    unapplied,
                });
        }
    });
    refused
}

impl GameTable {
    #[allow(clippy::too_many_lines)]
    fn from_lists(
        format: Format,
        cards: &'static CardTable,
        lists: Lists<'_>,
        extra: &[&'static CardDef],
    ) -> Result<Self, TableError> {
        let mut defs = Vec::new();
        let (indices, outside, commanders) = gather_lists(format, cards, lists, &mut defs)?;
        gather_extra(&mut defs, cards, extra);
        let last = defs.len() - 1;
        let subtypes =
            SubtypeNumbers::new(&defs).map_err(|count| TableError::Subtypes { count })?;
        let mut capabilities = Capability::of_game(&defs, &subtypes);
        if capabilities.contains(Capability::Ascend)
            && !defs
                .iter()
                .any(|def| def.shape == Shape::Designation(PlayerDesignation::CitysBlessing))
        {
            defs.push(&vellum_card::designations::CITYS_BLESSING);
        }
        // A player with speed has its inherent triggered ability (see CR 702.179d), whichever
        // card gave them speed.
        if capabilities.contains(Capability::Speed)
            && !defs
                .iter()
                .any(|def| std::ptr::eq(*def, &raw const vellum_card::designations::SPEED))
        {
            defs.push(&vellum_card::designations::SPEED);
        }
        let face_down_copy = (
            CardIx::try_from_index(last).unwrap_or_default(),
            LargeCardIx::try_from_index(last).unwrap_or_default(),
        );
        let face_down_ward = last
            .checked_sub(1)
            .filter(|&i| std::ptr::eq(defs[i], &raw const vellum_card::FACE_DOWN_WARD_CARD))
            .map(|i| {
                (
                    CardIx::try_from_index(i).unwrap_or_default(),
                    LargeCardIx::try_from_index(i).unwrap_or_default(),
                )
            });
        for def in &defs {
            listed(def, &defs)?;
            payable::check(def).map_err(|unpayable| TableError::Cost {
                card: def.name,
                unpayable,
            })?;
            mana_abilities::check_mana_changes(def)?;
            emblems_applied(def)?;
        }
        let mut here = Indexed::default();
        let mut away = Indexed::default();
        let mut replaces = Vec::with_capacity(defs.len());
        let mut rule_changes = RuleChanges::default();
        let mut given = Listens::NONE;
        let mut delayed = Listens::NONE;
        let mut granted = Indexed::default();
        for def in &defs {
            granted.push(listeners::granted(def).iter());
            let (of, delayed_events) =
                listener::of(def).map_err(|unmatched| TableError::Trigger {
                    card: def.name,
                    unmatched,
                })?;
            delayed |= delayed_events;
            given |= listener::given(def).map_err(|unmatched| TableError::Trigger {
                card: def.name,
                unmatched,
            })?;
            found_where_they_work(def)?;
            static_ability::check(def).map_err(|unapplied| TableError::Static {
                card: def.name,
                unapplied,
            })?;
            if !crate::filter::reads_players_of(def) {
                return Err(TableError::Players { card: def.name });
            }
            replaces.push(replaced(def, &mut rule_changes)?);
            if !crate::filter::reads_mana_value_of(def) {
                return Err(TableError::ManaValue { card: def.name });
            }
            here.push(of.iter().filter(|l| l.zones.contains(Zone::Battlefield)));
            away.push(
                of.iter()
                    .filter(|l| !l.zones.without(ZoneSet::BATTLEFIELD).is_empty()),
            );
        }
        let (here, away, granted) = (here.finish(), away.finish(), granted.finish());
        let listens_granted = granted.all;
        let zones_away = away.zones.iter().fold(ZoneSet::NONE, |a, &b| a.union(b));
        let listens_away = away.all | given | granted.all;
        let listens_any = here.all;
        let listens_anywhere = listens_any | listens_away | delayed;
        let replaces_any = replaces.iter().fold(Replaces::NONE, |a, &b| a | b);
        let needy = defs.iter().any(|d| {
            d.faces
                .iter()
                .flat_map(|f| f.abilities)
                .any(|a| a.needs().is_some())
        });
        let faces: Vec<_> = defs
            .iter()
            .map(|d| {
                let of = |i: usize| d.faces.get(i).map_or(FaceFacts::NONE, FaceFacts::of);
                [of(0), of(1)]
            })
            .collect();
        let (face_rules, rules) = rule_changes.of_cards(&defs);
        let face_subtypes = subtypes.of_cards(&defs);
        let layer_faces = (0..defs.len())
            .map(|card| {
                let def = defs[card];
                // Placeholder definitions can have no printed face.
                let face = def.faces.first().unwrap_or_else(|| def.face(FaceIx::DOWN));
                LayerFace::new(
                    face,
                    face_subtypes[card][0],
                    faces[card][0],
                    here.kinds[card],
                    replaces[card],
                    face_rules[card][0].common(rule_changes.of_players()),
                )
            })
            .collect();
        let (names, additional_face_names) = names::card_names(&defs);
        let restrictions = mana_memory::number(&defs);
        capabilities |= listeners::block_declaration_rules(capabilities, listens_anywhere);
        capabilities |= capability::before_state_actions(capabilities, listens_anywhere);
        capabilities |= capability::life_gain_rules(
            capabilities,
            rule_changes.of_kind(rule_changes::RuleKind::Player),
        );
        if listens_anywhere.intersects(Listens::LEAVING | EventKind::LeavesGraveyard) {
            capabilities |= Capability::LooksBackOnLeaving.bit();
        }
        let designated = face_facts::designated_by_face(&defs, capabilities);
        let designations = PlayerDesignation::ALL.map(|designation| {
            let at = defs
                .iter()
                .position(|d| d.shape == Shape::Designation(designation))?;
            Some((
                CardIx::try_from_index(at).unwrap_or_default(),
                LargeCardIx::try_from_index(at).unwrap_or_default(),
            ))
        });
        let speed = defs
            .iter()
            .position(|d| std::ptr::eq(*d, &raw const vellum_card::designations::SPEED))
            .map(|at| {
                (
                    CardIx::try_from_index(at).unwrap_or_default(),
                    LargeCardIx::try_from_index(at).unwrap_or_default(),
                )
            });
        Ok(Self {
            format,
            cards,
            defs,
            decks: indices,
            sideboards: outside,
            commanders,
            commander_identities: Vec::new(),
            listens: here.kinds,
            listens_any: listens_any | listens_granted,
            replaces,
            replaces_any,
            listeners: here.listeners,
            listeners_from: here.from,
            away_listeners: away.listeners,
            away_from: away.from,
            works_away: away.zones,
            zones_away,
            listens_away: capability::merged_listen_away(capabilities, listens_away, listens_any),
            listens_anywhere,
            granted,
            faces,
            layer_faces,
            face_rules,
            rules,
            face_down_copy,
            face_down_ward,
            needy,
            capabilities,
            rule_changes,
            restrictions,
            subtypes,
            face_subtypes,
            designated,
            designations,
            speed,
            names,
            additional_face_names,
            batches: true,
        })
    }

    /// The format the game follows.
    #[inline]
    pub const fn format(&self) -> Format {
        self.format
    }

    /// The numbers of the subtypes the cards of the game name, which a permanent's
    /// [`GameSubtypes`] is read by.
    #[inline]
    pub fn subtypes(&self) -> &SubtypeNumbers {
        &self.subtypes
    }

    /// The printed subtypes of the face `face` of the card at `card` by the game's numbers: found
    /// once per game for its first two faces, and from the face itself for any other. A face-down
    /// permanent has none (see [CR 708.2a]): it "becomes a 2/2 face-down creature with no text, no
    /// name, no subtypes, and no mana cost."
    ///
    /// [CR 708.2a]: https://yawgatog.com/resources/magic-rules/#R7082a
    #[inline]
    pub fn face_subtypes(&self, card: impl CardId, face: FaceIx) -> GameSubtypes {
        match self.face_subtypes[card.index()].get(usize::from(face.get())) {
            Some(&subtypes) => subtypes,
            None if face.is_face_down() => GameSubtypes::NONE,
            None => self
                .subtypes
                .of(self.def(card).face(face).subtypes.read(&Words::NONE)),
        }
    }

    /// The game index of [`vellum_card::FACE_DOWN_COPY`], the card a copy of a face-down permanent copies,
    /// as a state of layout `L` stores it.
    ///
    /// It is kept in each layout's width and read with one load, not converted: it is asked
    /// on the rare path of [`crate::Copiable::record`], which is inlined into the layers'
    /// scan of every permanent, where a conversion and its check cost the rollout benchmark
    /// 0.1% of its instructions.
    #[inline]
    pub fn face_down_copy<L: Layout>(&self) -> L::Card {
        L::of::<GameIndex>(self.face_down_copy.0, self.face_down_copy.1)
    }

    /// The game index of [`vellum_card::FACE_DOWN_WARD_CARD`], whose one face is a cloaked or
    /// disguised permanent's ([`FaceIx::DOWN_WARD`]), as a state of layout `L` stores it: what
    /// the triggers of such a permanent are found in, and what a copy of it copies. Only a game
    /// with a card that cloaks or has disguise has such a permanent, and the table.
    #[inline]
    pub fn face_down_ward<L: Layout>(&self) -> L::Card {
        let (small, large) = self
            .face_down_ward
            .expect("a face-down permanent with ward in a game whose cards make one");
        L::of::<GameIndex>(small, large)
    }

    /// The game index of the definition that holds the abilities of `designation`
    /// ([`vellum_card::Shape::Designation`]), as a state of layout `L` stores it, if the game
    /// has it.
    #[inline]
    pub fn designation_card<L: Layout>(&self, designation: PlayerDesignation) -> Option<L::Card> {
        self.designations[designation.index()]
            .map(|(small, large)| L::of::<GameIndex>(small, large))
    }

    /// The game index of the definition that holds the inherent triggered ability of speed
    /// ([`vellum_card::designations::SPEED`]), as a state of layout `L` stores it, if the game
    /// has it: every game with a card that gives a player speed.
    #[inline]
    pub fn speed_card<L: Layout>(&self) -> Option<L::Card> {
        self.speed
            .map(|(small, large)| L::of::<GameIndex>(small, large))
    }

    /// The game index of a card or token, if the game can contain it.
    pub fn index_of<C: CardId>(&self, def: &CardDef) -> Option<C> {
        self.defs
            .iter()
            .position(|d| std::ptr::eq(*d, def))
            .map(C::from_index)
    }

    /// The game index of the card or token called `name`, if the game can contain it.
    pub fn index_named<C: CardId>(&self, name: &str) -> Option<C> {
        self.defs
            .iter()
            .position(|d| d.name == name)
            .map(C::from_index)
    }

    /// The kinds of event the static abilities of the card at `card` replace. The crate's own:
    /// others ask [`crate::Copiable::may_replace`], which is nothing for a face-down permanent.
    #[inline]
    pub(crate) fn replaces(&self, card: impl CardId) -> Replaces {
        self.replaces[card.index()]
    }

    /// The facts of the face `face` of the card at `card`: found once per game for its first
    /// two faces, and read from the face itself for any other, or face down.
    #[inline]
    pub fn facts(&self, card: impl CardId, face: FaceIx) -> FaceFacts {
        match self.faces[card.index()].get(usize::from(face.get())) {
            Some(&facts) => facts,
            None => FaceFacts::of(self.def(card).face(face)),
        }
    }

    /// The rule changes the static abilities of any face of the card at `card` make: more
    /// than the face that is up may, so a set to skip a card by and nothing else. The
    /// crate's own: others ask [`crate::Copiable::rules`] and
    /// [`crate::Copiable::player_rules`].
    #[inline]
    pub(crate) fn may_have_rules(&self, card: impl CardId) -> Rules {
        self.rules[card.index()]
    }

    /// The rule changes the static abilities of `face` of the card at `card` make: found
    /// once per game for its first two faces, and read from the face itself for any other,
    /// or face down.
    #[inline]
    pub(crate) fn face_rules(&self, card: impl CardId, face: FaceIx) -> Rules {
        match self.face_rules[card.index()].get(usize::from(face.get())) {
            Some(&rules) => rules,
            None => self.rule_changes.of_face(self.def(card).face(face)),
        }
    }

    /// The kinds of event any card of this game replaces, and whether any changes a rule for
    /// players.
    #[inline]
    pub fn replaces_any(&self) -> Replaces {
        self.replaces_any
    }

    /// Whether a card of the game has an activated ability that may do nothing.
    #[inline]
    pub fn needy(&self) -> bool {
        self.needy
    }

    /// Whether a [`crate::Large`] game may keep identical tokens as one token stack, and
    /// identical copies of a spell as one batched stack entry ([`crate::stacks`]). True but in
    /// the layout comparison ([`GameTable::without_batches`]).
    #[inline]
    pub fn batches(&self) -> bool {
        self.batches
    }

    /// This table, with each token and spell copy in a slot of its own as in [`crate::Small`], for
    /// tests that compare the layouts slot by slot, and with each identical trigger waiting
    /// apart ([`crate::State::queue_trigger_apart`]).
    #[must_use]
    pub fn without_batches(&self) -> Self {
        Self {
            batches: false,
            ..self.clone()
        }
    }

    /// Allows a scenario to start with player counters even when its cards never use them.
    pub fn enable_starting_player_counters(&mut self) {
        self.capabilities |= Capability::PlayerCounters.bit();
    }

    /// Whether the cards or the starting position need `capability`.
    #[inline]
    pub fn can(&self, capability: Capability) -> bool {
        self.capabilities.contains(capability)
    }

    /// Whether a card of the game has `one` or `other`, in one AND.
    #[inline]
    pub fn can_either(&self, one: Capability, other: Capability) -> bool {
        self.capabilities.intersects(one.bit() | other.bit())
    }

    #[inline]
    pub fn cards(&self) -> &'static CardTable {
        self.cards
    }

    /// The definition behind a game index.
    #[inline]
    pub fn def(&self, card: impl CardId) -> &'static CardDef {
        self.defs[card.index()]
    }

    /// How many distinct cards the game has.
    #[inline]
    pub fn len(&self) -> usize {
        self.defs.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// Every game index, in order: the cards of the first deck by first appearance, then
    /// the second's, then their tokens and emblems.
    pub fn indices<C: CardId>(&self) -> impl ExactSizeIterator<Item = C> + use<C> {
        (0..self.defs.len()).map(C::from_index)
    }
}

/// Each layout's game index ([`Layout::Card`]), as a family [`Layout::of`] chooses from.
struct GameIndex;

impl PerLayout for GameIndex {
    type Of<L: Layout> = L::Card;
}

/// What a face makes as a source, found once per game ([`GameTable::facts`]) for the
/// many faces the mana solver reads: most implemented permanents are not sources, or sources whose
/// mana depends on nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManaFace {
    /// No mana ability the solver taps for: never a source.
    Not,
    /// Mana abilities the solver taps for, none limited to a kind of permanent you control:
    /// the kinds they make, how much each makes (the same for all), and whether the face has
    /// another ability.
    Plain { kinds: u8, amount: u8, other: bool },
    /// Anything else, which the solver reads from the face, and whether the face has another
    /// ability ([`has_other_ability`]), which reading it would find each time.
    Read { other: bool },
    /// A face with a priced mana ability ([`is_priced`]), which only the solver's path for
    /// mana abilities with a price plans (`vellum_rules`' `mana::rich`): the plain path leaves
    /// it after one test.
    Priced,
}

impl ManaFace {
    /// Whether the face has an ability other than those the solver taps for
    /// ([`has_other_ability`]), when this says: `None` for a face that is no source, and for
    /// a priced one, which the plain path does not read.
    #[inline]
    pub fn other(self) -> Option<bool> {
        match self {
            ManaFace::Plain { other, .. } | ManaFace::Read { other } => Some(other),
            ManaFace::Not | ManaFace::Priced => None,
        }
    }
}

impl ManaFace {
    /// What `face` makes as a source, with its basic land types' mana ([`land_mana`]).
    pub fn of(face: &Face) -> ManaFace {
        if face.abilities.iter().any(is_planned) {
            return ManaFace::Priced;
        }
        let intrinsic = land_mana(face, &Words::NONE);
        let simple = || face.abilities.iter().filter(|a| is_simple(a));
        if intrinsic == 0
            && !face
                .abilities
                .iter()
                .any(|a| is_simple(a) || is_sacrificed(a))
        {
            return ManaFace::Not;
        }
        let other = has_other_ability(face);
        if (intrinsic == 0 && simple().next().is_none())
            || simple().any(|a| a.only_if_you_control().is_some() || has_dynamic_kinds(a))
        {
            return ManaFace::Read { other };
        }
        let kinds = simple().fold(intrinsic, |k, a| k | a.produces().colors);
        let amount = simple()
            .next_back()
            .map_or(u8::from(intrinsic != 0), |a| a.produces().amount);
        // A face whose plain abilities make different amounts, such as "{T}: Add {U}" beside
        // "{T}: Add {U}{U}", is no single amount: it is read ability by ability.
        if kinds == 0
            || (intrinsic != 0 && amount != 1)
            || simple().any(|a| a.produces().amount != amount)
        {
            return ManaFace::Read { other };
        }
        ManaFace::Plain {
            kinds,
            amount,
            other,
        }
    }
}

/// The mana of the intrinsic abilities of `face`'s basic land types (see [CR 305.6]), a bit per
/// color, less what it writes out as Plains does, read through `words`: "Island" makes {U}.
///
/// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
#[inline]
pub fn land_mana(face: &Face, words: &Words) -> u8 {
    if !face.types.intersects(vellum_card::Types::LAND) {
        return 0;
    }
    let written = face
        .abilities
        .iter()
        .filter(|a| is_simple(a) && a.produces().amount == 1)
        .fold(0, |k, a| k | a.produces().colors);
    if words.changes_subtypes() {
        return crate::effects::text::changed_land_mana(face, words, written);
    }
    let printed = BasicLandTypes::of(face.subtypes.read(&Words::NONE));
    printed.mana().intrinsic_mana() & !written
}

#[cfg(test)]
mod tests;
