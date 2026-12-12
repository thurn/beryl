//! The view types: what the UI draws of the game, relative to the viewer.

use serde::{Deserialize, Serialize};
use vellum_kernel::SlotId;
use vellum_messages::Msg;

use crate::card_records::PrintingIx;

use super::{
    CardType, CommanderDamage, CompanionView, Counter, DecisionView, Declaration, DungeonView,
    FaceName, GameEvent, Keyword, LossReason, ManaPool, ManualAbility, NamedCounter, OutcomeView,
    PlayerDesignation, Players, RowName, Side, Step, StopsSetting, TableView, ZoneName,
};

/// An object on the wire: its public slot, the number a [`Subject::Object`](crate::script::Subject) and an
/// [`ObjectView`](crate::protocol::ObjectView) name it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub u16);

impl ObjectId {
    /// The wire name of the object in an engine `slot`.
    pub fn of(slot: impl SlotId) -> Self {
        ObjectId(slot.num())
    }
}

impl From<u16> for ObjectId {
    fn from(slot: u16) -> Self {
        ObjectId(slot)
    }
}

impl std::fmt::Display for ObjectId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl From<ObjectId> for u16 {
    fn from(id: ObjectId) -> Self {
        id.0
    }
}

/// Everything the UI draws for one player at one moment: the game as they see it, where it
/// stands (their open decision, the opponent deciding, a step beginning, a stop or the end),
/// and what happened since the previous view. Players are named relative to the viewer.
///
/// A session emits a view as the game starts, as each step of the turn begins, before and so
/// after each of the opponent's decisions, at each of the viewer's, and at the end: every
/// event of the game is in exactly one view.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerView {
    pub status: Status,
    /// Public scope of the opponent's card handling while their decision is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handling: Option<CardHandling>,
    /// Public attackers whose destination is still being chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_attackers: Option<Vec<ObjectId>>,
    pub turn: TurnView,
    pub players: Players,
    /// The library and graveyard both players share, in a shared-deck game; none otherwise.
    /// In a shared game both players' [`PlayerState::library`] and [`PlayerState::graveyard`]
    /// are empty, every object whose `zone` is `Library` or `Graveyard` is in these piles, and
    /// a client never reads such an object's `owner` or `zone_side`. Exile stays as it is: the
    /// client draws one exile pile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<SharedPiles>,
    /// Permanents, in the order they entered.
    pub battlefield: Vec<ObjectId>,
    /// Every object in a zone, by slot: the battlefield, the stack, and each player's library,
    /// hand, graveyard, exile and sideboard.
    pub objects: Vec<ObjectView>,
    /// Bottom first.
    pub stack: Vec<StackItem>,
    /// The viewer's priority stops.
    pub stops: StopsSetting,
    /// What happened since the previous view, oldest first, for animation.
    pub events: Vec<GameEvent>,
    /// The viewer's latest answer was taken back (`undo`): what happened since the decision
    /// asked again never did.
    pub undone: bool,
    /// What the viewer's screen does between the view before and this one
    /// ([`crate::script`]): every view a game in progress sends has one. A view built on its
    /// own, and one recorded before scripts were, has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<crate::script::Script>,
    /// The manual table's controls and state for this viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<TableView>,
}

impl PlayerView {
    /// The stack in display order, with the entry whose resolution is waiting for a decision
    /// at the top. Callers can omit spells whose cards have already moved to another zone.
    pub fn stack_with_resolving(&self) -> impl DoubleEndedIterator<Item = &StackItem> {
        let resolving = match &self.status {
            Status::Deciding { decision } => decision.resolving.as_ref(),
            _ => None,
        };
        self.stack.iter().chain(resolving)
    }

    /// Cards in a player's or the shared library or graveyard, in pile order.
    pub fn ordered_pile(&self, side: Option<Side>, zone: ZoneName) -> &[ObjectId] {
        let player = side.map(|side| self.players.at(side));
        match (player, zone) {
            (Some(player), ZoneName::Library) => &player.library,
            (Some(player), ZoneName::Graveyard) => &player.graveyard,
            (None, ZoneName::Library) => self.shared.as_ref().map_or(&[], |shared| &shared.library),
            (None, ZoneName::Graveyard) => {
                self.shared.as_ref().map_or(&[], |shared| &shared.graveyard)
            }
            _ => &[],
        }
    }

    /// The printing that the source object of `item`, an ability, shows in this view
    /// (`ObjectView::printing`), so that the ability is drawn with the same picture as the card
    /// it came from. `None` for a spell, for an ability with no source, for a source this view
    /// no longer holds, and for a source that shows its card's ordinary printing.
    #[must_use]
    pub fn ability_printing(&self, item: &StackItem) -> Option<PrintingIx> {
        let StackItem::Ability {
            source: Some(source),
            ..
        } = item
        else {
            return None;
        };
        let object = self.objects.iter().find(|object| object.slot == *source)?;
        object.printing
    }
}

/// Where the game stands for the viewer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    /// The viewer must decide; the game waits for their answer.
    Deciding {
        decision: DecisionView,
    },
    /// The opponent is deciding: the next view follows once they have.
    Thinking,
    /// The manual table is live with no engine decision pending.
    Free,
    /// A step of the turn began, and the game goes on through it without the viewer: the next
    /// view follows at once.
    Playing,
    /// The session stopped while the agent was deciding (it was replaced or closed): no
    /// decision opens again.
    Stopped,
    Over {
        outcome: OutcomeView,
    },
}

/// The `owner` and `controller` of every object in a shared library or graveyard
/// ([`PlayerView::shared`]), in every seat's view. No player owns such a card, and a client
/// never reads either field for one; the session names one fixed side so that a seat's
/// script can say what its view says.
pub const SHARED_PILE_SIDE: Side = Side::YOU;

/// The library and graveyard that both players share in a shared-deck game
/// ([`PlayerView::shared`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedPiles {
    /// Bottom first.
    pub library: Vec<ObjectId>,
    /// Bottom first.
    pub graveyard: Vec<ObjectId>,
}

/// Which part of the table the opponent is handling. The scope names a zone and how
/// much of it is in use, without the candidates, their identities or any picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "zone", rename_all = "camelCase")]
pub enum CardHandling {
    /// The top `count` cards, or the whole library during a search. In a shared game `side` is
    /// the player who looks, and the library is the shared one ([`PlayerView::shared`]).
    Library {
        side: Side,
        count: Option<u16>,
        /// Whether a scry or surveil lifts the counted cards beside the library.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scry: Option<bool>,
    },
    Hand {
        side: Side,
    },
    /// A manual table lifts a counted packet from a hidden pile.
    Pile {
        side: Side,
        pile: ZoneName,
        count: u32,
        bottom: bool,
    },
}

/// Face up or face down
/// ([CR 110.5](https://yawgatog.com/resources/magic-rules/#R1105)): one of a permanent's
/// statuses. Cards elsewhere are face up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Facing {
    Up,
    Down,
}

/// A game session, numbered from 1 in the order sessions start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SessionId(pub u32);

/// Names one decision of the human's in one session. The UI echoes the one it received to
/// answer it, and never looks inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionId {
    pub session: SessionId,
    /// Numbers the session's decisions of the human's from 1.
    pub seq: u32,
}

/// A candidate of a decision, by its position in [`DecisionView::candidates`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateIndex(pub u16);

/// The count of the active player's own turns, the current one included, when the game's
/// `number`th turn is under way. The two sides take turns in strict alternation
/// ([CR 103.8](https://yawgatog.com/resources/magic-rules/#R1038): "The starting player takes
/// their first turn."), so turns 1 and 2 are each side's first, turns 3 and 4 their second.
#[must_use]
pub const fn own_number(number: u16) -> u16 {
    number.div_ceil(2)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnView {
    /// The game's turns so far, both players' together: 0 before the first turn. Orders turns.
    pub number: u16,
    /// The active player's own turn count, which is what players call "turn N": the starting
    /// player's first turn and the other player's first turn are both 1. See [`own_number`].
    pub own_number: u16,
    pub active: Side,
    pub step: Step,
    /// The side with engine priority, if the game uses priority.
    pub priority: Option<Side>,
    /// Who takes the first turn (CR 103.1); none while the coin flip's winner chooses.
    pub starting: Option<Side>,
    /// Who won the coin flip that chose who chooses, in a game begun by one: the session's to
    /// say ([`crate::Game`]), as the position no longer holds it.
    pub flip_winner: Option<Side>,
    /// The side controlling the active player this turn, when another player does
    /// ([CR 724.1]): that side makes the active player's decisions, so a view whose
    /// `controlled_by` is [`Side::YOU`] and whose `active` is [`Side::OPPONENT`] acts for the
    /// opponent.
    ///
    /// [CR 724.1]: https://yawgatog.com/resources/magic-rules/#R7241
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controlled_by: Option<Side>,
    /// The side whose turn begins after this one, which an extra turn that is waiting changes
    /// from the other side ([CR 500.7]: "The most recently created turn will be taken
    /// first."). None in a view without a game behind it, and in views saved before this
    /// field; the turns are then taken to alternate.
    ///
    /// [CR 500.7]: https://yawgatog.com/resources/magic-rules/#R5007
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_active: Option<Side>,
}

/// One player's public state and their ordered zones. Their hand and exile are the objects
/// they own in those zones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub life: i64,
    /// Unspent mana.
    pub mana: ManaPool,
    pub lands_played: u8,
    /// How many more lands they may play this turn (see CR 305.2a): the format's one and any
    /// extra land plays in force for them, less those they have played. Left out when none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub land_plays_left: u8,
    pub mulligans: u8,
    /// Where they are in the mulligan (CR 103.5): kept, once the game begins.
    pub mulligan: Declaration,
    /// Bottom first. Empty in a shared-deck game, whose library is [`PlayerView::shared`]'s.
    pub library: Vec<ObjectId>,
    /// Bottom first. Empty in a shared-deck game, whose graveyard is [`PlayerView::shared`]'s.
    pub graveyard: Vec<ObjectId>,
    /// The emblems' names.
    pub emblems: Vec<String>,
    /// Public counters on the player, named by the rules or by the manual table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_counters: Vec<NamedCounter<i64>>,
    /// Public rule effects currently in force for this player.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designations: Vec<PlayerDesignation>,
    /// The revealed companion while it is still outside the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<CompanionView>,
    /// The dungeon the player has in the command zone, and where their venture marker is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dungeon: Option<DungeonView>,
    /// How many dungeons the player has completed (CR 309.7), kept once `dungeon` is gone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub completed_dungeons: u8,
    /// The names of the dungeons the player has completed, each once, in the game's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completed_dungeon_names: Vec<String>,
    /// Why the player left the game, once they have (see [CR 800.4a]): "When a player leaves
    /// the game, all objects ... owned by that player leave the game". In a game of more than
    /// two the game goes on without them, and they keep their side.
    ///
    /// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<LossReason>,
    /// How many cards are in the player's hand. A client can count the viewer's own from the
    /// objects; this says it for every seat.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hand_count: u8,
    /// The player's cards in the command zone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<ObjectId>,
    /// The commander tax of each card of `command`, in step with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commander_tax: Vec<u8>,
    /// The combat damage each commander has dealt this player over the game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commander_damage: Vec<CommanderDamage>,
}

/// How far a permanent is from satisfying a counted condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConditionProgress {
    pub label: Msg,
    pub count: u32,
    pub of: u8,
    pub description: Msg,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Msg>,
}

impl ConditionProgress {
    /// The line the inspector shows, given the formatted `label`: "Rooms 2/7".
    #[must_use]
    pub fn heading(&self, label: &str) -> String {
        format!("{label} {}/{}", self.count, self.of)
    }
}

/// One object, with its identity only if the viewer knows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag describes independent object state"
)]
pub struct ObjectView {
    pub slot: ObjectId,
    pub zone: ZoneName,
    /// Who owns the card. In a shared-deck game a client never reads it for an object in the
    /// shared library or graveyard ([`PlayerView::shared`]), where it is [`SHARED_PILE_SIDE`],
    /// as `controller` is.
    pub owner: Side,
    /// The player whose zone contains this card, when it differs from its owner.
    /// Only the manual table can put a card in another player's pile or hand. In a shared-deck
    /// game a client never reads it for an object in the shared library or graveyard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_side: Option<Side>,
    pub controller: Side,
    /// The name of the face up, which keys its record in the card store
    /// ([`crate::card_records`]); none for a card the viewer has not seen. A face-down
    /// permanent's controller may look at it (CR 708.5): its card's name, for them.
    pub name: Option<String>,
    /// Which printing of the card's name this slot shows, an index into the printing records of
    /// `vellum_card_records`; none is the card's ordinary printing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing: Option<PrintingIx>,
    /// The other face of a known multi-face card, when one of its faces is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_face: Option<String>,
    /// On the battlefield: this permanent is showing the back face of a transforming
    /// double-faced card ([CR 712.1](https://yawgatog.com/resources/magic-rules/#R7121)).
    /// When true, `other_face` names the front face it transformed from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transformed: bool,
    /// Whether a permanent is face up or face down, part of its status (CR 110.5). A face-down
    /// one is a 2/2 creature with no name or text, whatever its card (CR 708.2a).
    pub facing: Facing,
    pub token: bool,
    /// Number of identical tokens represented by this stack slot (1 for ordinary objects).
    #[serde(default = "super::one_u64", skip_serializing_if = "super::is_one_u64")]
    pub count: u64,
    pub tapped: bool,
    /// Can't attack or use its tap abilities yet (CR 302.6), if it is a creature.
    pub summoning_sick: bool,
    pub damage: i64,
    pub counters: Vec<CounterView>,
    /// On the battlefield, the Saga's final chapter number. Its current lore is in
    /// `counters`, and is zero while there is no lore counter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saga_chapters: Option<u8>,
    /// On the battlefield, a face-up Class's level bars in level order. A bar is an activated
    /// ability ([CR 717.2a]): "[Cost]: This Class’s level becomes N. Activate only if this
    /// Class is level N-1 and only as a sorcery". The paragraphs from a bar up to the next bar
    /// (or the end of the text) say what that level gives, and the paragraphs before the first
    /// bar are level 1's. The highest bar's level is the Class's number of levels.
    ///
    /// [CR 717.2a]: https://yawgatog.com/resources/magic-rules/#R7172a
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub class_bars: Vec<LevelBar>,
    /// On the battlefield: the card types after continuous effects.
    pub types: Vec<CardType>,
    /// On the battlefield: the permanent was cast for its impending cost and is still
    /// counting down as a noncreature.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub impending: bool,
    /// Power and toughness of a creature permanent after continuous effects. For a visible
    /// creature card in a hand, graveyard, exile, or on the stack, the values an ability
    /// of that card defines or sets there.
    pub pt: Option<PowerToughness>,
    /// On the battlefield: the keyword abilities it has after continuous effects, printed and
    /// gained alike ([CR 613.1f](https://yawgatog.com/resources/magic-rules/#R6131f): "Layer
    /// 6: Ability-adding effects, keyword counters, ability-removing effects, and effects that say an object
    /// can't have an ability are applied"), so that one gained until end of turn shows.
    pub keywords: Vec<Keyword>,
    /// Live counts for conditional abilities, shown only when the player inspects the object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condition_progress: Vec<ConditionProgress>,
    /// In its owner's hand, told only to its owner: what casting it would cost now in `{...}`
    /// notation, when cost reductions or increases (CR 601.2f) make that differ from its mana
    /// cost, as affinity for artifacts does. The card in hand shows it in place of the printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// On the battlefield: its face up has a mana ability ([CR 605.1a]): "An activated ability
    /// is a mana ability if it meets all of the following criteria", one of which is that "it
    /// could add mana to a player’s mana pool when it resolves", as a mana rock's or a
    /// Treasure's "{T}: Add" does. The table stands a noncreature artifact with one among the
    /// lands, as a mana source.
    ///
    /// [CR 605.1a]: https://yawgatog.com/resources/magic-rules/#R6051a
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana_ability: bool,
    pub attached_to: Option<ObjectId>,
    /// The permanent that exiled it until it leaves (CR 610.3).
    pub exiled_by: Option<ObjectId>,
    /// The object whose linked ability exiled it, if that object's other abilities may still
    /// find it among the cards "exiled with" it
    /// ([CR 607.2a](https://yawgatog.com/resources/magic-rules/#R6072a)).
    pub exiled_with: Option<ObjectId>,
    /// Phased out ([CR 702.26b]): on the battlefield by its zone, and treated as though it
    /// does not exist.
    ///
    /// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phased_out: bool,
    /// In the merged zone: the merged permanent this card is part of, drawn under it
    /// ([CR 731.2]).
    ///
    /// [CR 731.2]: https://yawgatog.com/resources/magic-rules/#R7312
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<ObjectId>,
    /// On the battlefield, for a card a copy effect gives another card's values: the name of
    /// the card it really is ([CR 707.2]), while `name` is the copied card's.
    ///
    /// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub really: Option<String>,
    /// On the battlefield: the value it chose as it entered, by name ("Red", "Goblin",
    /// "Counterspell", "Another card")
    /// ([CR 614.12a](https://yawgatog.com/resources/magic-rules/#R61412a)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
    /// Rules text and type lines that differ from the printed face. A text change can
    /// alter either (CR 612.1), and a copy exception can add a subtype (CR 707.9b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    /// On the battlefield: the rules text of each ability that another object grants it, one
    /// paragraph each ([CR 113.2c](https://yawgatog.com/resources/magic-rules/#R1132c)), as
    /// The Tabernacle at Pendrell Vale gives every creature an upkeep trigger. The printed
    /// text has no paragraph for them, and `text` stays none: nothing changed the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granted: Vec<String>,
    /// A custom token's colors, including an empty list for colorless tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_colors: Option<Box<[String]>>,
    /// The record key of this token or emblem's printing, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_printing: Option<Box<str>>,
    pub combat: Option<Combat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<RowName>,
    /// Which face the manual table is showing. The engine uses `name` and `facing`.
    #[serde(default, skip_serializing_if = "FaceName::is_front")]
    pub face: FaceName,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_counters: Vec<NamedCounter<i64>>,
    /// The permanent stays tapped the next time it would untap: on the manual table, as its
    /// player marked it; in a game, a tapped permanent with a stun counter (CR 122.1d).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub doesnt_untap: bool,
    /// On the battlefield: the permanent does not untap during its controller's next untap
    /// step ([CR 502.3]), because an effect marked it (Frost Breath, an exerted creature).
    /// MTG Arena shows an exerted creature with a mark of its own. A stun counter is
    /// `doesnt_untap` instead.
    ///
    /// [CR 502.3]: https://yawgatog.com/resources/magic-rules/#R5023
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skips_next_untap: bool,
    /// In the viewer's own hand: the viewer picked it in a hidden pick of the resolution that
    /// is paused, which moves the picked cards once every player has picked ([CR 101.4a]).
    /// The card remains in the hand; never set for an opponent's card, so the other seat cannot
    /// identify which opposing card was chosen early.
    ///
    /// [CR 101.4a]: https://yawgatog.com/resources/magic-rules/#R1014a
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden_pick: bool,
    /// In the viewer's own library: the viewer knows the card and the opponent does not, as
    /// for a card the viewer looks at while resolving a look at the top of their library. The
    /// inspector says so under the card, as MTG Arena's "Private Information" note does.
    /// Never set for the opponent's cards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// In a player's own graveyard: that player may cast or play it from there, under
    /// flashback, escape or another permission, whatever the step and whether they could pay.
    /// The table shows it at the end of its owner's hand row, face up and ringed apart from the
    /// cards really in it, as MTG Arena does. In a shared graveyard it is set only for the
    /// viewer's permissions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub castable_from_graveyard: bool,
    /// In exile: the viewer knows the card's face and has permission to cast a spell face
    /// from there this turn, regardless of the current step or whether they could pay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub castable_from_exile: bool,
    /// In exile: the viewer knows the card's face and has a casting permission that opens
    /// after this turn. If another permission is available this turn, the card is marked
    /// by the current permission instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub castable_from_exile_later: bool,
    /// In exile: the card entered exile during the current turn, for the inspector's
    /// "Entered Exile this turn." line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entered_exile_this_turn: bool,
    /// In exile: the duration of an active casting permission on this card, visible to any
    /// viewer who knows the card's face so the inspector can show "May Play Until End of Turn".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_permission: Option<CastDuration>,
    /// In exile: why the viewer may cast this card from exile, by casting kind, so the table
    /// can show the matching badge (an open book for an adventure, a warp mark for warp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_cast_kind: Option<ExileCastKind>,
    /// On the battlefield: the designations it has that no counter or status shows, a
    /// Class's level, a solved Case and a prepared creature, in that order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designations: Vec<DesignationView>,
}

/// Why an exiled card may be cast from exile, for the badge it wears in the hand fan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExileCastKind {
    /// Resolved as an Adventure (CR 716.3d).
    Adventure,
    /// Exiled by a warp delayed trigger (CR 702.185a).
    Warp,
}

/// How long an active casting permission on an exiled card lasts, for the inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CastDuration {
    /// "Until end of turn" or "this turn" (`Duration::EndOfTurn`).
    EndOfTurn,
}

/// One level bar of a Class ([`ObjectView::class_bars`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelBar {
    /// The level the bar's ability makes the Class, 2 or more.
    pub level: u8,
    /// Which paragraph says the bar: it is the `nth` paragraph, counting from zero, of the
    /// face's rules text that says an activated ability, as `StackItem::Ability` numbers them.
    pub nth: u8,
}

impl ObjectView {
    /// How many levels a Class has: its highest bar's level, or none for an object that shows
    /// no level bars.
    #[must_use]
    pub fn class_level_count(&self) -> Option<u8> {
        self.class_bars.iter().map(|bar| bar.level).max()
    }

    /// The visible level of a Class, including level 1.
    #[must_use]
    pub fn class_level(&self) -> Option<u8> {
        self.designations
            .iter()
            .find_map(|designation| match designation {
                DesignationView::Level { level } => Some(*level),
                _ => None,
            })
    }
}

/// A designation a permanent has. A designation is not a characteristic, a counter or a
/// status, so nothing else in an [`ObjectView`] shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DesignationView {
    /// A Class's level. A Class without a level designation is at level 1 ([CR 717.2d]): "it
    /// is treated as though its level is 1." Shown for every Class, level 1 included.
    ///
    /// [CR 717.2d]: https://yawgatog.com/resources/magic-rules/#R7172d
    Level { level: u8 },
    /// A Case that is solved ([CR 720.3b](https://yawgatog.com/resources/magic-rules/#R7203b)).
    Solved,
    /// A monstrous permanent ([CR 701.37b](https://yawgatog.com/resources/magic-rules/#R70137b)).
    Monstrous,
    /// A land whose earthbend return waits for it to die or be exiled ([CR 701.66a](https://yawgatog.com/resources/magic-rules/#R70166a)),
    /// not a rules designation; Arena badges it (`IEXcjBn3BXk` 57:06.0).
    Earthbent,
    /// A prepared creature ([CR 723.1](https://yawgatog.com/resources/magic-rules/#R7231)),
    /// whose controller may cast the copy of its prepare spell in exile.
    Prepared,
    /// A battle's protector ([CR 310.9](https://yawgatog.com/resources/magic-rules/#R3109)).
    Protector { side: Side },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerToughness {
    pub power: i64,
    pub toughness: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterView {
    pub kind: Counter,
    pub count: i64,
}

/// A creature's part in combat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Combat {
    /// Attacking a player or the named planeswalker or battle, or still in combat after the
    /// target left.
    #[serde(rename_all = "camelCase")]
    Attacking {
        /// The planeswalker or battle it attacks, if it attacks a permanent.
        planeswalker: Option<ObjectId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_departed: Option<bool>,
        blocked: bool,
    },
    /// Blocking the attacker in `attacker`, if it is still in combat.
    #[serde(rename_all = "camelCase")]
    Blocking { attacker: Option<ObjectId> },
}

/// A spell or ability on the stack.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StackItem {
    /// The spell in `slot`, whose object says what it is and who controls it.
    Spell {
        slot: ObjectId,
        targets: Vec<TargetRef>,
        /// The announced value of X.
        x: u64,
        /// The alternative and additional costs it was cast with, in its card's order: what
        /// they change, as an overload cost turns each "target" into "each", its printed text
        /// does not say.
        paid: Vec<PaidCost>,
        /// Number of identical Storm copies or batched spells represented by this entry.
        #[serde(default = "super::one_u64", skip_serializing_if = "super::is_one_u64")]
        count: u64,
    },
    /// The ability at index `ability` of the face named `name` (among the abilities it grants
    /// to other objects, when `granted`), from the object in `source`, which may have left its
    /// zone since; an emblem's ability has none.
    Ability {
        source: Option<ObjectId>,
        ability: u8,
        granted: bool,
        name: String,
        /// A triggered ability rather than an activated one.
        triggered: bool,
        /// Its cost lets permanents be tapped in place of mana, each a pick of its
        /// controller's: the taps are seen before the ability is.
        #[serde(default, rename = "tapsToPay", skip_serializing_if = "Option::is_none")]
        taps_to_pay: Option<bool>,
        /// The chapter number that triggered this ability, including when several
        /// chapters share one paragraph.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter: Option<u8>,
        /// The power required by a crew ability, including abilities a permanent gained.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crew: Option<u8>,
        /// The ability is cycling or typecycling.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycling: bool,
        /// How many paragraphs of its face's text say abilities of its kind (triggered, or
        /// activated) before the one that says it, so the UI finds its paragraph.
        nth: u8,
        /// Its rules text as its definition says it, when the printed text of its face has no
        /// paragraph that says it: an ability another object grants, or one past the printed
        /// paragraphs of its kind, as a token's or an emblem's with no text in the card store
        /// is. None where the UI finds the `nth` paragraph.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        controller: Side,
        /// Present only on manual table markers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        manual: Option<ManualAbility>,
        targets: Vec<TargetRef>,
        /// The announced value of X.
        x: u64,
        /// Number of identical batched triggers represented by this entry.
        #[serde(default = "super::one_u64", skip_serializing_if = "super::is_one_u64")]
        count: u64,
    },
}

impl StackItem {
    /// How many identical spells or triggers this stack entry represents.
    #[must_use]
    pub const fn count(&self) -> u64 {
        match *self {
            Self::Spell { count, .. } | Self::Ability { count, .. } => count,
        }
    }
}

/// An alternative or additional cost a spell was cast with
/// ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b)): "If the spell has
/// alternative or additional costs that will be paid as it's being cast ... the player
/// announces their intentions to pay any or all of those costs".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaidCost {
    Kicker,
    Offspring,
    Impending,
    Overload,
    Evoke,
    /// Cast from a graveyard for its flashback cost
    /// ([CR 702.34a](https://yawgatog.com/resources/magic-rules/#R70234a)).
    Flashback,
    /// Cast from a graveyard for a printed or granted escape cost.
    Escape,
    Replicate,
}

/// A player or an object, as a target or a recipient of damage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TargetRef {
    Player {
        player: Side,
    },
    Object {
        slot: ObjectId,
    },
    /// The activated or triggered ability at `place` on the stack, counted from the bottom
    /// as the view's stack lists it. Only a target is one.
    Ability {
        place: u16,
    },
}

/// Whether a count is zero, which a view leaves out.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference"
)]
const fn is_zero(n: &u8) -> bool {
    *n == 0
}
