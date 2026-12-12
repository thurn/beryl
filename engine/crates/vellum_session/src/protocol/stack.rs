//! Spells and abilities as they appear on the stack, including their paid costs.

use vellum_engine::card::{
    Amount, Behavior, CastingIx, CastingOption, Effect, FaceAbility, Measure,
};
use vellum_engine::layout::Queue;
use vellum_engine::stacks::TriggerBatch as _;
use vellum_engine::state::{AbilityTarget, StackEntry};
use vellum_engine::{GameTable, Layout, Observation, SlotId, UnsignedNumber as _};

use super::build::{ability_order, name};
use super::{ObjectId, PaidCost, StackItem, TargetRef, side};

/// The costs the spell `e` was cast with: a flashback cost, which is an alternative cost
/// ([CR 702.34a](https://yawgatog.com/resources/magic-rules/#R70234a)), or else the options of
/// its face that were paid.
fn paid_costs<L: Layout>(t: &GameTable, e: &StackEntry<L>, flashback: bool) -> Vec<PaidCost> {
    let face = t.def(e.card()).face(e.face());
    if flashback {
        let mut paid = vec![PaidCost::Flashback];
        if e.costs()
            .paid(face)
            .any(|option| matches!(option, CastingOption::Replicate(_)))
        {
            paid.push(PaidCost::Replicate);
        }
        return paid;
    }
    let mut kicked = false;
    let mut paid: Vec<_> = e
        .costs()
        .paid(face)
        .filter_map(|option| match option {
            CastingOption::Kicker { .. } => (!kicked).then(|| {
                kicked = true;
                PaidCost::Kicker
            }),
            CastingOption::Offspring(_) => Some(PaidCost::Offspring),
            CastingOption::Impending { .. } => Some(PaidCost::Impending),
            CastingOption::Overload { .. } => Some(PaidCost::Overload),
            CastingOption::Evoke { .. } => Some(PaidCost::Evoke),
            CastingOption::Replicate(_) => Some(PaidCost::Replicate),
            // No keyword names it, so Arena tags nothing: Force of Will cast for its
            // alternative cost is a plain Force of Will on the stack. A mutating spell
            // shows its target instead.
            CastingOption::Alternative { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Escape { .. }
            // The flashback replacement on the spell tags it, printed or granted.
            | CastingOption::Flashback { .. }
            | CastingOption::Mutate { .. }
            | CastingOption::Morph(_)
            | CastingOption::Megamorph(_)
            | CastingOption::Disguise(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            // No tag until each mechanism is built.
            | CastingOption::Madness(_)
            | CastingOption::Foretell(_)
            | CastingOption::Blitz { .. }
            | CastingOption::Emerge { .. }
            | CastingOption::Bestow(_)
            | CastingOption::Disturb(_)
            | CastingOption::Retrace
            | CastingOption::Bargain
            | CastingOption::Gift
            | CastingOption::Casualty(_)
            | CastingOption::Buyback(_)
            | CastingOption::Entwine { .. }
            | CastingOption::Multikicker(_)
            | CastingOption::Aftermath => None,
        })
        .collect();
    if e.costs().pays_escape(face) {
        paid.push(PaidCost::Escape);
    }
    paid
}

/// A spell or ability on the stack as the viewer of `obs` sees it. Whether a flashback
/// cost was paid for a spell is the game's to say while the spell is on the stack.
pub(super) fn stack_item<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    e: &StackEntry<L>,
) -> StackItem {
    let flashback = e
        .spell()
        .is_some_and(|spell| vellum_engine::flashback_paid(obs.shown(), spell));
    stack_item_cast(t, obs, e, flashback)
}

fn stack_targets<L: Layout>(obs: Observation<'_, L>, e: &StackEntry<L>) -> Vec<TargetRef> {
    // An ability target whose ability has left the stack names nothing to show.
    e.targets
        .iter()
        .filter_map(
            |target| match (target.as_player(), target.as_object(), target.as_ability()) {
                (Some(player), _, _) => Some(TargetRef::Player {
                    player: side(obs, player),
                }),
                (None, Some(o), _) => Some(TargetRef::Object {
                    slot: ObjectId(o.slot.num()),
                }),
                (None, None, Some(AbilityTarget::At(place))) => Some(TargetRef::Ability {
                    place: u16::try_from(place).expect("a stack place fits"),
                }),
                (None, None, Some(AbilityTarget::Gone)) => None,
                (None, None, None) => unreachable!("a target is a player, an object or an ability"),
            },
        )
        .collect()
}

/// [`stack_item`] for a spell known to have been cast for a flashback cost or not, as its
/// cast said.
pub(super) fn stack_item_cast<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    e: &StackEntry<L>,
    flashback: bool,
) -> StackItem {
    let targets = stack_targets(obs, e);
    let source = e.object().map(|r| ObjectId(r.slot.num()));
    if e.spell().is_some() {
        return StackItem::Spell {
            slot: source.expect("a spell's card"),
            targets,
            x: e.x.to_u64(),
            paid: paid_costs(t, e, flashback),
            count: e.batch.count(),
        };
    }
    let def = t.def(e.card());
    let face = def.face(e.face());
    let words = obs.entry_words(e);
    let id = e.ability();
    let (index, granted, (triggered, nth), ability) = if let Some(id) = id {
        let (index, list, granted) = match id {
            FaceAbility::Own(i) => (i.get(), face.abilities, false),
            FaceAbility::Grant(i) => (i.get(), face.grants, true),
        };
        (index, granted, ability_order(list, index), face.ability(id))
    } else {
        let vellum_engine::state::StackItem::Triggered { of, .. } = e.item else {
            unreachable!("a casting option creates a triggered ability")
        };
        let ability = of.ability.of_face(face);
        (of.ability.number(), false, (true, 0), ability)
    };
    let chapter = ability.chapter_numbers().and_then(|(first, last)| {
        let number = u8::try_from(e.info()?.amount.to_u64()).ok()?;
        (first..=last).contains(&number).then_some(number)
    });
    // Both Mobilize triggers use the keyword and count
    // (G-0349Izc0U 3:24.0 and 3:32.5).
    let text = if let Some(FaceAbility::Own(index)) = id
        && let Some(label) = vellum_card::render::mobilize_trigger_label(face, index)
    {
        Some(label)
    } else if chapter.is_some() || ability.room_of().is_some() {
        // A chapter's badge has its number, so its plate drops it; a room keeps its name.
        let mut text = vellum_card::render::render_ability_of_read(def, e.face(), ability, &words);
        let symbols = chapter
            .and(text.split_once(" — "))
            .map(|(s, _)| s.len() + " — ".len());
        text.drain(..symbols.unwrap_or(0));
        Some(text)
    } else if let Some(id) = id {
        super::rules_text::unprinted_read(t, e.card(), e.face(), id, &words)
    } else {
        Some(vellum_card::render::render_ability_read(ability, &words))
    };
    let crew = match ability.cost().measure() {
        Some(Measure::TotalPower(power)) => Some(power),
        _ => None,
    };
    // The crew ability on Arena's stack shows just its keyword and cost (UrGalw_f35w 57:11.5).
    let text = if crew.is_some() && !granted {
        Some(vellum_card::render::render_ability_read(ability, &words))
    } else {
        text
    };
    // Arena gives the storm trigger a plate that says only "Storm"
    // (`3SEgIYXJgdQ 44:47.5`, `G-0349Izc0U 11:59.0`).
    let text = if matches!(
        ability.body(),
        Behavior::Data(Effect::CopySpell {
            count: Amount::SpellsCastBefore,
            ..
        })
    ) {
        Some(vellum_card::render::render_ability_read(ability, &words))
    } else {
        text
    };
    let replicate = replicate_text(def, e.face(), ability);
    let (source, name, text) = earthbend_plate(t, obs, e).map_or_else(
        || (source, def.face_name(e.face()).to_owned(), text),
        |(land, name, words)| (Some(land), name, Some(words)),
    );
    StackItem::Ability {
        source,
        ability: index,
        granted,
        name,
        triggered,
        taps_to_pay: matches!(ability.cost().measure(), Some(Measure::ForGeneric(_)))
            .then_some(true),
        chapter,
        crew,
        cycling: ability.is_cycling(),
        nth,
        text: replicate.or_else(|| warp_trigger_text(e, face)).or(text),
        controller: side(obs, e.controller()),
        manual: None,
        targets,
        x: e.x.to_u64(),
        count: e.batch.count(),
    }
}

/// Arena's replicate ability shows the printed keyword and cost (`yvNZVakbnrQ 46:04.5`).
fn replicate_text(
    def: &vellum_engine::card::CardDef,
    face_ix: vellum_engine::card::FaceIx,
    ability: &vellum_engine::card::Ability,
) -> Option<String> {
    if !ability.is_replicate() {
        return None;
    }
    def.face(face_ix)
        .casting
        .iter()
        .copied()
        .find_map(|option| match option {
            CastingOption::Replicate(_) => {
                vellum_card::render::render_casting_option(def, face_ix, option)
            }
            _ => None,
        })
}

/// Arena uses warp's reminder words for its delayed trigger (`EyXrltZ1IBE` 5:48).
fn warp_trigger_text<L: Layout>(
    e: &StackEntry<L>,
    face: &vellum_engine::card::Face,
) -> Option<String> {
    let vellum_engine::state::StackItem::Triggered { of, .. } = e.item else {
        return None;
    };
    face.casting.iter().enumerate().any(|(index, option)| {
        matches!(option, CastingOption::Warp(_))
            && u8::try_from(index).is_ok_and(|index| {
                of.ability == vellum_engine::state::TriggeredAbility::from_casting(CastingIx::new(index))
            })
    }).then(|| "Exile this at the beginning of the next end step. You may cast it from exile on a later turn.".to_owned())
}

/// The land earthbend's delayed ability returns, if `e` is that ability: the card the ability
/// carries, in the graveyard or exile it went to. The stack shows the ability as that land's,
/// and a prompt that targets the ability names it so.
pub(super) fn earthbent_land<L: Layout>(e: &StackEntry<L>) -> Option<L::Slot> {
    match e.item {
        vellum_engine::state::StackItem::Triggered { of, info } if of.ability.is_earthbend() => {
            info.object.map(|land| land.slot)
        }
        _ => None,
    }
}

/// Earthbend's delayed ability, shown as MTG Arena shows it: over the picture of the land it
/// returns ([`earthbent_land`]), which it names as its source, with Arena's words for it
/// (`IACoyoys7w8` 6:55.0, `IEXcjBn3BXk` 57:07.5). Arena names the controller where these words
/// say "Opponent". `None` for every other entry.
fn earthbend_plate<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    e: &StackEntry<L>,
) -> Option<(ObjectId, String, String)> {
    let land = earthbent_land(e)?;
    let whose = if side(obs, e.controller()) == super::Side::YOU {
        "your"
    } else {
        "Opponent's"
    };
    Some((
        ObjectId(land.num()),
        name(t, obs, land)?.to_owned(),
        format!(
            "When this dies or is exiled, return it to the battlefield tapped under {whose} control."
        ),
    ))
}
