//! Constructors for views that have no rules engine behind them.

use crate::script::Script;

use super::{
    Declaration, FaceName, Facing, ManaPool, ManualAbility, ObjectId, ObjectView, PlayerState,
    PlayerView, Players, Side, StackItem, Status, Step, StepSet, StopsSetting, TurnView, ZoneName,
};

impl PlayerView {
    /// An empty view for a live manual table. The caller supplies the public player states.
    pub fn neutral(you: PlayerState, opponent: PlayerState) -> Self {
        Self {
            status: Status::Free,
            handling: None,
            pending_attackers: None,
            turn: TurnView {
                number: 0,
                own_number: 0,
                active: Side::YOU,
                step: Step::Untap,
                priority: None,
                starting: None,
                flip_winner: None,
                controlled_by: None,
                next_active: None,
            },
            players: Players::two(you, opponent),
            shared: None,
            battlefield: Vec::new(),
            objects: Vec::new(),
            stack: Vec::new(),
            stops: StopsSetting {
                full_control: false,
                yours: StepSet::default(),
                theirs: StepSet::default(),
                auto_tap: true,
                auto_order: true,
                auto_replacement: true,
            },
            events: Vec::new(),
            undone: false,
            script: None,
            table: None,
        }
    }
}

impl PlayerState {
    /// A player's life total with empty zones and no engine state.
    pub fn neutral(life: i64) -> Self {
        Self {
            life,
            mana: ManaPool::default(),
            lands_played: 0,
            land_plays_left: 0,
            mulligans: 0,
            mulligan: Declaration::Kept,
            library: Vec::new(),
            graveyard: Vec::new(),
            emblems: Vec::new(),
            named_counters: Vec::new(),
            designations: Vec::new(),
            companion: None,
            dungeon: None,
            completed_dungeons: 0,
            completed_dungeon_names: Vec::new(),
            left: None,
            hand_count: 0,
            command: Vec::new(),
            commander_tax: Vec::new(),
            commander_damage: Vec::new(),
        }
    }
}

impl ObjectView {
    /// A face-up, nameless card in `zone` that `side` owns and controls, with nothing on it.
    pub fn neutral(slot: ObjectId, zone: ZoneName, side: Side) -> Self {
        Self::hidden(slot, zone, side, side)
    }

    /// A card whose identity this viewer knows.
    pub fn card(
        slot: ObjectId,
        name: impl Into<String>,
        zone: ZoneName,
        controller: Side,
        owner: Side,
    ) -> Self {
        Self {
            name: Some(name.into()),
            ..Self::hidden(slot, zone, controller, owner)
        }
    }

    /// A card whose identity this viewer does not know.
    pub fn hidden(slot: ObjectId, zone: ZoneName, controller: Side, owner: Side) -> Self {
        Self {
            slot,
            zone,
            owner,
            zone_side: None,
            controller,
            name: None,
            printing: None,
            other_face: None,
            transformed: false,
            facing: Facing::Up,
            token: false,
            count: 1,
            tapped: false,
            summoning_sick: false,
            damage: 0,
            counters: Vec::new(),
            saga_chapters: None,
            class_bars: Vec::new(),
            types: Vec::new(),
            pt: None,
            keywords: Vec::new(),
            condition_progress: Vec::new(),
            cost: None,
            mana_ability: false,
            attached_to: None,
            exiled_by: None,
            exiled_with: None,
            phased_out: false,
            impending: false,
            part_of: None,
            really: None,
            chosen: None,
            text: None,
            type_line: None,
            granted: Vec::new(),
            custom_colors: None,
            token_printing: None,
            combat: None,
            note: None,
            pinned: None,
            face: FaceName::Front,
            named_counters: Vec::new(),
            doesnt_untap: false,
            skips_next_untap: false,
            hidden_pick: false,
            private: false,
            castable_from_graveyard: false,
            castable_from_exile: false,
            castable_from_exile_later: false,
            entered_exile_this_turn: false,
            exile_permission: None,
            exile_cast_kind: None,
            designations: Vec::new(),
        }
    }
}

impl Script {
    /// A script with no reset, no beats and no timing.
    pub fn empty() -> Self {
        Self {
            reset: None,
            beats: Vec::new(),
            timing: Vec::new(),
        }
    }
}

/// What the viewer knows of a manual marker's source when it was placed.
pub struct MarkerPreview {
    pub name: String,
    pub face: FaceName,
    pub text: String,
}

impl StackItem {
    /// The stable number assigned by a manual table, if this is one of its markers.
    pub fn marker_id(&self) -> Option<u32> {
        match self {
            Self::Ability { manual, .. } => manual.map(|marker| marker.id),
            Self::Spell { .. } => None,
        }
    }

    /// A spell on the stack with no rules-engine casting choices.
    pub fn spell(slot: ObjectId) -> Self {
        Self::Spell {
            slot,
            targets: Vec::new(),
            x: 0,
            paid: Vec::new(),
            count: 1,
        }
    }

    /// A manual marker. The adapter supplies an origin while the source is on the
    /// table and a captured name, face, and text only when the viewer knows them.
    pub fn ability(
        id: u32,
        source: Option<ObjectId>,
        preview: Option<MarkerPreview>,
        controller: Side,
    ) -> Self {
        let (name, face, text) = match preview {
            Some(MarkerPreview { name, face, text }) => (name, Some(face), text),
            None => (String::new(), None, String::new()),
        };
        Self::Ability {
            source: source.filter(|_| face.is_some()),
            ability: 0,
            granted: false,
            name,
            triggered: false,
            taps_to_pay: None,
            chapter: None,
            crew: None,
            cycling: false,
            nth: 0,
            text: Some(text),
            controller,
            manual: Some(ManualAbility { id, face }),
            targets: Vec::new(),
            x: 0,
            count: 1,
        }
    }
}
