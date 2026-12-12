//! The JSON dump of scenarios, for the oracle exporters (architecture §17.2).
//!
//! The scenario value types are `vellum_scenario_types`', which a card crate depends on and
//! which therefore knows no serializer. So this module
//! serializes them from outside: each has a mirror here, `…Def`, a serde remote definition
//! with the type's fields and the dump's attributes. The compiler holds a mirror to its type:
//! it reads every field it lists by name, and matches an enum's variants exhaustively.

use crate::run::oracle_outcome;
use crate::{Position, trace};
use serde::{Serialize, Serializer};
use vellum_card::PlayerDesignation;
use vellum_engine::card::{
    Castings, Colors, FaceIx, Keywords, ManaColor, ObjectAbility, Purpose, Subtype, Subtypes, Types,
};
use vellum_engine::state::CounterKind;
use vellum_engine::{CardTable, DecisionKind, Seat, TurnStep, Zone};
use vellum_scenario_facts as facts;
use vellum_scenario_types::{
    Action, Assertion, Counters, Ending, GameFormat, Permanent, PermanentState, Pick, PlayerSetup,
    Scenario, Setup, SharedSetup, SnapshotRef,
};

/// A value type this module serializes through its mirror. Sealed: the mirrors are here.
pub trait Mirrored {
    #[doc(hidden)]
    fn mirror<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error>;
}

/// A scenario value as JSON, as the dump writes it: a [`Scenario`] as its name, setup and
/// actions, or one [`Action`].
pub struct Json<'a, T>(pub &'a T);

impl<T: Mirrored> Serialize for Json<'_, T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.mirror(s)
    }
}

macro_rules! mirrored {
    ($($type:ty => $mirror:ident),* $(,)?) => {$(
        impl Mirrored for $type {
            fn mirror<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                $mirror::serialize(self, s)
            }
        }
    )*};
}

mirrored! {
    Action => ActionDef,
    SnapshotRef => SnapshotRefDef,
    Counters => CountersDef,
    Permanent => PermanentDef,
    PlayerSetup => PlayerSetupDef,
    Scenario => ScenarioDef,
    SharedSetup => SharedSetupDef,
}

/// A list of mirrored values.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn list<T: Mirrored, S: Serializer>(values: &&'static [T], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(values.iter().map(Json))
}

fn slice_is_empty<T>(slice: &&[T]) -> bool {
    slice.is_empty()
}

/// A player's permanents, plain and otherwise, in battlefield order.
fn all_permanents(player: &PlayerSetup) -> Vec<Permanent> {
    player.all_permanents().collect()
}

#[allow(clippy::ptr_arg)] // the signature `serialize_with` calls
fn permanent_list<S: Serializer>(values: &Vec<Permanent>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(values.iter().map(Json))
}

/// The setups of the players the game seats, in seat order.
fn seated(setup: &Setup) -> Vec<PlayerSetup> {
    setup.players().to_vec()
}

#[allow(clippy::ptr_arg)] // the signature `serialize_with` calls
fn players<S: Serializer>(players: &Vec<PlayerSetup>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(players.iter().map(Json))
}

/// The setup's format: `Constructed`, `SharedDeck` or `Commander`.
fn format_name(setup: &Setup) -> &'static str {
    match (setup.format, setup.shared) {
        (GameFormat::Commander, _) => "Commander",
        (GameFormat::Constructed, Some(_)) => "SharedDeck",
        (GameFormat::Constructed, None) => "Constructed",
    }
}

/// The combat damage a player has been dealt by each seat's commander, as a list of
/// `{"commander": seat, "damage": n}` with an entry for each seat whose commander dealt any.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn commander_damage<S: Serializer>(damage: &[u8; Seat::MAX], s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Dealt {
        commander: u8,
        damage: u8,
    }
    s.collect_seq(
        Seat::ALL
            .into_iter()
            .zip(damage)
            .filter(|&(_, &damage)| damage > 0)
            .map(|(seat, &damage)| Dealt {
                commander: seat.get(),
                damage,
            }),
    )
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `skip_serializing_if` calls
fn no_commander_damage(damage: &[u8; Seat::MAX]) -> bool {
    damage.iter().all(|&n| n == 0)
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `skip_serializing_if` calls
fn is_zero(n: &u8) -> bool {
    *n == 0
}

#[allow(clippy::ref_option)] // the signature `serialize_with` calls
fn optional<T: Mirrored, S: Serializer>(value: &Option<T>, s: S) -> Result<S::Ok, S::Error> {
    value.as_ref().map(Json).serialize(s)
}

#[derive(Serialize)]
#[serde(remote = "Scenario")]
struct ScenarioDef {
    name: &'static str,
    #[serde(with = "SetupDef")]
    setup: Setup,
    #[serde(serialize_with = "list")]
    actions: &'static [Action],
    /// The oracles don't read it.
    #[serde(skip)]
    #[allow(dead_code)]
    interaction: &'static [&'static str],
}

#[derive(Serialize)]
#[serde(remote = "Setup")]
struct SetupDef {
    seed: u64,
    turn: u16,
    #[serde(serialize_with = "seat")]
    active: Seat,
    #[serde(serialize_with = "variant")]
    step: TurnStep,
    /// `Constructed`, `SharedDeck` or `Commander`.
    #[serde(getter = "format_name")]
    format: &'static str,
    /// One entry for each seat the game has, from 2 to 6.
    #[serde(getter = "seated", serialize_with = "players")]
    players: Vec<PlayerSetup>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "optional")]
    shared: Option<SharedSetup>,
    /// `day` or `night`, left out while it is neither.
    #[serde(skip_serializing_if = "is_neither", serialize_with = "time_of_day")]
    day_night: vellum_card::TimeOfDay,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `skip_serializing_if` calls
fn is_neither(time: &vellum_card::TimeOfDay) -> bool {
    *time == vellum_card::TimeOfDay::Neither
}

/// `day`, `night` or `neither`.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn time_of_day<S: Serializer>(time: &vellum_card::TimeOfDay, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match time {
        vellum_card::TimeOfDay::Day => "day",
        vellum_card::TimeOfDay::Night => "night",
        vellum_card::TimeOfDay::Neither => "neither",
    })
}

#[derive(Serialize)]
#[serde(remote = "SharedSetup")]
struct SharedSetupDef {
    library: &'static [&'static str],
    graveyard: &'static [&'static str],
}

#[derive(Serialize)]
#[serde(remote = "PlayerSetup")]
struct PlayerSetupDef {
    life: i16,
    #[serde(skip_serializing_if = "is_zero")]
    speed: u8,
    #[serde(skip_serializing_if = "slice_is_empty", serialize_with = "list")]
    counters: &'static [Counters],
    hand: &'static [&'static str],
    /// The plain permanents and the others together, as one list.
    #[serde(getter = "all_permanents", serialize_with = "permanent_list")]
    battlefield: Vec<Permanent>,
    graveyard: &'static [&'static str],
    exile: &'static [&'static str],
    #[serde(skip_serializing_if = "slice_is_empty")]
    sideboard: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    companion: Option<&'static str>,
    library: &'static [&'static str],
    /// In a Commander game, the player's commander, wherever it starts.
    #[serde(
        getter = "PlayerSetup::commander_card",
        skip_serializing_if = "Option::is_none"
    )]
    commander: Option<&'static str>,
    /// The cards in the player's command zone at the start.
    #[serde(skip_serializing_if = "slice_is_empty")]
    command: &'static [&'static str],
    #[serde(skip_serializing_if = "is_zero")]
    commander_casts: u8,
    #[serde(
        skip_serializing_if = "no_commander_damage",
        serialize_with = "commander_damage"
    )]
    commander_damage: [u8; Seat::MAX],
}

#[allow(clippy::struct_excessive_bools)] // the mirror of a type with as many
#[derive(Serialize)]
#[serde(remote = "Permanent")]
struct PermanentDef {
    card: &'static str,
    tapped: bool,
    #[serde(serialize_with = "face_ix")]
    face: FaceIx,
    #[serde(serialize_with = "optional")]
    counters: Option<Counters>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    exiled_with: &'static [&'static str],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    token: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sick: bool,
}

#[derive(Serialize)]
#[serde(remote = "Counters")]
struct CountersDef {
    #[serde(serialize_with = "variant")]
    kind: CounterKind,
    count: u8,
}

#[derive(Serialize)]
#[serde(remote = "Action", tag = "action")]
pub(crate) enum ActionDef {
    PlayLand {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
    },
    Cast {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        #[serde(serialize_with = "face_ix")]
        face: FaceIx,
        #[serde(serialize_with = "castings")]
        costs: Castings,
    },
    Activate {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        #[serde(serialize_with = "ability_ix")]
        ability: ObjectAbility,
    },
    TurnFaceUp {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
    },
    Companion {
        #[serde(serialize_with = "seat")]
        player: Seat,
    },
    Resolve,
    Concede {
        #[serde(serialize_with = "seat")]
        player: Seat,
    },
    Answer {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        kind: DecisionKind,
        #[serde(with = "PickDef")]
        pick: Pick,
    },
    AdvanceTo {
        turn: u16,
        #[serde(serialize_with = "variant")]
        step: TurnStep,
    },
    Assert {
        #[serde(with = "AssertionDef")]
        assertion: Assertion,
    },
}

#[derive(Serialize)]
#[serde(remote = "Pick", tag = "pick")]
enum PickDef {
    Pass,
    Card {
        card: &'static str,
    },
    Trigger {
        card: &'static str,
        ability: u8,
    },
    Band {
        card: &'static str,
        first: Option<&'static str>,
    },
    AttackAll {
        card: &'static str,
    },
    Cast {
        card: &'static str,
        #[serde(serialize_with = "face_ix")]
        face: FaceIx,
        #[serde(serialize_with = "castings")]
        costs: Castings,
    },
    Number {
        n: u64,
    },
    Yes,
    No,
    Keep,
    Mulligan,
    FreeMulligan,
    Done,
    Player {
        #[serde(serialize_with = "seat")]
        player: Seat,
    },
    DefendingPlayer,
    Plan {
        i: u16,
    },
    Named {
        name: &'static str,
    },
}

/// Colors as the names of each, white first ([`Colors::NAMES`]).
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn color_names<S: Serializer>(colors: &Colors, s: S) -> Result<S::Ok, S::Error> {
    let each = Colors::EACH.iter().zip(Colors::NAMES);
    s.collect_seq(
        each.filter(|(c, _)| colors.intersects(**c))
            .map(|(_, name)| name),
    )
}

#[derive(Serialize)]
#[serde(remote = "SnapshotRef")]
struct SnapshotRefDef {
    #[serde(serialize_with = "variant")]
    zone: Zone,
    #[serde(serialize_with = "seat")]
    player: Seat,
    name: Option<&'static str>,
    index: u16,
}

#[derive(Serialize)]
#[serde(remote = "PermanentState")]
struct PermanentStateDef {
    #[serde(serialize_with = "color_names")]
    colors: Colors,
    #[serde(serialize_with = "type_names")]
    types: Types,
    #[serde(serialize_with = "subtype_names")]
    subtypes: Subtypes,
    all_creature_types: bool,
    #[serde(serialize_with = "keyword_names")]
    keywords: Keywords,
    damage: u8,
    #[serde(serialize_with = "optional")]
    attached_to: Option<SnapshotRef>,
    #[serde(
        serialize_with = "optional_seat",
        skip_serializing_if = "Option::is_none"
    )]
    enchanted_player: Option<Seat>,
    pt: Option<(i8, i8)>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn type_names<S: Serializer>(types: &Types, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(
        Types::NAMED
            .iter()
            .filter(|(flag, _)| types.contains(*flag))
            .map(|(_, name)| name),
    )
}

fn subtype_names<S: Serializer>(subtypes: &Subtypes, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(subtypes.iter().map(Subtype::name))
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
fn keyword_names<S: Serializer>(keywords: &Keywords, s: S) -> Result<S::Ok, S::Error> {
    // The intrinsic abilities of basic land types have no keyword in either oracle.
    let named = |flag| keywords.minus(Keywords::INTRINSIC_MANA).contains(flag);
    s.collect_seq(
        Keywords::NAMED
            .iter()
            .filter(|(flag, _)| named(*flag))
            .map(|(_, name)| name),
    )
}

#[derive(Serialize)]
#[serde(remote = "Assertion", tag = "assert")]
enum AssertionDef {
    /// `day`, `night` or `neither`.
    DayNight {
        #[serde(serialize_with = "time_of_day")]
        time: vellum_card::TimeOfDay,
    },
    Designation {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        designation: PlayerDesignation,
        held: bool,
    },
    Life {
        #[serde(serialize_with = "seat")]
        player: Seat,
        life: i16,
    },
    Speed {
        #[serde(serialize_with = "seat")]
        player: Seat,
        speed: u8,
    },
    Count {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        zone: Zone,
        card: Option<&'static str>,
        count: u8,
    },
    CommanderDamage {
        #[serde(serialize_with = "seat")]
        victim: Seat,
        #[serde(serialize_with = "seat")]
        commander: Seat,
        damage: u8,
    },
    Tapped {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        count: u8,
    },
    TappedMana {
        #[serde(serialize_with = "seat")]
        player: Seat,
        count: u8,
    },
    Decision {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        kind: DecisionKind,
        candidates: u8,
    },
    CastAvailable {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        zone: Zone,
        card: &'static str,
        available: bool,
    },
    ActivationAvailable {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        available: bool,
    },
    Outcome {
        #[serde(with = "EndingDef")]
        outcome: Ending,
    },
    Controls {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        count: u8,
    },
    FaceDown {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        count: u8,
    },
    Attacking {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        count: u8,
    },
    Pt {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        token: bool,
        power: i8,
        toughness: i8,
    },
    Creature {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        creature: bool,
    },
    Monstrous {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        monstrous: bool,
    },
    Subtype {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        #[serde(serialize_with = "variant")]
        subtype: Subtype,
        has: bool,
    },
    Counters {
        #[serde(serialize_with = "seat")]
        player: Seat,
        card: &'static str,
        #[serde(serialize_with = "variant")]
        kind: CounterKind,
        count: u8,
    },
    PlayerCounters {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        kind: CounterKind,
        count: u32,
    },
    Colors {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        zone: Zone,
        card: &'static str,
        #[serde(serialize_with = "color_names")]
        colors: Colors,
    },
    PtIn {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        zone: Zone,
        card: &'static str,
        power: i8,
        toughness: i8,
    },
    PermanentState {
        #[serde(with = "SnapshotRefDef")]
        object: SnapshotRef,
        #[serde(with = "PermanentStateDef")]
        state: PermanentState,
    },
    ManaValue {
        #[serde(with = "SnapshotRefDef")]
        object: SnapshotRef,
        value: u8,
    },
    StackObject {
        depth: u16,
        name: &'static str,
        spell: bool,
        #[serde(serialize_with = "seat")]
        controller: Seat,
    },
    Stack {
        count: u8,
    },
    Library {
        #[serde(serialize_with = "seat")]
        player: Seat,
        top: &'static [&'static str],
    },
    ManaPool {
        #[serde(serialize_with = "seat")]
        player: Seat,
        amounts: [u8; 6],
    },
    Mana {
        #[serde(serialize_with = "seat")]
        player: Seat,
        #[serde(serialize_with = "variant")]
        color: ManaColor,
        amount: u8,
    },
}

#[derive(Serialize)]
#[serde(remote = "Ending", tag = "ending")]
enum EndingDef {
    InProgress,
    Win {
        #[serde(serialize_with = "seat")]
        player: Seat,
    },
    Draw,
}

/// Serializes an engine enum as its variant name, so the scenario types track the engine's
/// without mirroring them.
pub(crate) fn variant<T: std::fmt::Debug, S: Serializer>(
    value: &T,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_str(&format_args!("{value:?}"))
}

/// An ability of a permanent, as `{"Own": i}`, `{"Granted": k}` or, of a card under a merged
/// permanent, `{"Merged": [place, i]}`.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn ability_ix<S: Serializer>(ability: &ObjectAbility, s: S) -> Result<S::Ok, S::Error> {
    match *ability {
        ObjectAbility::Own(i) => s.serialize_newtype_variant("ObjectAbility", 0, "Own", &i.get()),
        ObjectAbility::Granted(k) => s.serialize_newtype_variant("ObjectAbility", 1, "Granted", &k),
        ObjectAbility::Merged(place, i) => {
            s.serialize_newtype_variant("ObjectAbility", 2, "Merged", &[place, i.get()])
        }
        ObjectAbility::Lent(row, k) => {
            s.serialize_newtype_variant("ObjectAbility", 3, "Lent", &[row, k])
        }
    }
}

/// A face, as its index among the card's faces.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn face_ix<S: Serializer>(face: &FaceIx, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(face.get())
}

/// Casting options, as a bitmask over the face's list.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn castings<S: Serializer>(costs: &Castings, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(costs.bits())
}

/// A player, as their seat number.
#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn seat<S: Serializer>(player: &Seat, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u8(player.get())
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // as `serialize_with` calls
pub(crate) fn optional_seat<S: Serializer>(player: &Option<Seat>, s: S) -> Result<S::Ok, S::Error> {
    match player {
        Some(p) => s.serialize_some(&p.get()),
        None => s.serialize_none(),
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature `serialize_with` calls
pub(crate) fn purpose<S: Serializer>(purpose: &Purpose, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(purpose.name())
}

/// A pick as the scenario vocabulary writes it, or null.
#[allow(clippy::ref_option)] // the signature `serialize_with` calls
pub(crate) fn optional_pick<S: Serializer>(pick: &Option<Pick>, s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Written(#[serde(with = "PickDef")] Pick);
    match *pick {
        Some(pick) => s.serialize_some(&Written(pick)),
        None => s.serialize_none(),
    }
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // as `serialize_with` calls
pub(crate) fn optional_purpose<S: Serializer>(
    purpose: &Option<Purpose>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match purpose {
        Some(p) => s.serialize_some(p.name()),
        None => s.serialize_none(),
    }
}

#[allow(clippy::ref_option)] // the signature `serialize_with` calls
pub(crate) fn optional_variant<T: std::fmt::Debug, S: Serializer>(
    value: &Option<T>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => s.serialize_some(&format!("{v:?}")),
        None => s.serialize_none(),
    }
}

/// One scenario as the dump writes it: the card it belongs to, the scenario, and the position
/// each action began from, or why Vellum failed it.
#[derive(Serialize)]
struct Entry<'a> {
    card: &'a str,
    #[serde(flatten, with = "ScenarioDef")]
    scenario: Scenario,
    /// The index of the first of the actions the dump added: the snapshot's assertions.
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace: Option<Vec<Position>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<String>,
    /// What each card the scenario names is, from its definition ([`facts::named`]).
    cards: std::collections::BTreeMap<&'static str, facts::CardFacts>,
}

/// The scenarios of every card, each played on `table`, as a JSON array of `{card, name,
/// setup, actions, snapshot, trace}` objects (`failure` in place of `trace` for a scenario
/// Vellum fails): what `vellum_scenario dump` writes for the oracle exporters (§17.2). Each
/// scenario's actions end with public facts from its final position. Named counts omit cards
/// whose zones could differ because each engine makes its own random discard picks.
pub fn to_json(table: &'static CardTable, cards: &[(&str, &[Scenario])]) -> String {
    let entries: Vec<Entry> = cards
        .iter()
        .flat_map(|&(card, scenarios)| {
            scenarios.iter().map(move |scenario| {
                let cards = facts::named(table.cards(), card, scenario);
                let (scenario, snapshot) = with_snapshot(table, scenario);
                let (trace, failure) = match trace(table, &scenario) {
                    Ok(t) => (Some(t), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                Entry {
                    card,
                    scenario,
                    snapshot,
                    trace,
                    failure,
                    cards,
                }
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).expect("scenarios always serialize")
}

/// `scenario` with the assertions of its final snapshot after its own actions, and the index
/// of the first; unchanged where Vellum fails it, which [`trace`] then reports. The longer list
/// of actions is leaked: the dump is written once.
fn with_snapshot(table: &'static CardTable, scenario: &Scenario) -> (Scenario, Option<usize>) {
    match oracle_outcome(table, scenario) {
        Ok(facts) if !facts.is_empty() => {
            let actions: Vec<Action> = scenario
                .actions
                .iter()
                .copied()
                .chain(facts.into_iter().map(Action::assert))
                .collect();
            let extended = Scenario {
                actions: Vec::leak(actions),
                ..*scenario
            };
            (extended, Some(scenario.actions.len()))
        }
        _ => (*scenario, None),
    }
}
