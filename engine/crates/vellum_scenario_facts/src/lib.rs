//! What the dump says of each card a scenario names: its faces' abilities, costs, casting
//! options and the facts of their effect data, read from the definition alone by a walk
//!. The oracle exporters translate a scenario's decisions
//! into each oracle's terms from these, so they
//! keep no table keyed by card name. Nothing here names a card or adds to the vocabulary.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;

use serde::Serialize;
use serde_json::Value;
use vellum_card::definition::Shape as CardShape;
use vellum_card::{
    Ability, AbilityKind, Amount, BasicLandTypes, Behavior, CardDef, CastingOption, Condition,
    Effect, Face, FaceIx, Filter, ManaColor, ManaCost, ManaSet, Modification, Objects, Players,
    Taken, TargetSpec, Words,
};
use vellum_scenario_types::{Action, Assertion, Pick, Scenario};

mod costs;
#[cfg(test)]
mod tests;

use costs::{cost_facts, part_facts};

/// One card: its faces, front first.
#[derive(Debug, Serialize)]
pub struct CardFacts {
    pub shape: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fuse: bool,
    pub faces: Vec<FaceFacts>,
}

/// One face: its name, its abilities in the order scenarios number them, those it grants to
/// other objects, and its casting options in the order of a `Cast`'s `costs` bits.
#[derive(Debug, Serialize)]
pub struct FaceFacts {
    pub name: &'static str,
    /// An alternate face that can't be cast normally. Kept under its original wire name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transformed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<AbilityFacts>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<AbilityFacts>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub casting: Vec<CastingFacts>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_cost: Vec<PartFacts>,
}

/// One ability.
// A JSON record the oracle tools read: each flag is a field of its own there.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Serialize)]
pub struct AbilityFacts {
    /// As a scenario names it: `Own i` over the face's abilities, or `Grant i` over those it
    /// grants. An object's `Granted k` is the `k`th ability granted to it, counted in the
    /// order granted, so the granting face and its `Grant` index are the game's to say.
    pub index: String,
    /// Spell, Activated, Loyalty, Mana, Triggered, Static or Replacement.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<CostFacts>,
    /// A mana ability's mana.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub produces: Option<ManaFacts>,
    /// A mana ability's "Activate only if you control ...".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conditional: bool,
    /// Whether the ability is labeled Channel in Oracle text.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub channel: bool,
    /// A mana ability's "Spend this mana only ...": its mana remembers a restriction (CR 106.6).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub restricted: bool,
    /// Whether the activated ability says “Activate only once each turn.”
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub once_each_turn: bool,
    /// A boast, exhaust or power-up ability's limit: `Boast`, `Exhaust` or `PowerUp`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<&'static str>,
    /// A spell with this static ability can only be cast without spending mana.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub forbids_spending_mana: bool,
    /// Split second: while the spell is on the stack, players may only activate mana
    /// abilities and take special actions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub split_second: bool,
    /// A triggered ability's event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Whether the ability triggers once for a simultaneous group of matching zone changes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub batched_trigger: bool,
    /// This ability is printed in the previous ability's Oracle paragraph.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shares_paragraph: bool,
    /// A cast option that must have been paid for this trigger to fire.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_if_paid: Option<String>,
    /// Gift's enters trigger (CR 702.174b), which gives the gift and has no Oracle paragraph
    /// of its own: the keyword's line says it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gift: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<TargetFacts>,
    /// Its effect data's instructions, in the order written.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<Instruction>,
    /// A Rust body, which nothing can read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    /// A static ability that sets or adds basic land types, as Blood Moon's or Urborg's:
    /// lands then tap for mana their own text doesn't write, so an exporter can't name the
    /// mana ability a payment taps from a land's text.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changes_land_types: bool,
    /// Mana that replaces the original product of a land's tap ability.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces_land_mana: Option<ManaFacts>,
    /// A replacement effect that may have its permanent enter as a copy of a permanent its
    /// controller chooses (`Rewrite::EnterAsCopy`): Vellum asks one pick of the permanent, or
    /// none, where an oracle may ask whether to copy first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enters_as_copy: bool,
    /// A level up ability (CR 702.87a), which an oracle names by its keyword rather than by
    /// a cost and effect its Oracle text does not write out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub level_up: bool,
    /// "Saddle N" or "Station" (CR 702.171a, CR 702.184a): an ability an oracle names by its
    /// keyword, whose cost crew's or a plain tap's would otherwise read as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap_keyword: Option<String>,
    /// A cycling ability that draws a card (CR 702.29a).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cycling: bool,
    /// The keyword of a special action taken from the hand, "Plot", "Foretell" or "Suspend"
    /// (CR 116.2f, CR 116.2h, CR 116.2k), which an oracle names by its keyword.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_action: Option<&'static str>,
    /// The keyword of an activated ability of a graveyard card that returns it or a copy of
    /// it, "Unearth", "Embalm" or "Eternalize" (CR 702.84a, CR 702.128a, CR 702.129a), which
    /// an oracle names by its keyword.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graveyard_keyword: Option<&'static str>,
    /// Which of reconfigure's two abilities this is (CR 702.151a), "Attach" or "Unattach",
    /// which an oracle names by its keyword rather than as an equip ability.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconfigure: Option<&'static str>,
    /// Whether it is craft's ability (CR 702.167a), which an oracle names by its keyword
    /// line, "Craft with creature {4}{B}".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub craft: bool,
}

/// A cost: its mana in Scryfall's notation, then its other parts in the order printed.
#[derive(Debug, Serialize)]
pub struct CostFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartFacts>,
}

/// One part of a cost that is not mana.
#[derive(Debug, Default, Serialize)]
pub struct PartFacts {
    /// Tap, Sacrifice, Discard, Exile, Reveal or `RemoveCounter`; Loyalty, Life or `OneOf`.
    pub action: String,
    /// Done to the object the cost is on (`This`) or to objects its payer chooses (`Chosen`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counter: Option<String>,
    /// Where chosen objects are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub other: bool,
    /// How many chosen objects pay it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u8>,
    /// Chosen objects of at least this total power, as crew's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_power: Option<u8>,
    /// For "any number of cards with N or more card types among them", N.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_types: Option<u8>,
    /// Chosen objects tapped each for one generic mana, up to this many, as waterbend's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_generic: Option<u8>,
    /// Loyalty counters put on (positive) or removed, or life paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<i16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub one_of: Vec<CostFacts>,
}

/// The mana a mana ability adds: `amount` mana of one of `colors`, a choice when there are
/// several.
#[derive(Debug, Serialize)]
pub struct ManaFacts {
    pub colors: Vec<String>,
    pub amount: u8,
}

/// One casting option, at its bit of a `Cast`'s `costs`.
#[derive(Debug, Serialize)]
pub struct CastingFacts {
    pub bit: usize,
    /// The keyword, the option's `OptionKind`: Kicker, Offspring, Impending, Overload, Evoke and
    /// so on.
    pub keyword: String,
    /// Paid rather than the mana cost; else on top of it.
    pub alternative: bool,
    /// Whether the alternative is offered only in certain game states.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conditional: bool,
    pub cost: CostFacts,
    /// The cost to turn a permanent with morph face up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_up: Option<CostFacts>,
    /// An overload's changed text: the face's ability the spell has instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ability: Option<String>,
}

/// One instance of the word "target".
#[derive(Debug, Serialize)]
pub struct TargetFacts {
    /// What it may choose: Permanent, Spell, `SpellOrPermanent`, `GraveyardCard` or Player.
    pub kind: String,
    pub count: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub other: bool,
}

/// One instruction of effect data. "May", "if", "each player" and sequences are not
/// instructions of their own: they shape those inside them, which say `may` and name the
/// players for whom each is done.
#[derive(Debug, Default, Serialize)]
pub struct Instruction {
    /// The vocabulary's name for it: Scry, Search, Dig, Choose, Unless, Counter, ...
    pub kind: String,
    /// Inside a "[player] may".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub may: bool,
    /// Who does it or has it done to them: You, `EachOpponent`, `EachPlayer`, `ThatPlayer`,
    /// `Target i`, `ControllerOf ...`, `OwnerOf ...`; inside an "each player" its players.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    /// A second set of players, as the player whose library is fatesealed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub others: Option<String>,
    /// What it is done to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub objects: Option<String>,
    /// Its number: a fixed one, or the name of the expression it is read from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<Value>,
    /// How many categories a permanent keep effect asks about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_categories: Option<usize>,
    /// Fixed damage divided among the targets announced during casting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divided: Option<u8>,
    /// How a change of targets changes them: `ChangeTheTarget`, `ChooseNew` or `ChangeOneTo`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// A choice's "you may".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    /// A choice made without revealing it (CR 101.4a), which each player is asked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// A counter a choice requires on an exiled card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exile_counter: Option<String>,
    /// A dig's cards taken into the hand: a number, or `MayReveal` for "you may reveal one".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take: Option<Value>,
    /// A dig's cards put on top of the library before the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<u8>,
    /// A dig's order for the rest, or where a search puts what it finds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<String>,
    /// What "unless [player] pays" asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<CostFacts>,
    /// How an offer to cast a card casts it, other than face up: `Played` for "you may play
    /// the exiled card", which plays a land as a land play.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_face: Option<String>,
}

/// The facts of each card `scenario` of `card` names: its own card, every card of its setup
/// and every card its actions name, with the tokens each can create, by name.
pub fn named(
    cards: &[&'static CardDef],
    card: &str,
    scenario: &Scenario,
) -> BTreeMap<&'static str, CardFacts> {
    let known = known(cards);
    let mut names: Vec<&'static str> = known.get(card).map(|def| def.name).into_iter().collect();
    for player in scenario.setup.players() {
        names.extend(player.hand);
        names.extend(player.command);
        names.extend(player.commander);
        names.extend(player.graveyard);
        names.extend(player.exile);
        names.extend(player.library);
        names.extend(player.sideboard);
        for permanent in player.all_permanents() {
            names.push(permanent.card);
            names.extend(permanent.exiled_with);
        }
    }
    names.extend(scenario.actions.iter().filter_map(action_card));
    let mut out = BTreeMap::new();
    while let Some(name) = names.pop() {
        let Some(&def) = known.get(name) else {
            continue;
        };
        if out.contains_key(def.name) {
            continue;
        }
        names.extend(def.tokens.iter().map(|token| token.name));
        out.insert(def.name, card_facts(def));
    }
    out
}

/// The card an action names, if any.
fn action_card(action: &Action) -> Option<&'static str> {
    match *action {
        Action::PlayLand { card, .. }
        | Action::Cast { card, .. }
        | Action::Activate { card, .. }
        | Action::TurnFaceUp { card, .. }
        | Action::Assert {
            assertion:
                Assertion::CastAvailable { card, .. } | Assertion::ActivationAvailable { card, .. },
        }
        | Action::Answer {
            pick: Pick::Cast { card, .. } | Pick::Trigger { card, .. },
            ..
        } => Some(card),
        _ => None,
    }
}

/// Every card of `cards` and every token or emblem one can create, by name.
fn known(cards: &[&'static CardDef]) -> HashMap<&'static str, &'static CardDef> {
    let mut known = HashMap::new();
    let mut work: Vec<&'static CardDef> = cards.to_vec();
    while let Some(def) = work.pop() {
        if known.insert(def.name, def).is_none() {
            work.extend(def.tokens);
        }
    }
    known
}

/// The facts of one card.
pub fn card_facts(def: &'static CardDef) -> CardFacts {
    CardFacts {
        shape: variant(&def.shape),
        fuse: matches!(def.shape, CardShape::Split { fuse: true }),
        faces: def
            .face_ixs()
            .map(|ix| {
                face_facts(
                    def.face_name(ix),
                    def.face(ix),
                    ix == FaceIx::BACK
                        && !def.shape.can_cast_back()
                        && !def.face(ix).is_prototyped()
                        && !def.face(ix).is_bestowed(),
                )
            })
            .collect(),
    }
}

fn face_facts(name: &'static str, face: &'static Face, transformed: bool) -> FaceFacts {
    let numbered = |prefix: &str, abilities: &'static [Ability]| {
        abilities
            .iter()
            .enumerate()
            .map(|(i, ability)| ability_facts(format!("{prefix} {i}"), face, ability))
            .collect()
    };
    FaceFacts {
        name,
        transformed,
        abilities: numbered("Own", face.abilities),
        grants: numbered("Grant", face.grants),
        casting: face
            .casting
            .iter()
            .enumerate()
            .map(|(bit, &option)| casting_facts(bit, option))
            .collect(),
        additional_cost: face.additional_cost.iter().map(part_facts).collect(),
    }
}

fn ability_facts(index: String, face: &Face, ability: &Ability) -> AbilityFacts {
    let kind = match ability.kind() {
        AbilityKind::Activated if ability.is_loyalty() => "Loyalty",
        AbilityKind::Spell => "Spell",
        AbilityKind::Activated => "Activated",
        AbilityKind::Mana => "Mana",
        AbilityKind::Triggered => "Triggered",
        AbilityKind::Static => "Static",
        AbilityKind::Replacement => "Replacement",
        AbilityKind::ManaChange => "ManaChange",
    };
    let mut instructions = Vec::new();
    let custom = match ability.body() {
        Behavior::Data(effect) => {
            walk(effect, &Shape::default(), &mut instructions);
            false
        }
        Behavior::Custom(_) => true,
    };
    // A modal spell's instructions are those of its modes, in printed order, so that code
    // that asks what a card does finds the instructions of every mode.
    if let Some(modal) = ability.modes() {
        for mode in modal.modes {
            walk(mode.effect, &Shape::default(), &mut instructions);
        }
    }
    AbilityFacts {
        index,
        kind,
        cost: cost_facts(ability.cost()),
        produces: (ability.kind() == AbilityKind::Mana).then(|| mana_facts(ability.produces())),
        conditional: ability.only_if_you_control().is_some(),
        channel: ability.is_channel(),
        restricted: ability.spend().is_some(),
        once_each_turn: ability.is_once_each_turn(),
        limit: ability.limit().keyword_name(),
        forbids_spending_mana: ability.forbids_spending_mana(),
        split_second: ability.is_split_second(),
        trigger: ability.trigger().map(|trigger| variant(&trigger.event)),
        batched_trigger: ability.trigger().is_some_and(|trigger| trigger.batched),
        shares_paragraph: ability.shares_paragraph(),
        trigger_if_paid: match ability.condition() {
            Some(Condition::Paid(kind)) if ability.trigger().is_some() => Some(format!("{kind:?}")),
            _ => None,
        },
        gift: ability.gift().is_some_and(|(_, permanent)| permanent),
        targets: ability.targets().iter().map(target_facts).collect(),
        instructions,
        custom,
        changes_land_types: ability.layer().is_some_and(|spec| {
            spec.modifications.iter().any(|m| match *m {
                Modification::SetLandTypeWords(_) => true,
                // The card's text as printed: what scenarios are made from.
                Modification::AddSubtypeWord(word) => {
                    BasicLandTypes::of_subtype(word.read(&Words::NONE)).is_some()
                }
                _ => false,
            })
        }),
        replaces_land_mana: match ability.changes_mana() {
            Some(vellum_card::ManaChange::ReplaceIfAtLeast { replacement, .. }) => {
                Some(mana_facts(*replacement))
            }
            _ => None,
        },
        enters_as_copy: ability
            .replacement()
            .is_some_and(|r| matches!(r.rewrite, vellum_card::Rewrite::EnterAsCopy { .. })),
        level_up: ability.is_level_up(),
        tap_keyword: match ability.saddle_value() {
            Some(n) => Some(format!("Saddle {n}")),
            None => ability.is_station().then(|| "Station".to_owned()),
        },
        cycling: ability.is_cycling() && ability.typecycling_filter().is_none(),
        special_action: if ability.is_plot() {
            Some("Plot")
        } else if ability.is_foretell() {
            Some("Foretell")
        } else if ability.suspend_time().is_some() {
            Some("Suspend")
        } else {
            None
        },
        graveyard_keyword: if ability.unearth_exile_index().is_some() {
            Some("Unearth")
        } else {
            ability.graveyard_copy(face).map(|copy| match copy {
                vellum_card::GraveyardCopy::Embalm => "Embalm",
                vellum_card::GraveyardCopy::Eternalize => "Eternalize",
            })
        },
        reconfigure: match (ability.is_reconfigure(), ability.is_reconfigure_unattach()) {
            (true, true) => Some("Unattach"),
            (true, false) => Some("Attach"),
            (false, _) => None,
        },
        craft: ability.is_craft(),
    }
}

/// What the instructions around one say of it.
#[derive(Clone, Default)]
struct Shape {
    may: bool,
    /// Inside an "each player": who [`Players::ThatPlayer`] stands for.
    that_player: Option<String>,
}

/// Appends the instructions of `effect` to `out`, in the order written.
fn walk(effect: &Effect, shape: &Shape, out: &mut Vec<Instruction>) {
    match *effect {
        Effect::Sequence(effects) => {
            for effect in effects {
                walk(effect, shape, out);
            }
        }
        Effect::If {
            then, otherwise, ..
        } => {
            walk(then, shape, out);
            if let Some(otherwise) = otherwise {
                walk(otherwise, shape, out);
            }
        }
        // "Roll a d20", then the instructions of every row of its results table.
        Effect::RollDie(vellum_card::Roll { results, .. }) => {
            out.push(instruction("RollDie", shape));
            for row in results {
                for effect in row.effect {
                    walk(effect, shape, out);
                }
            }
        }
        Effect::Repeat {
            body,
            stop: vellum_card::Stop::UnlessThen { then, .. },
            ..
        } => {
            walk(body, shape, out);
            walk(then, shape, out);
        }
        Effect::May { effect, .. } => {
            let inner = Shape {
                may: true,
                ..shape.clone()
            };
            walk(effect, &inner, out);
        }
        Effect::ForEachPlayer { players, effect } => {
            let inner = Shape {
                that_player: Some(players_name(&players, shape)),
                ..shape.clone()
            };
            walk(effect, &inner, out);
        }
        // "For each of those cards", then what is done for each.
        Effect::ForEachObject { objects, effect } => {
            out.push(Instruction {
                objects: Some(objects_name(&objects)),
                ..instruction("ForEachObject", shape)
            });
            walk(effect, shape, out);
        }
        Effect::Unless {
            effect,
            player,
            cost,
        } => {
            out.push(Instruction {
                cost: cost_facts(&cost),
                player: Some(players_name(&player, shape)),
                ..instruction("Unless", shape)
            });
            walk(effect, shape, out);
        }
        _ => out.push(leaf(effect, shape)),
    }
}

fn instruction(kind: &str, shape: &Shape) -> Instruction {
    Instruction {
        kind: kind.to_owned(),
        may: shape.may,
        ..Instruction::default()
    }
}

/// An instruction with nothing inside it: its operands, and what its kind says besides.
fn leaf(effect: &Effect, shape: &Shape) -> Instruction {
    let operands = effect.operands();
    // Preserve the two instruction names in dumps used by scenario exporters.
    let kind = match effect {
        Effect::ReturnTransformed { under: Some(_), .. } => "ReturnTransformedUnder".to_owned(),
        // A keyword-defined instruction by its keyword's name, as "Bolster".
        Effect::Keyword(keyword) => variant(keyword),
        // An instruction about the stack by its own name, as "Ward".
        Effect::OnStack(stack) => variant(stack),
        _ => variant(effect),
    };
    let mut out = Instruction {
        player: operands.players.map(|p| players_name(p, shape)),
        others: operands.others.map(|p| players_name(p, shape)),
        objects: operands.objects.map(objects_name),
        count: operands.amount.map(amount_value),
        kind,
        may: shape.may,
        ..Instruction::default()
    };
    match *effect {
        Effect::Choose {
            among,
            optional,
            hidden,
            ..
        } => {
            out.optional = optional;
            out.hidden = hidden;
            if let Objects::All {
                zone: vellum_card::Zone::Exile,
                filter,
            } = among
            {
                let filters = match &filter {
                    Filter::All(filters) => filters,
                    filter => std::slice::from_ref(filter),
                };
                out.exile_counter = filters.iter().find_map(|filter| match filter {
                    Filter::WithCounter(kind) => Some(variant(kind)),
                    _ => None,
                });
            }
        }
        Effect::OnStack(vellum_card::StackEffect::ChangeTargets { how, .. }) => {
            out.change = Some(variant(&how));
        }
        Effect::KeepByTypeSacrificeRest { types, .. } => {
            out.keep_categories = Some(types.len());
        }
        Effect::MayCast { face, .. } if face != vellum_card::CastFace::Up => {
            out.cast_face = Some(variant(&face));
        }
        Effect::Dig {
            take,
            top,
            top_optional,
            rest,
            ..
        } => {
            out.take = Some(match take {
                Taken::None => Value::from(0),
                Taken::Put(n) => Value::from(n),
                Taken::PutIf { base, instead, .. } => {
                    serde_json::json!({ "base": base, "instead": instead })
                }
                Taken::MayReveal(_) => Value::from("MayReveal"),
                Taken::MayTakeRevealed(_) => Value::from("MayTakeRevealed"),
                Taken::OneOfEachType => Value::from("OneOfEachType"),
                Taken::ExileFaceDown => Value::from("ExileFaceDown"),
            });
            out.top = (top > 0).then_some(top);
            out.optional = top_optional;
            out.rest = Some(match rest {
                vellum_card::LibraryRest::Bottom(order) => variant(&order),
                vellum_card::LibraryRest::Top => "Top".to_owned(),
                vellum_card::LibraryRest::Graveyard => "Graveyard".to_owned(),
                vellum_card::LibraryRest::Exile => "Exile".to_owned(),
            });
        }
        Effect::Search { found, .. } | Effect::SearchZones { found, .. } => {
            out.rest = Some(variant(&found));
        }
        // "You may pay {1}{C}": the mana, as an "unless" names its cost.
        Effect::MayPay { cost, .. } => {
            out.cost = mana_text(cost).map(|mana| CostFacts {
                mana: Some(mana),
                parts: Vec::new(),
            });
        }
        Effect::DealDamage {
            to: vellum_card::Recipients::Divided { total, .. },
            ..
        } => {
            out.divided = Some(total);
        }
        _ => {}
    }
    out
}

fn players_name(players: &Players, shape: &Shape) -> String {
    match *players {
        Players::ThatPlayer => shape
            .that_player
            .clone()
            .unwrap_or_else(|| "ThatPlayer".to_owned()),
        Players::Target(i) => format!("Target {}", i.get()),
        Players::ControllerOf(objects) => format!("ControllerOf {}", objects_name(&objects)),
        Players::OwnerOf(objects) => format!("OwnerOf {}", objects_name(&objects)),
        Players::Enchanted => "Enchanted".to_owned(),
        Players::DefendingPlayer => "DefendingPlayer".to_owned(),
        Players::GiftRecipient => "GiftRecipient".to_owned(),
        Players::SubgameNonwinners => "SubgameNonwinners".to_owned(),
        Players::EachOther(players) => format!("EachOther {}", players_name(players, shape)),
        Players::You | Players::EachOpponent | Players::EachPlayer => variant(players),
    }
}

fn objects_name(objects: &Objects) -> String {
    match *objects {
        Objects::Target(i) => format!("Target {}", i.get()),
        Objects::InZoneOf { zone, .. } => format!("InZoneOf {}", variant(&zone)),
        Objects::All { zone, .. } => format!("All {}", variant(&zone)),
        _ => variant(objects),
    }
}

fn amount_value(amount: &Amount) -> Value {
    match *amount {
        Amount::Fixed(n) => Value::from(n),
        _ => Value::from(variant(amount)),
    }
}

/// `None` for a cost of nothing.
fn casting_facts(bit: usize, option: CastingOption) -> CastingFacts {
    CastingFacts {
        bit,
        keyword: variant(&option.option_kind()),
        alternative: option.is_alternative(),
        conditional: matches!(
            option,
            CastingOption::Alternative {
                condition: Some(_),
                ..
            }
        ),
        cost: CostFacts {
            mana: mana_text(option.cost()),
            parts: option.parts().iter().map(part_facts).collect(),
        },
        turn_up: if let CastingOption::Morph(cost) = option {
            cost_facts(&cost)
        } else {
            None
        },
        ability: match option {
            CastingOption::Overload { ability, .. } => Some(format!("Own {}", ability.get())),
            _ => None,
        },
    }
}

fn target_facts(spec: &TargetSpec) -> TargetFacts {
    TargetFacts {
        kind: variant(&spec.kind),
        count: spec.count,
        optional: spec.optional,
        other: spec.other,
    }
}

const COLORS: [(ManaColor, &str); 6] = [
    (ManaColor::White, "W"),
    (ManaColor::Blue, "U"),
    (ManaColor::Black, "B"),
    (ManaColor::Red, "R"),
    (ManaColor::Green, "G"),
    (ManaColor::Colorless, "C"),
];

fn mana_facts(mana: ManaSet) -> ManaFacts {
    ManaFacts {
        colors: COLORS
            .iter()
            .filter(|(color, _)| mana.includes(*color))
            .map(|(color, _)| variant(color))
            .collect(),
        amount: mana.amount,
    }
}

/// A mana cost in Scryfall's notation, as "{X}{2}{W}{U}" or "{1}{W/B}{W/B}", as the card
/// renderer writes it; `None` for no mana at all.
fn mana_text(cost: ManaCost) -> Option<String> {
    (!cost.is_zero()).then(|| vellum_card::render::mana_text(cost))
}

/// The name of a value's enum variant, from its `Debug` form.
fn variant(value: &impl Debug) -> String {
    let debug = format!("{value:?}");
    let end = debug
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(debug.len());
    debug[..end].to_owned()
}
