//! The rules text of an ability the UI points at, for where the printed text of the card it
//! shows has no paragraph that says the ability.
//!
//! The UI finds an ability's words in its card's printed text from the card store, as the
//! `nth` paragraph of the ability's kind ([`AbilityRef`]). That works for an ability a card
//! prints, and fails for one it does not: an ability another object grants
//! ([CR 113.2c](https://yawgatog.com/resources/magic-rules/#R1132c): "each paragraph break
//! in a card's text marks a separate ability ... An object may also be granted additional
//! abilities by a spell or ability"), an ability of a token or emblem the card store has no text for, and any ability
//! whose definition has more abilities of its kind than the printed text has paragraphs of it,
//! as the sacrifice trigger of evoke is where Oracle text prints no reminder text.
//! For those the session sends the definition's own text, as `vellum_card::render` writes it.

use vellum_card::CastNumber;
use vellum_card::render::{
    render_ability, render_ability_of, render_ability_of_read, render_ability_read,
    render_casting_option, render_chosen_modes, render_face_read, render_mode,
};
use vellum_card_store::STORE;
use vellum_engine::card::{Amount, CastingOption, FaceAbility, FaceIx, Players, Subtype, Words};
use vellum_engine::state::{CastStep, Count, Flag, Pending, StackEntry};
use vellum_engine::{CardId, GameTable, Layout, Observation, UnsignedNumber as _, Zone};
use vellum_protocol::protocol::{is_activated_ability_paragraph, is_triggered_ability_paragraph};

use super::outcome::ability_ref;
use super::{AbilityClass, AbilityRef};

/// The modal spell currently being cast, with the modes selected so far.
pub(crate) fn choosing_modes<'a, L: Layout>(
    t: &GameTable,
    obs: Observation<'a, L>,
) -> Option<(
    &'a StackEntry<L>,
    &'static vellum_card::Modal,
    vellum_card::ModePicks,
)> {
    let Pending::Casting(c) = *obs.shown().pending() else {
        return None;
    };
    let CastStep::Modes(picks) = c.step else {
        return None;
    };
    let entry = obs.stack().last()?;
    Some((entry, entry.ability_in(t)?.modes()?, picks))
}

/// The current target and its one-based position among a spell's chosen mode targets.
pub(crate) fn modal_target<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
) -> Option<(
    &'static vellum_card::TargetSpec,
    vellum_card::Words,
    usize,
    u8,
)> {
    use vellum_engine::layout::Queue;
    let Pending::Casting(c) = *obs.shown().pending() else {
        return None;
    };
    let entry = obs.stack().last()?;
    let modal = entry.ability_in(t)?.modes()?;
    let picks = obs.shown().spell_modes(entry.spell()?.slot);
    let (mode, spec) = modal.target(picks, c.spec)?;
    let total = modal
        .chosen(picks)
        .flat_map(|mode| mode.targets)
        .try_fold(0, |total, spec| {
            (!spec.optional).then(|| total + spec.count)
        })
        .unwrap_or(0);
    Some((
        &mode.targets[spec.index()],
        obs.shown().entry_words(entry),
        entry.targets.len() + 1,
        total,
    ))
}

/// The text of an offered mode, including its printed name and additional mana cost.
pub(crate) fn mode_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    index: u8,
) -> Option<String> {
    let (entry, modal, _) = choosing_modes(t, obs)?;
    let mode = modal.modes.get(usize::from(index))?;
    Some(render_mode(
        t.def(entry.card()),
        entry.face(),
        mode,
        modal.tiered,
        &obs.shown().entry_words(entry),
    ))
}

/// The room at place `index` of the dungeon `player` has in the command zone, as its card
/// prints it: its name, its text and the rooms it leads to.
pub(crate) fn room_label<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    player: vellum_engine::Seat,
    index: u8,
) -> Option<String> {
    let (_, def) = t.dungeon::<L::Card>(obs.shown().dungeon_place(player).dungeon())?;
    let face = def.face(FaceIx::FRONT);
    let room = (face.abilities.iter())
        .filter(|ability| ability.room_of().is_some())
        .nth(usize::from(index))?;
    Some(render_ability_of(def, FaceIx::FRONT, room))
}

/// The fewest and most rooms a player's venture marker passes through in dungeon `def`, from
/// its topmost room to its bottommost, counting both: what the chooser of a dungeon says of
/// each option. Each venture moves the marker along one arrow ([CR 309.5a]): "they move their
/// venture marker from the room it is on to the next room, following the direction of an
/// arrow pointing away from the room their venture marker is on." A dungeon whose arrows
/// lead nowhere it has, which the card check rejects, counts as `(0, 0)`.
///
/// [CR 309.5a]: https://yawgatog.com/resources/magic-rules/#R3095a
pub(crate) fn dungeon_path_rooms(def: &vellum_engine::card::CardDef) -> (u8, u8) {
    let rooms: Vec<_> = (def.face(FaceIx::FRONT).abilities.iter())
        .filter_map(vellum_card::Ability::room_of)
        .collect();
    path_rooms_from(&rooms, 0, 0).unwrap_or_default()
}

/// The fewest and most rooms from room `at` of `rooms` to the bottommost, `depth` rooms into
/// the walk; none for a room an arrow names that the dungeon lacks.
fn path_rooms_from(rooms: &[&vellum_card::Room], at: usize, depth: u8) -> Option<(u8, u8)> {
    // A room's arrows point only downward, so a walk longer than the rooms is malformed.
    if usize::from(depth) > rooms.len() {
        return None;
    }
    let room = rooms.get(at)?;
    if room.is_bottommost() {
        return Some((1, 1));
    }
    let mut fewest = u8::MAX;
    let mut most = 0;
    for name in room.leads_to {
        let next = rooms.iter().position(|r| r.name == *name)?;
        let (low, high) = path_rooms_from(rooms, next, depth + 1)?;
        fewest = fewest.min(low + 1);
        most = most.max(high + 1);
    }
    Some((fewest, most))
}

/// What a modal spell on the stack will do, after its modes have been announced.
fn chosen_modes<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<String> {
    let picks = obs.shown().spell_modes(slot);
    if picks.is_empty() {
        return None;
    }
    let entry = obs
        .stack()
        .iter()
        .find(|e| e.spell().is_some_and(|spell| spell.slot == slot))?;
    let modal = entry.ability_in(t)?.modes()?;
    Some(render_chosen_modes(
        t.def(entry.card()),
        entry.face(),
        modal,
        picks,
        &obs.shown().entry_words(entry),
    ))
}

/// The rules text of ability `a` of face `face` of `card`, when the printed text the UI reads
/// for that face has no paragraph for it; none when the UI should find the printed one.
pub(super) fn unprinted(
    t: &GameTable,
    card: impl CardId,
    face: FaceIx,
    a: FaceAbility,
) -> Option<String> {
    let def = t.def(card);
    let ability = def.face(face).ability(a);
    if matches!(a, FaceAbility::Grant(_)) {
        // The granting card prints the ability in quotation marks inside its own paragraph,
        // and the object that has it prints nothing for it.
        return Some(render_ability(ability));
    }
    let printed = printed_text(def.face_name(face));
    // A delayed triggered ability is printed inside the paragraph of the ability that makes
    // it ([CR 603.7a](https://yawgatog.com/resources/magic-rules/#R6037a): "Delayed triggered
    // abilities are created during the resolution of spells or abilities"), where the UI
    // finds its words.
    let delayed = ability.trigger().is_some_and(|trigger| trigger.delayed);
    let at = ability_ref(def.face(face), a);
    match printed {
        Some(_) if delayed => None,
        Some(text) if usize::from(at.nth) < paragraphs(&text, at) => None,
        _ => Some(render_ability_of(def, face, ability)),
    }
}

/// Like [`unprinted`], reading the ability's color words and subtypes through `words`. When
/// `words` changes any word, returns the rendered ability text even when the card's printed
/// text has a paragraph for it, because the printed paragraph no longer says what the ability
/// does ([CR 612.1](https://yawgatog.com/resources/magic-rules/#R6121)).
pub(super) fn unprinted_read(
    t: &GameTable,
    card: impl CardId,
    face: FaceIx,
    a: FaceAbility,
    words: &Words,
) -> Option<String> {
    if words.is_none() {
        return unprinted(t, card, face, a);
    }
    let def = t.def(card);
    let ability = def.face(face).ability(a);
    if matches!(a, FaceAbility::Grant(_)) {
        return Some(render_ability_read(ability, words));
    }
    Some(render_ability_of_read(def, face, ability, words))
}

/// The words of the special action that turns a face-down permanent of `card` face up: its
/// morph line ([CR 702.37e](https://yawgatog.com/resources/magic-rules/#R70237e)), which
/// names the cost. None for a card with no morph ability, as a manifested card turned up for
/// its mana cost, which no text of the card says.
pub(super) fn turn_face_up(t: &GameTable, card: impl CardId) -> Option<String> {
    let def = t.def(card);
    let morph = def
        .front()
        .casting
        .iter()
        .copied()
        .find(|option| matches!(option, CastingOption::Morph(_)))?;
    render_casting_option(def, FaceIx::FRONT, morph)
}

/// Overrides of the printed text and type line that the viewer can see.
pub(super) fn object_rules<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> (Option<String>, Option<String>) {
    let object = obs.object(slot);
    let words = obs.words_of(slot);
    let changed = obs
        .card(slot)
        .and_then(|card| changed(t, card, object.face(), &words));
    let (mut text, mut type_line) =
        changed.map_or((None, None), |(text, line)| (Some(text), Some(line)));
    if object.flags().has(Flag::Copy)
        && object.face() != FaceIx::DOWN
        && let Some(card) = obs.card(slot)
    {
        let copy = obs.shown().copiable(slot);
        let printed = if words.is_none() {
            copy.subtypes(t)
        } else {
            t.subtypes().of(copy.face(t).subtypes.read(&words))
        };
        let subtypes = copy.with_excepted_subtypes(t, printed);
        if subtypes != printed {
            let added: Vec<_> = subtypes
                .iter(t.subtypes())
                .filter(|&subtype| !printed.contains(t.subtypes(), subtype))
                .map(Subtype::name)
                .collect();
            let line = type_line
                .get_or_insert_with(|| printed_type_line(t.def(card).face_name(object.face())));
            line.push_str(if line.contains(" — ") { " " } else { " — " });
            line.push_str(&added.join(" "));
        }
    }
    if object.zone() == vellum_engine::Zone::Stack
        && t.can(vellum_engine::table::Capability::ModalSpells)
        && let Some(modes) = chosen_modes(t, obs, slot)
    {
        text = Some(modes);
    }
    if matches!(object.zone(), Zone::Hand | Zone::Stack)
        && t.can(vellum_engine::table::Capability::SpellsCast)
        && !object.is_token()
        && let Some(card) = obs.card(slot)
        && reads_turn_spell_count(t, card, object.face())
    {
        let state = obs.shown();
        let count: u32 = state
            .players()
            .in_seat_order()
            .map(|player| state.counted(Count::SpellsCast, player).to_u32_saturating())
            .sum();
        let def = t.def(card);
        let rules = text.or_else(|| printed_text(def.face_name(object.face())));
        // Arena shows the live turn count above the printed text (`3SEgIYXJgdQ 44:44.0`).
        let line = format!("Number of spells cast this turn: {count}");
        text = Some(match rules {
            Some(rules) => format!("{line}\n{rules}"),
            None => line,
        });
    }
    (text, type_line)
}

/// The rules text of the abilities that other objects grant the face-up permanent in `slot`,
/// one paragraph each, for the inspector to show after its printed text
/// ([CR 113.2c](https://yawgatog.com/resources/magic-rules/#R1132c)): "An object may also be
/// granted additional abilities by a spell or ability". The printed text has no paragraph for
/// them. Empty for a permanent with no granted ability, which costs one lookup.
pub(super) fn granted_text<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Vec<String> {
    let object = obs.object(slot);
    if object.zone() != Zone::Battlefield
        || object.face() == FaceIx::DOWN
        || obs.granted_ability(slot, 0).is_none()
    {
        return Vec::new();
    }
    (0..=u8::MAX)
        .map_while(|k| Some((k, obs.granted_ability(slot, k)?)))
        .filter_map(|(k, grant)| {
            let words = obs.ability_words(slot, vellum_card::ObjectAbility::Granted(k));
            unprinted_read(
                t,
                grant.card,
                FaceIx::FRONT,
                FaceAbility::Grant(grant.grant),
                &words,
            )
        })
        .collect()
}

/// Whether this face reads the total number of spells cast by all players this turn.
fn reads_turn_spell_count(t: &GameTable, card: impl CardId, face: FaceIx) -> bool {
    t.def(card).face(face).abilities.iter().any(|ability| {
        let mut reads = ability
            .trigger()
            .is_some_and(|trigger| matches!(trigger.cast_number, Some(CastNumber::InTurn(_))));
        ability.walk(&mut |node| {
            reads |= matches!(
                node,
                vellum_card::Node::Amount(
                    Amount::SpellsCastBefore | Amount::SpellsCast(Players::EachPlayer)
                )
            );
        });
        reads
    })
}

/// The rules text and type line of face `face` of `card` as `words` read them, when a text
/// change makes them read otherwise than printed
/// ([CR 612.1](https://yawgatog.com/resources/magic-rules/#R6121)): "This can apply to any
/// words or symbols printed on that object, but generally affects only that object’s rules
/// text (which appears in its text box) and/or the text that appears in its type line." The
/// type line is the card store's with its subtypes read through the words.
fn changed(
    t: &GameTable,
    card: impl CardId,
    face: FaceIx,
    words: &Words,
) -> Option<(String, String)> {
    if words.is_none() {
        return None;
    }
    let def = t.def(card);
    let text = render_face_read(def, face, words);
    let line = type_line_with_subtypes(
        def.face_name(face),
        def.face(face).subtypes.read(words).iter(),
    );
    Some((text, line))
}

/// The face's printed types and the subtypes the copy or text change gives it.
fn type_line_with_subtypes(name: &str, subtypes: impl Iterator<Item = Subtype>) -> String {
    let printed = printed_type_line(name);
    let types = printed.split(" — ").next().unwrap_or_default();
    let subtypes = subtypes.map(Subtype::name).collect::<Vec<_>>();
    if subtypes.is_empty() {
        types.to_owned()
    } else {
        format!("{types} — {}", subtypes.join(" "))
    }
}

/// The type line of a face as printed in the card store.
fn printed_type_line(name: &str) -> String {
    STORE
        .card(name)
        .into_iter()
        .chain(STORE.tokens(name))
        .flat_map(|record| record.faces)
        .find(|f| f.name == name)
        .map_or_else(String::new, |f| f.type_line)
}

/// The printed rules text of the card face, token or emblem named `name` in the card store.
fn printed_text(name: &str) -> Option<String> {
    let records = STORE.card(name).into_iter().chain(STORE.tokens(name));
    records
        .flat_map(|record| record.faces)
        .find(|face| face.name == name)
        .and_then(|face| face.oracle_text)
}

/// The question a cast offer asks, from the printed "you may cast" sentence of the card
/// `asker` names, as Arena words it: "Cast the exiled card without paying its mana cost?" for
/// "... you may cast the exiled card without paying its mana cost if that spell's mana value is
/// 4 or less." (`_R14oAqrau4 30:05.0`), and "Cast a spell from among cards exiled this way
/// without paying its mana cost?" (`TbrYIs2juCw 54:45.5`). The sentence stops before a
/// condition that starts with "if", and reminder text is not read. None where the printed
/// text says no such sentence.
pub(crate) fn cast_offer_question(asker: &str) -> Option<String> {
    question_in(&printed_text(asker)?)
}

/// [`cast_offer_question`] of the printed text `printed`.
fn question_in(printed: &str) -> Option<String> {
    let mut said = String::with_capacity(printed.len());
    let mut depth = 0u32;
    for c in printed.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => said.push(c),
            _ => {}
        }
    }
    let lower = said.to_lowercase();
    let start = lower.find("you may cast ")? + "you may ".len();
    let sentence = &said[start..];
    let end = [". ", ".\n", " if "]
        .iter()
        .filter_map(|stop| sentence.find(stop))
        .chain([sentence.trim_end().trim_end_matches('.').len()])
        .min()?;
    let clause = sentence[..end].trim_end_matches('.');
    let mut chars = clause.chars();
    let first = chars.next()?;
    Some(format!("{}{}?", first.to_uppercase(), chars.as_str()))
}

/// The printed ability word on the paragraph that supplies this ability, if any.
pub(super) fn ability_word(
    t: &GameTable,
    card: impl CardId,
    face: FaceIx,
    ability: FaceAbility,
) -> Option<String> {
    if matches!(ability, FaceAbility::Grant(_)) {
        return None;
    }
    let def = t.def(card);
    let at = ability_ref(def.face(face), ability);
    let printed = printed_text(def.face_name(face))?;
    let paragraph = ability_paragraphs(&printed, at.kind).nth(usize::from(at.nth))?;
    let (word, _) = paragraph.split_once(" — ")?;
    (!word.is_empty()
        && word
            .chars()
            .all(|c| c.is_alphabetic() || c == ' ' || c == '-'))
    .then(|| word.to_owned())
}

/// How many printed paragraphs of `text` say an ability of `at`'s kind.
fn paragraphs(text: &str, at: AbilityRef) -> usize {
    ability_paragraphs(text, at.kind).count()
}

fn ability_paragraphs(text: &str, kind: AbilityClass) -> impl Iterator<Item = &str> {
    text.lines().filter(move |&p| match kind {
        AbilityClass::Triggered => is_triggered_ability_paragraph(p),
        AbilityClass::Activated => is_activated_ability_paragraph(p),
        AbilityClass::Static => {
            (p.ends_with('.') || p.ends_with(".)"))
                && !is_triggered_ability_paragraph(p)
                && !is_activated_ability_paragraph(p)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(kind: AbilityClass) -> AbilityRef {
        AbilityRef { kind, nth: 0 }
    }

    #[test]
    fn counts_paragraphs_as_the_ui_does() {
        let text = "Flying\nWhen this creature enters, draw a card.\n\
                    {T}: Add {W}.\nOffspring {2} (You may pay an additional {2} as you cast \
                    this spell. If you do, when this creature enters, create a 1/1 token \
                    copy of it.)\nCreatures you control get +1/+1.";
        assert_eq!(paragraphs(text, at(AbilityClass::Triggered)), 2);
        assert_eq!(paragraphs(text, at(AbilityClass::Activated)), 1);
        assert_eq!(paragraphs(text, at(AbilityClass::Static)), 1);
        // Cycling's reminder text says an activated ability; a basic land's bare reminder text
        // and a Treasure's quoted ability do not, as the client counts them.
        let land = "This land enters tapped.\n{T}: Add {U}.\n\
                    Cycling {U} ({U}, Discard this card: Draw a card.)";
        assert_eq!(paragraphs(land, at(AbilityClass::Activated)), 2);
        assert_eq!(
            paragraphs("({T}: Add {U}.)", at(AbilityClass::Activated)),
            0
        );
        let treasure = "Create a Treasure token. (It's an artifact with \"{T}, Sacrifice this \
                        artifact: Add one mana of any color.\")";
        assert_eq!(paragraphs(treasure, at(AbilityClass::Activated)), 0);
        // "Atop" does not start with the word "At".
        assert_eq!(
            paragraphs("Atop the library.", at(AbilityClass::Triggered)),
            0
        );
    }

    #[test]
    fn a_cast_offer_asks_its_may_cast_sentence() {
        assert_eq!(
            question_in(
                "Bargain (You may sacrifice an artifact as you cast this spell.)\n\
                 Search your library for a card, exile it face down, then shuffle. If this \
                 spell was bargained, you may cast the exiled card without paying its mana \
                 cost if that spell's mana value is 4 or less. Put the exiled card into your \
                 hand if it wasn't cast this way."
            )
            .as_deref(),
            Some("Cast the exiled card without paying its mana cost?")
        );
        assert_eq!(
            question_in(
                "When this creature enters, target opponent exiles the top card of their \
                 library. You may cast a spell from among cards exiled this way without \
                 paying its mana cost."
            )
            .as_deref(),
            Some("Cast a spell from among cards exiled this way without paying its mana cost?")
        );
        // Reminder text is not read: miracle's offer keeps its own words.
        assert_eq!(
            question_in(
                "Miracle {R} (You may cast this card for its miracle cost when you draw it.)"
            ),
            None
        );
    }

    #[test]
    fn typecycling_reminder_identifies_the_activated_paragraph() {
        use vellum_card::effect::build::typecycling_search;
        use vellum_card::{Ability, Filter, ManaCost, Subtype};

        const ABILITY: Ability = Ability::typecycling(
            ManaCost::generic(1),
            &typecycling_search(Filter::Subtype(Subtype::Swamp)),
        );
        let text = format!(
            "This land enters tapped.\n{}\n{{T}}: Add {{B}}.",
            render_ability(&ABILITY)
        );
        assert_eq!(paragraphs(&text, at(AbilityClass::Activated)), 2);
        assert_eq!(paragraphs(&text, at(AbilityClass::Static)), 1);
    }
}
