//! The English the templates share: numbers, articles, lists, mana symbols and the names of
//! characteristics.

use crate::characteristics::{Colors, Keywords, Supertypes, Types};
use crate::continuous::{Protection, SourceClass};
use crate::effect::Comparison;
use crate::ids::{TurnStep, Zone};
use crate::mana::{HybridCounts as _, SymbolCount};
use crate::mana::{ManaColor, ManaCost, ManaSet};
use crate::words::Words;

/// The name of a zone each player has one of: "library", "hand"
/// ([CR 400.1](https://yawgatog.com/resources/magic-rules/#R4001)).
pub(super) fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        // A card of a merged permanent is on the battlefield as part of it.
        Zone::Battlefield | Zone::Merged => "battlefield",
        Zone::Graveyard => "graveyard",
        Zone::Exile => "exile",
        Zone::Stack => "stack",
        Zone::Nowhere => "nowhere",
        Zone::Command => "command zone",
    }
}

/// A number of things as Oracle text spells it: "a card", "two cards", up to ten, then
/// digits ("11 cards").
pub(super) fn number(n: u8) -> String {
    const WORDS: [&str; 11] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(usize::from(n))
        .map_or_else(|| n.to_string(), |word| (*word).to_owned())
}

/// "Second", "third": a position counted from the top of a library
/// ([CR 401.7](https://yawgatog.com/resources/magic-rules/#R4017)): "If an effect causes a
/// player to put a card into a library 'Nth from the top,' ...".
pub(super) fn ordinal(n: u8) -> String {
    const WORDS: [&str; 11] = [
        "zeroth", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth",
        "ninth", "tenth",
    ];
    WORDS
        .get(usize::from(n))
        .map_or_else(|| format!("{n}th"), |word| (*word).to_owned())
}

/// "a" or "an", by the sound of the word that follows: "an artifact", "a +1/+1 counter".
pub(super) fn article(word: &str) -> &'static str {
    match word.chars().next() {
        Some(c) if "aeiouAEIOU".contains(c) => "an",
        _ => "a",
    }
}

/// `word` with its article: "an Island".
pub(super) fn with_article(word: &str) -> String {
    format!("{} {word}", article(word))
}

/// `count` things: "a card", "two cards", "X cards".
pub(super) fn counted(count: u8, singular: &str, plural: &str) -> String {
    // The most a count holds stands for "any number", as a search for any number of cards.
    if count == u8::MAX {
        format!("any number of {plural}")
    } else if count == 1 {
        with_article(singular)
    } else {
        format!("{} {plural}", number(count))
    }
}

/// The plural of a noun Oracle text uses: "creatures", "sorceries", "Equipment".
pub(super) fn plural(noun: &str) -> String {
    // A subtype is capitalized; the few that do not take an "s" are the ones the pool names.
    // "Plains" is its own plural, as Oracle text writes "control no Plains".
    if matches!(
        noun,
        "Equipment" | "Fish" | "Sheep" | "Elk" | "Plains" | "Eldrazi"
    ) {
        return noun.to_owned();
    }
    // "Elves", "Dwarves", "Wolves": the creature types whose "f" becomes "ves".
    if matches!(noun, "Elf" | "Dwarf" | "Wolf") {
        return format!("{}ves", &noun[..noun.len() - 1]);
    }
    // "Sorceries", "libraries", "Allies": a "y" after a consonant becomes "ies".
    if let Some(stem) = noun.strip_suffix('y')
        && stem.ends_with(|c: char| c.is_ascii_alphabetic() && !"aeiouAEIOU".contains(c))
    {
        return format!("{stem}ies");
    }
    if noun.ends_with('s') || noun.ends_with("ch") || noun.ends_with("sh") {
        return format!("{noun}es");
    }
    format!("{noun}s")
}

/// Items joined as a list: "a", "a or b", "a, b, or c".
pub(crate) fn list(items: &[String], conjunction: &str) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} {conjunction} {second}"),
        [init @ .., last] => format!("{}, {conjunction} {last}", init.join(", ")),
    }
}

/// `text` with its first letter capitalized, as a sentence starts.
pub(super) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `text` with its first letter in lower case, as a clause inside a sentence starts. A word
/// that starts with two capitals ("X") or a symbol is left as it is.
pub(super) fn uncapitalized(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => first
            .to_lowercase()
            .chain(Some(second))
            .chain(chars)
            .collect(),
        _ => text.to_owned(),
    }
}

/// Capitalizes `text` and adds a full stop if its text or reminder lacks one.
pub(super) fn sentence(text: &str) -> String {
    let text = capitalized(text.trim());
    if text.is_empty() || text.ends_with('.') || text.ends_with('"') || text.ends_with(".)") {
        text
    } else {
        format!("{text}.")
    }
}

/// A mana cost in braces, X first, as Oracle text writes it: "{X}{2}{W}{W}", "{1}{W/B}{W/B}"
/// ([CR 107.4](https://yawgatog.com/resources/magic-rules/#R1074)): "The mana symbols are
/// {W}, {U}, {B}, {R}, {G}, and {C}; the numerical symbols {0}, {1}, {2}, {3}, {4}, and so
/// on; the variable symbol {X}; the hybrid symbols {W/U}, {W/B}, {U/B}, {U/R}, {B/R}, {B/G},
/// {R/G}, {R/W}, {G/W}, and {G/U}; ...". A cost of nothing is "{0}". Hybrid symbols come
/// before the other colored symbols, as most printed costs that have both write them
/// ("{2}{W/B}{U}"). The Phyrexian symbols, such as {B/P} (see CR 107.4f), come after the
/// ordinary symbols of their color ("{2}{U}{U/P}").
pub fn mana_text(cost: ManaCost<impl Into<u64>, impl SymbolCount>) -> String {
    mana_text_in_order(cost.map_generic(Into::into), ManaColor::ALL)
}

/// Prints a two-color cost in the same color order as the corresponding hybrid symbol.
pub fn mana_text_in_pair_order(cost: ManaCost) -> String {
    use ManaColor::{Blue, Green, Red, White};

    let mut order = ManaColor::ALL;
    if order[..5]
        .iter()
        .filter(|color| cost.symbols[color.index()] > 0)
        .count()
        == 2
    {
        // These pairs run opposite to WUBRG order (CR 107.4).
        for (first, second) in [(Red, White), (Green, White), (Green, Blue)] {
            if cost.symbols[first.index()] > 0 && cost.symbols[second.index()] > 0 {
                order.swap(first.index(), second.index());
                break;
            }
        }
    }
    mana_text_in_order(cost.map_generic(u64::from), order)
}

fn mana_text_in_order<S: SymbolCount>(cost: ManaCost<u64, S>, colors: [ManaColor; 6]) -> String {
    let mut text = "{X}".repeat(usize::from(cost.x));
    if cost.generic > 0
        || (cost.x == 0 && cost.symbols == [S::NO_SYMBOLS; 6] && cost.hybrid.is_empty())
    {
        text.push('{');
        text.push_str(&cost.generic.to_string());
        text.push('}');
    }
    for (colors, count) in cost.hybrid.pairs() {
        text.push_str(
            &hybrid_symbol(colors).repeat(usize::try_from(count).expect("symbol count fits usize")),
        );
    }
    let phyrexian = cost.phyrexian_color();
    for color in colors {
        let mut n = cost.symbols[color.index()].into();
        if phyrexian == Some(color.index()) {
            n -= u64::from(cost.phyrexian());
        }
        text.push_str(&symbol(color).repeat(usize::try_from(n).expect("symbol count fits usize")));
        if phyrexian == Some(color.index()) {
            let letter = &symbol(color)[1..2];
            text.push_str(&format!("{{{letter}/P}}").repeat(usize::from(cost.phyrexian())));
        }
    }
    text
}

/// The symbol of a two-color hybrid pair of [`crate::Hybrid::PAIRS`], such as "{W/B}", its
/// halves in the order CR 107.4 lists the symbol.
///
/// # Panics
///
/// On a set of colors that is no pair.
fn hybrid_symbol(colors: u8) -> &'static str {
    const SYMBOLS: [&str; 10] = [
        "{W/U}", "{U/B}", "{B/R}", "{R/G}", "{G/W}", "{W/B}", "{U/R}", "{B/G}", "{R/W}", "{G/U}",
    ];
    SYMBOLS[crate::Hybrid::pair(colors).expect("a hybrid pair")]
}

/// The symbol of one mana of a color, or of colorless mana: "{U}", "{C}" (CR 107.4).
pub(super) fn symbol(color: ManaColor) -> &'static str {
    match color {
        ManaColor::White => "{W}",
        ManaColor::Blue => "{U}",
        ManaColor::Black => "{B}",
        ManaColor::Red => "{R}",
        ManaColor::Green => "{G}",
        ManaColor::Colorless => "{C}",
    }
}

/// What "add [mana]" adds, such as "{U}", "{C}{C}", "{W} or {U}", "{G}, {W}, or {U}", and
/// "one mana of any color" for all five colors. Where the set has several kinds, the player
/// chooses one ([CR 106.3](https://yawgatog.com/resources/magic-rules/#R1063)).
pub(super) fn mana_set(mana: ManaSet) -> String {
    let colors: Vec<ManaColor> = ManaColor::ALL
        .into_iter()
        .filter(|&color| mana.includes(color))
        .collect();
    let five = ManaColor::ALL
        .iter()
        .filter(|&&color| color != ManaColor::Colorless)
        .all(|&color| mana.includes(color));
    if five {
        return if mana.amount == 1 {
            "one mana of any color".to_owned()
        } else {
            format!("{} mana of any one color", number(mana.amount))
        };
    }
    let each: Vec<String> = colors
        .iter()
        .map(|&color| symbol(color).repeat(usize::from(mana.amount)))
        .collect();
    list(&each, "or")
}

/// A constant's name as words: `FIRST_STRIKE` is "first strike".
fn words_of(constant: &str) -> String {
    constant.to_lowercase().replace('_', " ")
}

/// The names of the members of a set, in the order the set's list writes them.
fn named<T: Copy>(set: T, all: &[(T, &str)], has: impl Fn(T, T) -> bool) -> Vec<String> {
    all.iter()
        .filter(|&&(member, _)| has(set, member))
        .map(|&(_, name)| words_of(name))
        .collect()
}

/// The card types of a set, in lower case: "artifact", "creature"
/// ([CR 205.2a](https://yawgatog.com/resources/magic-rules/#R2052a)).
pub(super) fn types(types: Types) -> Vec<String> {
    named(types, Types::NAMED, Types::contains)
}

/// The supertypes of a set, in lower case: "basic", "legendary"
/// ([CR 205.4a](https://yawgatog.com/resources/magic-rules/#R2054a)).
pub(super) fn supertypes(supertypes: Supertypes) -> Vec<String> {
    named(supertypes, Supertypes::NAMED, Supertypes::contains)
}

/// The colors of a set, in lower case: "white", "blue"
/// ([CR 105.1](https://yawgatog.com/resources/magic-rules/#R1051)).
pub(super) fn colors(colors: Colors) -> Vec<String> {
    named(colors, Colors::NAMED, Colors::contains)
}

/// The wording of one or more hexproof abilities with color qualities (CR 702.11f).
pub(crate) fn hexproof_from(set: Colors) -> String {
    let from: Vec<_> = colors(set)
        .into_iter()
        .map(|color| format!("from {color}"))
        .collect();
    format!("hexproof {}", list(&from, "and"))
}

/// A protection ability, "protection from red and from blue" or "protection from the color
/// of your choice" ([CR 702.16g]): "“Protection from [quality A] and from [quality B]” is
/// shorthand for “protection from [quality A]” and “protection from [quality B]”".
///
/// [CR 702.16g]: https://yawgatog.com/resources/magic-rules/#R70216g
pub(super) fn protection(protection: Protection, words: &Words) -> String {
    match protection {
        Protection::ColorWords(set) => {
            let from: Vec<String> = colors(set.read(words))
                .iter()
                .map(|c| format!("from {c}"))
                .collect();
            format!("protection {}", list(&from, "and"))
        }
        Protection::ChosenColor => "protection from the color of your choice".to_owned(),
        Protection::From(class) => format!(
            "protection from {}",
            match class {
                SourceClass::ColoredSpells => "spells that are one or more colors".to_owned(),
                SourceClass::Creatures => "creatures".to_owned(),
                SourceClass::Instants => "instants".to_owned(),
                SourceClass::Artifacts => "artifacts".to_owned(),
                // "Protection from Goblins": the subtype in the plural.
                SourceClass::Subtype(subtype) => plural(subtype.name()),
            }
        ),
    }
}

/// The keyword abilities of a set, in lower case, flash first and flying next, as Oracle
/// text tends to print them: "flash", "flying", "first strike"
/// ([CR 702.1](https://yawgatog.com/resources/magic-rules/#R7021)).
pub(super) fn keywords(keywords: Keywords) -> Vec<String> {
    let hexproof = keywords.hexproof_colors();
    let mut names = named(
        keywords.minus(Keywords::hexproof_from(hexproof)),
        Keywords::NAMED,
        Keywords::contains,
    );
    if !hexproof.is_empty() {
        names.push(hexproof_from(hexproof));
    }
    // Oracle text lists indestructible after the other keywords: "hexproof and
    // indestructible", "deathtouch and indestructible".
    let rank = |name: &String| match name.as_str() {
        "flash" => 0,
        "flying" => 1,
        "indestructible" => 3,
        _ => 2,
    };
    names.sort_by_key(rank);
    names
}

/// A power or toughness change as Oracle prints it, a zero taking the other number's sign:
/// "+1/+1", "-2/-0" ([CR 613.4c](https://yawgatog.com/resources/magic-rules/#R6134c)).
pub(super) fn pt_change(power: i8, toughness: i8) -> String {
    let sign = |n: i8, other: i8| {
        if n > 0 || (n == 0 && other >= 0) {
            format!("+{n}")
        } else {
            format!("-{}", n.unsigned_abs())
        }
    };
    format!("{}/{}", sign(power, toughness), sign(toughness, power))
}

/// The name of a step or phase as a trigger says it, such as "upkeep" or "end step"
/// ([CR 500.1](https://yawgatog.com/resources/magic-rules/#R5001)).
pub(super) fn step_name(step: TurnStep) -> &'static str {
    match step {
        TurnStep::Untap => "untap step",
        TurnStep::Upkeep => "upkeep",
        TurnStep::Draw => "draw step",
        TurnStep::PrecombatMain => "precombat main phase",
        TurnStep::BeginningOfCombat => "combat",
        TurnStep::DeclareAttackers => "declare attackers step",
        TurnStep::DeclareBlockers => "declare blockers step",
        TurnStep::FirstStrikeDamage => "first-strike damage step",
        TurnStep::CombatDamage => "combat damage step",
        TurnStep::EndOfCombat => "end of combat step",
        TurnStep::PostcombatMain => "postcombat main phase",
        TurnStep::End => "end step",
        TurnStep::Cleanup => "cleanup step",
    }
}

/// A step as an instruction names it.
pub(super) fn step_noun(step: TurnStep) -> &'static str {
    match step {
        TurnStep::Upkeep => "upkeep step",
        TurnStep::BeginningOfCombat => "beginning of combat step",
        TurnStep::Untap
        | TurnStep::Draw
        | TurnStep::PrecombatMain
        | TurnStep::DeclareAttackers
        | TurnStep::DeclareBlockers
        | TurnStep::FirstStrikeDamage
        | TurnStep::CombatDamage
        | TurnStep::EndOfCombat
        | TurnStep::PostcombatMain
        | TurnStep::End
        | TurnStep::Cleanup => step_name(step),
    }
}

/// "Is", "isn't", "are", "aren't" after `what`, with "it is" as "it's".
pub(super) fn be(what: &str, plural: bool, positive: bool) -> String {
    match (what, plural, positive) {
        ("it", _, true) => "it's".to_owned(),
        ("it", _, false) => "it isn't".to_owned(),
        (_, true, true) => format!("{what} are"),
        (_, true, false) => format!("{what} aren't"),
        (_, false, true) => format!("{what} is"),
        (_, false, false) => format!("{what} isn't"),
    }
}

/// "Was" or "were" after `what`.
pub(super) fn was(what: &str, plural: bool) -> String {
    if plural {
        format!("{what} were")
    } else {
        format!("{what} was")
    }
}

/// "You're", "you're not", "an opponent is": `who` and the verb before "the starting player".
pub(super) fn starting(who: &str, positive: bool) -> String {
    match (who, positive) {
        ("you", true) => "you're".to_owned(),
        ("you", false) => "you're not".to_owned(),
        _ => be(who, false, positive),
    }
}

/// "Five or more", "two or fewer", "exactly three", "no".
pub(super) fn how_many(comparison: Comparison, n: u8) -> String {
    let word = number(n);
    match comparison {
        Comparison::LessThan if n == 1 => "no".to_owned(),
        Comparison::AtLeast => format!("{word} or more"),
        Comparison::AtMost | Comparison::Equal if n == 0 => "no".to_owned(),
        Comparison::AtMost => format!("{word} or fewer"),
        Comparison::Equal => format!("exactly {word}"),
        Comparison::MoreThan => format!("more than {word}"),
        Comparison::LessThan => format!("fewer than {word}"),
    }
}

/// How long a continuous effect from a resolving spell lasts, after what it does
/// ([CR 611.2a](https://yawgatog.com/resources/magic-rules/#R6112a)): "until end of turn".
pub(super) fn duration_suffix(duration: crate::continuous::Duration) -> &'static str {
    match duration {
        crate::continuous::Duration::EndOfTurn => " until end of turn",
        crate::continuous::Duration::UntilYourNextTurn => " until your next turn",
        crate::continuous::Duration::WhileControlled => {
            " until you lose control of the spell or the permanent it becomes"
        }
        crate::continuous::Duration::WhileAttached => " until it becomes unattached",
        crate::continuous::Duration::Indefinite => "",
    }
}
