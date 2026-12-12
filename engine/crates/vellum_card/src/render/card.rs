//! A face's rules text: its paragraphs in Oracle's order, each on its own line.

use super::Ctx;
use super::abilities::{blitz_line, part_of_keyword, permissions_using, sentences};
use super::effects::says_nothing;
use super::filters::Kind;
use super::words::{capitalized, keywords, list, mana_set, mana_text, mana_text_in_pair_order};
use crate::CastingIx;
use crate::ability::{Ability, AbilityKind, Behavior};
use crate::characteristics::{Keywords, Types};
use crate::cost::{CastingOption, Castings, Cost, CostPart};
use crate::definition::{CardDef, Face, FaceIx};
use crate::filter::Filter;
use crate::mana::{ManaCost, ManaSet};
use crate::trigger::{Subject, TriggerEvent};
use crate::words::Words;

const OBJECT_COST_KEYWORDS: Keywords = Keywords::CONVOKE.union(Keywords::DELVE);
const SEPARATE_KEYWORD_LINES: Keywords = Keywords::DEVOID.union(Keywords::ASCEND);

/// A card's rules text in Oracle's style: each face's text ([`render_face`]), a blank line
/// between faces.
pub fn render(def: &CardDef) -> String {
    def.printed_face_ixs()
        .map(|face| render_face(def, face))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// One face's rules text, a paragraph to a line: its additional cost, the casting options
/// printed first (kicker, offspring, impending), its keyword abilities, its abilities in the
/// order the definition writes them, and the casting options printed last (overload,
/// evoke). A Rust body renders as "[custom ability]".
pub fn render_face(def: &CardDef, face: FaceIx) -> String {
    render_face_read(def, face, &Words::NONE)
}

/// [`render_face`] with the face's color words and subtypes read through `words`: the text of
/// an object whose text a text-changing effect changed ([CR 612.1]), as "protection from
/// red" reads "protection from blue" once "red" reads "blue".
///
/// [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
/// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
pub fn render_face_read(def: &CardDef, face: FaceIx, words: &Words) -> String {
    render_face_with(def, face, words, None)
}

/// Text for a casting choice that omits a printed "rather than pay" paragraph.
/// The full printed face can be used when all of these alternative costs are shown.
pub fn render_cast_choice(
    def: &CardDef,
    face: FaceIx,
    costs: Castings,
    words: &Words,
) -> Option<String> {
    def.face(face)
        .casting
        .iter()
        .enumerate()
        .any(|(index, &option)| omitted_alternative(Some(costs), index, option))
        .then(|| render_face_with(def, face, words, Some(costs)))
}

fn omitted_alternative(costs: Option<Castings>, index: usize, option: CastingOption) -> bool {
    matches!(option, CastingOption::Alternative { .. })
        && costs.is_some_and(|costs| {
            !costs.contains(CastingIx::new(
                u8::try_from(index).expect("at most six options"),
            ))
        })
}

/// The paragraph `text` of the face's ability at `index`, after its flavor word if it has one
/// (see CR 207.2d), as Tonberry's "Chef's Knife — During your turn, ...".
fn with_flavor_word(face: &Face, index: usize, text: String) -> String {
    match face
        .flavor_words
        .iter()
        .find(|f| f.ability.index() == index)
    {
        Some(flavor) => format!("{} — {text}", flavor.word),
        None => text,
    }
}

fn render_face_with(def: &CardDef, face: FaceIx, words: &Words, costs: Option<Castings>) -> String {
    if def.shape == crate::definition::Shape::Designation(crate::PlayerDesignation::CitysBlessing) {
        return "You have the city's blessing for the rest of the game.".to_owned();
    }
    let fuse = def.shape.has_fuse() && !face.is_face_down() && face != FaceIx::FUSED;
    let name = def.face_name(face);
    let face = def.face(face);
    let mut ctx = Ctx::of_face(face, name);
    ctx.words = *words;
    ctx.meld = def.shape.meld_pair();
    let combined = face.keywords.contains(OBJECT_COST_KEYWORDS);
    // Oracle places haste after the cast trigger on creatures whose other keyword is devoid.
    let trailing_haste = face.keywords == Keywords::DEVOID.union(Keywords::HASTE)
        && face.abilities.iter().any(|ability| {
            ability.trigger().is_some_and(|trigger| {
                trigger.event.is_cast() && matches!(trigger.subject, Subject::This)
            })
        });
    let mut lines = opening_paragraphs(&mut ctx, face, costs, combined, trailing_haste);
    let overloaded: Vec<usize> = face
        .casting
        .iter()
        .filter_map(|option| option.ability().map(crate::AbilityIx::index))
        .collect();
    let mut previous: Option<&Ability> = None;
    // The mana the mana abilities on the last line add between them.
    let mut mana: Option<ManaSet> = None;
    let printed_basics =
        crate::characteristics::BasicLandTypes::of(face.subtypes.read(&Words::NONE));
    let read_basics = crate::characteristics::BasicLandTypes::of(face.subtypes.read(words));
    let lost_bits = printed_basics.minus(read_basics).mana().intrinsic_mana();
    let gained_bits = read_basics.minus(printed_basics).mana().intrinsic_mana();
    for (index, ability) in face.abilities.iter().enumerate() {
        if !printed(ability)
            || overloaded.contains(&index)
            || combined && ability.forbids_spending_mana()
            || super::block_keywords::said_by_keywords(face, ability)
            || super::abilities::counters::said_by_counter_keyword(face, ability)
        {
            continue;
        }
        // Partner with's line says the trigger listed after it.
        if previous.is_some_and(super::abilities::says_the_next) {
            previous = Some(ability);
            continue;
        }
        // A basic land type's intrinsic "{T}: Add [mana]" changes with its subtype ([CR 305.6]).
        if lost_bits != 0
            && ability.kind() == AbilityKind::Mana
            && ability.only_if_you_control().is_none()
            && ability.spend().is_none()
            && ability.produces().amount == 1
            && ability.produces().colors == lost_bits
        {
            if gained_bits != 0 {
                let gained = ManaSet {
                    colors: gained_bits,
                    amount: 1,
                };
                lines.push(format!(
                    "{}: Add {}.",
                    ctx.cost_text(ability.cost()),
                    mana_set(gained)
                ));
            }
            mana = None;
            previous = Some(ability);
            continue;
        }
        if let (Some(run), Some(before), Some(last)) = (mana, previous, lines.last_mut())
            && let Some(both) = one_mana_line(run, before, ability)
        {
            *last = format!("{}: Add {}.", ctx.cost_text(ability.cost()), mana_set(both));
            mana = Some(both);
            previous = Some(ability);
            continue;
        }
        mana = (ability.kind() == AbilityKind::Mana).then(|| ability.produces());
        let shared = match previous {
            Some(before) if ability.shares_paragraph() => Some(before),
            _ => None,
        };
        match (
            shared.and_then(|before| merged(&mut ctx, before, ability)),
            lines.last_mut(),
        ) {
            (Some(text), Some(last)) => *last = text,
            (None, Some(last)) if shared.is_some() => {
                last.push(' ');
                last.push_str(&ctx.paragraph(ability));
            }
            _ => lines.push(with_flavor_word(face, index, ctx.paragraph(ability))),
        }
        previous = Some(ability);
    }
    append_closing_paragraphs(&mut ctx, face, &mut lines, combined || trailing_haste, fuse);
    lines.join("\n")
}

/// The rules text before the face's numbered abilities, in Oracle order.
fn opening_paragraphs(
    ctx: &mut Ctx,
    face: &Face,
    costs: Option<Castings>,
    combined: bool,
    trailing_haste: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    if face.keywords.contains(Keywords::DEVOID) {
        lines.push("Devoid (This card has no color.)".to_owned());
    }
    // Gift is the first line, before an additional cost (Sazacap's Brew).
    lines.extend(ctx.gift_line(face));
    if !face.additional_cost.is_empty() {
        let actions = ctx.cost_actions(Cost::of_parts(face.additional_cost));
        let reminder = super::costs::blight_reminder(face.additional_cost)
            .map_or_else(String::new, |reminder| format!(" {reminder}"));
        lines.push(format!(
            "As an additional cost to cast this spell, {}.{reminder}",
            list(&actions, "and")
        ));
    }
    let mut kickers = face.casting.iter().filter_map(|&option| {
        if let CastingOption::Kicker { cost, .. } = option {
            Some(cost)
        } else {
            None
        }
    });
    let dual_kicker = match (kickers.next(), kickers.next()) {
        (Some(first), Some(second)) => Some((first, second)),
        _ => None,
    };
    let mut kicker_emitted = false;
    for (index, &option) in face.casting.iter().enumerate() {
        if face.casts_disturbed() {
            break;
        }
        if matches!(option, CastingOption::Kicker { .. })
            && let Some((first, second)) = dual_kicker
        {
            if !kicker_emitted {
                lines.push(format!(
                    "Kicker {} and/or {}",
                    mana_text(first),
                    mana_text(second)
                ));
                kicker_emitted = true;
            }
            continue;
        }
        if !omitted_alternative(costs, index, option)
            && let Some(line) = casting_line(ctx, face.types, option, true)
        {
            lines.push(line);
        }
    }
    if combined {
        lines.extend(
            face.abilities
                .iter()
                .filter(|a| a.forbids_spending_mana())
                .map(|a| ctx.paragraph(a)),
        );
        lines.push("Convoke, delve".to_owned());
    } else if !trailing_haste {
        push_keywords(
            &mut lines,
            ctx.words
                .landwalk(face.keywords.minus(SEPARATE_KEYWORD_LINES)),
        );
    }
    if face.keywords.contains(Keywords::ASCEND) {
        lines.push("Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)".to_owned());
    }
    lines
}

/// The rules text after the face's numbered abilities, in Oracle order.
fn append_closing_paragraphs(
    ctx: &mut Ctx,
    face: &Face,
    lines: &mut Vec<String>,
    trailing_keywords: bool,
    fuse: bool,
) {
    // A back face cast with disturb lists its front's options, which only the front prints.
    let printed = if face.casts_disturbed() {
        &[][..]
    } else {
        face.casting
    };
    for &option in printed {
        if let Some(line) = casting_line(ctx, face.types, option, false) {
            lines.push(line);
            lines.extend(permissions_using(face, option));
        }
    }
    if trailing_keywords {
        let rest = face
            .keywords
            .minus(OBJECT_COST_KEYWORDS)
            .minus(SEPARATE_KEYWORD_LINES);
        push_keywords(lines, ctx.words.landwalk(rest));
    }
    if fuse {
        lines.push("Fuse".to_owned());
    }
}

fn push_keywords(lines: &mut Vec<String>, flags: Keywords) {
    let mut keywords = keywords(flags);
    if keywords.first().is_some_and(|k| k == "flash") {
        keywords.remove(0);
        lines.push("Flash".to_owned());
    }
    if !keywords.is_empty() {
        lines.push(capitalized(&keywords.join(", ")));
    }
}

/// A spell's permission to cast its own card from the ability's zone.
pub(super) fn self_cast_line(ability: &Ability) -> Option<String> {
    if let Some((zone, option)) = ability.self_cast_using() {
        return Some(super::abilities::cast_self_using(zone, option));
    }
    let zone = ability.self_cast_zone()?;
    let from = if zone == crate::Zone::Exile {
        "exile".to_owned()
    } else {
        format!("your {}", super::filters::zone_name(zone))
    };
    Some(format!("you may cast this card from {from}"))
}

/// One ability's rules text, for an ability with no card to read: it refers to itself as
/// "this spell" or "this permanent", and what it names by its place on a face (a delayed
/// or granted ability) renders as a marked placeholder.
pub fn render_ability(ability: &Ability) -> String {
    render_ability_read(ability, &Words::NONE)
}

/// [`render_ability`] with its color words and subtypes read through `words`.
pub fn render_ability_read(ability: &Ability, words: &Words) -> String {
    let mut ctx = Ctx::bare(ability.kind());
    ctx.words = *words;
    ctx.paragraph(ability)
}

/// One ability of a face of `def` as its rules text, the way [`render_face`] writes it.
pub fn render_ability_of(def: &CardDef, face: FaceIx, ability: &Ability) -> String {
    render_ability_of_read(def, face, ability, &Words::NONE)
}

/// [`render_ability_of`] with its color words and subtypes read through `words` ([CR 612.1]).
///
/// [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
pub fn render_ability_of_read(
    def: &CardDef,
    face: FaceIx,
    ability: &Ability,
    words: &Words,
) -> String {
    let mut ctx = Ctx::of_face(def.face(face), def.face_name(face));
    ctx.words = *words;
    ctx.meld = def.shape.meld_pair();
    ctx.paragraph(ability)
}

/// An ability as printed on its face, with the mana a particular activation costs.
pub fn render_activation_of(
    def: &CardDef,
    face: FaceIx,
    ability: &Ability,
    words: &Words,
    mana: crate::ManaCost,
) -> String {
    render_ability_of_read(def, face, &ability.with_mana_cost(mana), words)
}

/// One mode as it appears on the card when the player chooses it.
pub fn render_mode(
    def: &CardDef,
    face: FaceIx,
    mode: &crate::Mode,
    tiered: bool,
    words: &Words,
) -> String {
    let text = render_ability_of_read(def, face, &mode.ability(), words);
    mode_line(mode, tiered, text)
}

/// The named Tiered format includes the cost even for {0}.
fn mode_line(mode: &crate::Mode, tiered: bool, text: String) -> String {
    if let Some(label) = mode.label {
        format!("{label} — {} — {text}", mana_text(mode.cost))
    } else if tiered {
        format!("{} — {text}", mana_text(mode.cost))
    } else if !mode.cost.is_empty() {
        format!("+ {} — {text}", mana_text(mode.cost))
    } else {
        text
    }
}

/// The rules text of a modal spell on the stack after its choices have been announced.
pub fn render_chosen_modes(
    def: &CardDef,
    face: FaceIx,
    modal: &crate::Modal,
    picks: crate::ModePicks,
    words: &Words,
) -> String {
    if modal.choose == 1 && !modal.tiered && !modal.spree && !modal.repeat && modal.extra.is_none()
    {
        let mut ctx = Ctx::of_face(def.face(face), def.face_name(face));
        ctx.words = *words;
        ctx.meld = def.shape.meld_pair();
        return ctx.modal(modal, modal.chosen(picks));
    }
    modal
        .chosen(picks)
        .map(|mode| render_mode(def, face, mode, modal.tiered, words))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Ctx {
    pub(super) fn modal(
        &mut self,
        modal: &crate::Modal,
        modes: impl IntoIterator<Item = &'static crate::Mode>,
    ) -> String {
        let count = super::words::number(modal.choose);
        let mut text = if modal.tiered {
            "Tiered".to_owned()
        } else if modal.spree {
            "Spree".to_owned()
        } else if let Some(extra) = modal.extra {
            let condition = self.condition(extra.condition);
            let max_word = if modal.modes.len() == 2 && extra.max == 2 {
                "both".to_owned()
            } else {
                super::words::number(extra.max)
            };
            let choose = if extra.optional {
                format!("you may choose {max_word} instead")
            } else {
                format!("choose {max_word} instead")
            };
            format!("Choose {count}. If {condition} as you cast this spell, {choose}.")
        } else if modal.repeat {
            format!("Choose {count}. You may choose the same mode more than once.")
        } else {
            format!("Choose {count} —")
        };
        // Spree's modes are printed with a plus sign before each cost instead of a bullet.
        let bullet = if modal.spree { "\n" } else { "\n• " };
        for mode in modes {
            text.push_str(bullet);
            text.push_str(&mode_line(
                mode,
                modal.tiered,
                self.paragraph_here(&mode.ability()),
            ));
        }
        text
    }
}

/// The keyword line of casting option `option` of a face of `def`, as [`render_face`]
/// writes it, as "Morph {2}{W}{W}" or "Morph—Discard a card.": for a special action the
/// option allows later, as turning a face-down permanent face up for its morph cost, which
/// the face's printed text says only as that line. None for an option with no line, as fuse.
pub fn render_casting_option(def: &CardDef, face: FaceIx, option: CastingOption) -> Option<String> {
    let mut ctx = Ctx::of_face(def.face(face), def.face_name(face));
    ctx.meld = def.shape.meld_pair();
    let types = def.face(face).types;
    casting_line(&mut ctx, types, option, true)
        .or_else(|| casting_line(&mut ctx, types, option, false))
}

/// The keyword line of a face-down cast, "Morph {2}{W}{W}" or "Disguise—Discard a card.".
fn face_down_line(ctx: &mut Ctx, keyword: &str, cost: Cost) -> String {
    if cost.parts().is_empty() {
        format!("{keyword} {}", mana_text(cost.mana))
    } else {
        format!("{keyword}—{}.", capitalized(&ctx.cost_text(&cost)))
    }
}

/// The mana two mana abilities add together, when Oracle text prints them as one: the same
/// cost, the same amount and no restriction, as "{T}: Add {W} or {U}." says either
/// ([CR 106.3](https://yawgatog.com/resources/magic-rules/#R1063)).
fn one_mana_line(run: ManaSet, before: &Ability, ability: &Ability) -> Option<ManaSet> {
    let plain = |a: &Ability| {
        a.kind() == AbilityKind::Mana
            && a.produces() != ManaSet::NONE
            && a.only_if_you_control().is_none()
            && a.spend().is_none()
            && a.after_mana().is_empty()
    };
    let produces = ability.produces();
    (plain(before)
        && plain(ability)
        && before.cost() == ability.cost()
        && run.amount == produces.amount)
        .then_some(ManaSet {
            colors: run.colors | produces.colors,
            amount: produces.amount,
        })
}

/// Whether an ability is printed as a paragraph of its own: not one a keyword line says
/// ([`part_of_keyword`]), a delayed ability an effect makes
/// ([CR 603.7](https://yawgatog.com/resources/magic-rules/#R6037)), nor the spell ability
/// of a permanent spell, which says nothing.
fn printed(ability: &Ability) -> bool {
    // Rebound's delayed ability is the keyword's whole text ([`Ability::rebound`]).
    let delayed = ability.trigger().is_some_and(|trigger| trigger.delayed) && !ability.is_rebound();
    let silent = ability.kind() == AbilityKind::Spell
        && says_nothing(ability.body())
        && ability.targets().is_empty()
        && ability.modes().is_none();
    // A Siege's intrinsic ability prints only its reminder text (see CR 310.12b).
    !(ability.is_escape()
        || ability.is_siege()
        || ability.is_miracle()
        || ability.is_foretell()
        || ability.is_madness()
        || ability.is_suspend_trigger()
        || part_of_keyword(ability)
        || delayed
        || silent)
}

/// Two abilities printed as one paragraph: two triggered abilities of the object with one
/// effect, "Whenever this permanent enters or attacks, create two ...", or "enters tapped" and
/// "enters with counters", "This creature enters tapped with a stun counter on it."
/// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)).
fn merged(ctx: &mut Ctx, before: &Ability, ability: &Ability) -> Option<String> {
    if let Some(text) = ctx.enters_tapped_with_counters(before, ability) {
        return Some(text);
    }
    let (Some(first), Some(second)) = (before.trigger(), ability.trigger()) else {
        return None;
    };
    let same_effect = match (before.body(), ability.body()) {
        (Behavior::Data(a), Behavior::Data(b)) => std::ptr::eq(a, b),
        (Behavior::Data(_), Behavior::Custom(_))
        | (Behavior::Custom(_), Behavior::Data(_) | Behavior::Custom(_)) => false,
    };
    let of_this = matches!(first.subject, Subject::This) && matches!(second.subject, Subject::This);
    if !same_effect
        || before.targets() != ability.targets()
        || before.condition().is_some()
        || ability.condition().is_some()
    {
        return None;
    }
    let enters_and_draws =
        first.is_this(TriggerEvent::Enters) && matches!(second.event, TriggerEvent::Draws(_));
    if !of_this && !enters_and_draws {
        return None;
    }
    ctx.begin(ability.targets(), ability.trigger());
    let lead = if of_this {
        let word = if ctx.trigger_text(first).starts_with("whenever ")
            || ctx.trigger_text(second).starts_with("whenever ")
        {
            "whenever"
        } else {
            "when"
        };
        let (one, other) = (ctx.event_verb(first), ctx.event_verb(second));
        format!("{word} {} {one} or {other}", ctx.this)
    } else {
        format!(
            "{} and {}",
            ctx.trigger_text(first),
            ctx.trigger_text(second)
        )
    };
    // The lead names the object, so the damage it deals is "it" that deals it: "When this
    // creature enters or leaves the battlefield, it deals 1 damage to target player".
    ctx.this_is_it = of_this
        && matches!(
            ability.body(),
            Behavior::Data(crate::Effect::DealDamage { .. })
        );
    let mut clauses = ctx.body(ability.body());
    ctx.this_is_it = false;
    match clauses.first_mut() {
        Some(clause) => *clause = format!("{lead}, {clause}"),
        None => clauses.push(lead),
    }
    Some(sentences(&clauses))
}

/// A casting option's keyword line, if it is printed `first` (kicker, offspring,
/// impending, an alternative cost no keyword names) or last (overload, evoke): "Kicker {X}.
/// X can't be 0.", "Impending 4—{2}{W}{W}", "Evoke—Exile a blue card from your hand.", "You
/// may pay 1 life and exile a blue card from your hand rather than pay this spell's mana
/// cost."
/// ([CR 702.33a](https://yawgatog.com/resources/magic-rules/#R70233a),
/// [CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a),
/// [CR 702.96a](https://yawgatog.com/resources/magic-rules/#R70296a),
/// [CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a),
/// [CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)).
#[allow(clippy::too_many_lines)] // One exhaustive match, a line or a few per option.
fn casting_line(ctx: &mut Ctx, types: Types, option: CastingOption, first: bool) -> Option<String> {
    let line = match option {
        // Gift's line is its second ability's ([`super::abilities::gift`]), which says what the
        // gift is.
        CastingOption::Fuse | CastingOption::Gift => return None,
        CastingOption::Kicker { cost, min_x } => {
            let mut line = format!("Kicker {}", mana_text(cost));
            if min_x > 0 && cost.x > 0 {
                line.push_str(". X can't be ");
                line.push_str(&(min_x - 1).to_string());
                line.push('.');
            }
            (true, line)
        }
        CastingOption::Offspring(cost) => (true, format!("Offspring {}", mana_text(cost))),
        CastingOption::Replicate(cost) => (true, format!("Replicate {}", mana_text(cost))),
        CastingOption::Impending { cost, counters } => (
            true,
            format!("Impending {counters}\u{2014}{}", mana_text(cost)),
        ),
        CastingOption::Overload { cost, .. } => (false, format!("Overload {}", mana_text(cost))),
        // CR 702.140a: "Mutate [cost]", the first line of a mutating creature card.
        CastingOption::Mutate { cost, .. } => (true, format!("Mutate {}", mana_text(cost))),
        CastingOption::Morph(cost) => (false, face_down_line(ctx, "Morph", cost)),
        CastingOption::Megamorph(cost) => (false, face_down_line(ctx, "Megamorph", cost)),
        CastingOption::Disguise(cost) => (false, face_down_line(ctx, "Disguise", cost)),
        CastingOption::Dash(cost) => (
            false,
            format!(
                "Dash {} (You may cast this spell for its dash cost. If you do, it gains haste, \
                 and it's returned from the battlefield to its owner's hand at the beginning \
                 of the next end step.)",
                mana_text(cost)
            ),
        ),
        CastingOption::Warp(cost) => {
            let permanent = if types.contains(Types::CREATURE) {
                "creature"
            } else if types.contains(Types::ENCHANTMENT) {
                "enchantment"
            } else {
                "permanent"
            };
            (
                false,
                format!(
                    "Warp {} (You may cast this card from your hand for its warp cost. Exile \
                     this {permanent} at the beginning of the next end step, then you may cast \
                     it from exile on a later turn.)",
                    mana_text(cost)
                ),
            )
        }
        CastingOption::Evoke { cost, parts } => {
            let line = if parts.is_empty() {
                format!("Evoke {}", mana_text(cost))
            } else {
                let mut actions = ctx.cost_actions(Cost::of_parts(parts));
                if !cost.is_zero() {
                    actions.insert(0, mana_text(cost));
                }
                format!("Evoke\u{2014}{}.", capitalized(&list(&actions, "and")))
            };
            (false, line)
        }
        CastingOption::Alternative {
            condition,
            cost,
            parts,
        } => (
            true,
            ctx.alternative_casting(Cost::of(cost, parts), condition),
        ),
        // The prototype line (see CR 702.160a), the first line of the text.
        CastingOption::Prototype {
            cost,
            power,
            toughness,
        } => (
            true,
            format!("Prototype {} \u{2014} {power}/{toughness}", mana_text(cost)),
        ),
        // The last line: escape (see CR 702.138a) or flashback (see CR 702.34a) with its cost.
        CastingOption::Escape { .. } | CastingOption::Flashback { .. } => {
            (false, graveyard_line(ctx, option))
        }
        // CR 702.94a: "Miracle [cost]", the last line of the text. Its triggered ability
        // ([`crate::Ability::miracle`]) prints nothing of its own.
        CastingOption::Miracle(cost) => (
            false,
            format!(
                "Miracle {} (You may cast this card for its miracle cost when you draw it if \
                 it's the first card you drew this turn.)",
                mana_text(cost)
            ),
        ),
        // CR 702.35a: "Madness [cost]", the last line of the text, which also says the discard
        // into exile ([`crate::Ability::madness`]), an ability that prints nothing of its own.
        CastingOption::Madness(cost) => (
            false,
            format!(
                "Madness {} (If you discard this card, discard it into exile. When you do, cast \
                 it for its madness cost or put it into your graveyard.)",
                mana_text(cost)
            ),
        ),
        // Foretell's keyword line, which also says its special action
        // ([`crate::Ability::foretell`]).
        CastingOption::Foretell(cost) => (
            false,
            format!(
                "Foretell {} (During your turn, you may pay {{2}} and exile this card from your \
                 hand face down. Cast it on a later turn for its foretell cost.)",
                mana_text(cost)
            ),
        ),
        CastingOption::Blitz { cost, parts } => (false, blitz_line(ctx, cost, parts)),
        CastingOption::Emerge { cost, parts } => (true, emerge_line(ctx, cost, parts)),
        CastingOption::Bestow(cost) => (true, format!("Bestow {}", mana_text(cost))),
        CastingOption::Disturb(cost) => (false, format!("Disturb {}", mana_text(cost))),
        CastingOption::Retrace => (false, "Retrace".to_owned()),
        CastingOption::Bargain => (true, "Bargain".to_owned()),
        CastingOption::Casualty(n) => (true, format!("Casualty {n}")),
        CastingOption::Buyback(cost) => (true, format!("Buyback {}", mana_text(cost))),
        CastingOption::Entwine { cost, parts } => (
            false,
            if parts.is_empty() {
                format!("Entwine {}", mana_text(cost))
            } else {
                format!("Entwine\u{2014}{}", dashed_cost(ctx, cost, parts))
            },
        ),
        CastingOption::Multikicker(cost) => (true, format!("Multikicker {}", mana_text(cost))),
        CastingOption::Aftermath => (true, "Aftermath".to_owned()),
    };
    (line.0 == first).then_some(line.1)
}

/// A keyword cost written after a dash, its mana first and each other part capitalized
/// after it: blitz's "{2}{B}{B}, Pay 2 life" ([CR 702.152a]).
///
/// [CR 702.152a]: https://yawgatog.com/resources/magic-rules/#R702152a
pub(super) fn dashed_cost(ctx: &mut Ctx, cost: ManaCost, parts: &'static [CostPart]) -> String {
    let mut actions: Vec<String> = ctx
        .cost_actions(Cost::of_parts(parts))
        .iter()
        .map(|action| capitalized(action))
        .collect();
    if !cost.is_zero() {
        actions.insert(0, mana_text(cost));
    }
    actions.join(", ")
}

/// Emerge's keyword line: "Emerge {5}{U}{U}" when it sacrifices a creature, and "Emerge from
/// artifact {5}{B}{B}" when it sacrifices a permanent of another quality ([CR 702.119b]):
/// "'Emerge from [quality] [cost]' means 'You may cast this spell by paying [cost] and
/// sacrificing a [quality] permanent rather than paying its mana cost'".
///
/// [CR 702.119b]: https://yawgatog.com/resources/magic-rules/#R702119b
fn emerge_line(ctx: &mut Ctx, cost: ManaCost, parts: &'static [CostPart]) -> String {
    match parts {
        [CostPart::Chosen(_, chosen)] if chosen.filter != Filter::Types(Types::CREATURE) => {
            let quality = ctx
                .noun(chosen.filter, Kind::Permanent)
                .singular(Kind::Permanent);
            format!("Emerge from {quality} {}", mana_text(cost))
        }
        _ => format!("Emerge {}", mana_text(cost)),
    }
}

/// A cost for casting the card from a graveyard, with its reminder text: "Escape--{R}{R},
/// Exile four other cards from your graveyard.", "Flashback {2}{R}", "Flashback--Sacrifice
/// three creatures." A cost with parts that are not mana takes the dash, and one of mana
/// alone a space.
fn graveyard_line(ctx: &mut Ctx, option: CastingOption) -> String {
    let (keyword, reminder) = if matches!(option, CastingOption::Flashback { .. }) {
        (
            "Flashback",
            "You may cast this card from your graveyard for its flashback cost. Then exile it.",
        )
    } else {
        (
            "Escape",
            "You may cast this card from your graveyard for its escape cost.",
        )
    };
    let (cost, parts) = (option.cost(), option.parts());
    let mana = mana_text_in_pair_order(cost);
    let price = if parts.is_empty() {
        format!(" {mana}")
    } else {
        let mut actions = ctx.cost_actions(Cost::of_parts(parts));
        if let Some(first) = actions.first_mut() {
            *first = capitalized(first);
        }
        if !cost.is_zero() {
            actions.insert(0, mana);
        }
        format!("—{}.", actions.join(", "))
    };
    format!("{keyword}{price} ({reminder})")
}
