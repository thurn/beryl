//! The host's fixed-cost previews for the viewer's own hand.

use std::collections::BTreeMap;

use vellum_card::mana::{ManaCost, parse_mana};
use vellum_card_store::{Face as PrintedFace, facts};
use vellum_rules::mana::{FixedSource, fixed_payment};
use vellum_table::assist::{Assist, enabled};
use vellum_table::helpers::{card_record, printed_face};
use vellum_table::payment::{POOL, RecordedPayment, SourceTap, pool};
use vellum_table::state::{Face, Object, ObjectId, Zone};
use vellum_table::{Seat, Table};

pub(super) fn previews(table: &Table, seat: Seat) -> BTreeMap<ObjectId, RecordedPayment> {
    if !enabled(table, seat, Assist::AutoTap) {
        return BTreeMap::new();
    }
    let player = &table.players[usize::from(seat.0)];
    let pool = pool(player);
    let (ids, sources): (Vec<_>, Vec<_>) = table
        .battlefield
        .iter()
        .filter_map(|id| {
            let card = table.objects.get(id)?;
            source(table, seat, card).map(|source| (*id, source))
        })
        .unzip();
    if table
        .battlefield
        .iter()
        .filter_map(|id| table.objects.get(id))
        .any(adjusts_other_costs)
    {
        return BTreeMap::new();
    }
    let spells: Vec<_> = table.zones[usize::from(seat.0)]
        .hand
        .iter()
        .filter_map(|id| cost(table.objects.get(id)?).map(|cost| (*id, cost)))
        .collect();
    spells
        .iter()
        .filter_map(|&(id, cost)| {
            let later: Vec<_> = spells
                .iter()
                .filter_map(|&(other, cost)| (other != id).then_some(cost))
                .collect();
            let plan = fixed_payment(cost, pool, &sources, &later)?;
            if plan
                .left
                .iter()
                .any(|&amount| i32::try_from(amount).is_err())
            {
                return None;
            }
            let taps = plan
                .taps
                .iter()
                .map(|tap| SourceTap {
                    source: ids[tap.source],
                    color: u8::try_from(tap.color.index()).expect("six mana colors"),
                    produced: tap.produced,
                    spent: tap.spent,
                })
                .collect();
            Some((
                id,
                RecordedPayment {
                    taps,
                    floating_spent: plan.spend,
                },
            ))
        })
        .collect()
}

fn cost(card: &Object) -> Option<ManaCost> {
    if card.face != Face::Front {
        return None;
    }
    let record = card_record(&card.card)?;
    // A split card needs a choice of half before the printed cost is known.
    if record.layout == "split" {
        return None;
    }
    let face = record.faces.first()?;
    if facts::is_land_type_line(&face.type_line) {
        return None;
    }
    let notation = face.mana_cost.as_deref()?.trim();
    let cost = parse_mana(notation).ok()?;
    // An empty field indicates no mana cost. A printed zero is a cost.
    if cost.x != 0 || notation.is_empty() {
        return None;
    }
    let rules = rules(face);
    let adjusts_itself = rules.contains("as an additional cost")
        || rules.contains("rather than pay")
        || adjusts(&rules)
        || rules.lines().any(|line| {
            let first = line.split_whitespace().next().unwrap_or_default();
            matches!(
                first,
                "affinity"
                    | "convoke"
                    | "delve"
                    | "improvise"
                    | "emerge"
                    | "offering"
                    | "kicker"
                    | "multikicker"
                    | "bargain"
                    | "escalate"
                    | "offspring"
                    | "entwine"
                    | "spree"
                    | "cleave"
                    | "overload"
                    | "blitz"
                    | "evoke"
                    | "prototype"
                    | "miracle"
                    | "bestow"
                    | "mutate"
                    | "foretell"
                    | "spectacle"
                    | "surge"
                    | "pact"
                    | "casualty"
                    | "squad"
                    | "replicate"
                    | "buyback"
                    | "impending"
                    | "warp"
            ) || line.contains(" offering")
        });
    (!adjusts_itself).then_some(cost)
}

fn rules(face: &PrintedFace) -> String {
    facts::without_reminder_text(face.oracle_text.as_deref().unwrap_or_default())
}

fn adjusts(rules: &str) -> bool {
    rules.lines().any(|line| {
        (line.contains("cost") && (line.contains("more to cast") || line.contains("less to cast")))
            || (line.contains("mana cost") && line.contains("would pay"))
            || (line.contains("mana you spend to cast") && line.contains("cost"))
            || line.contains("mana to cast that spell")
            || (line.contains("would cost less than") && line.contains("mana to cast"))
    })
}

fn adjusts_other_costs(card: &Object) -> bool {
    card_record(&card.card)
        .and_then(|record| printed_face(&record, card.face).map(rules))
        .is_some_and(|rules| adjusts(&rules))
}

fn source(table: &Table, seat: Seat, card: &Object) -> Option<FixedSource> {
    if card.controller != seat || card.tapped || card.zone != Zone::Battlefield {
        return None;
    }
    let record = card_record(&card.card)?;
    let face = printed_face(&record, card.face)?;
    let creature = facts::is_creature_type_line(&face.type_line);
    if creature
        && !controlled_since_turn_began(table, seat, card)
        && !facts::printed_keywords(&record, face)
            .iter()
            .any(|keyword| keyword.eq_ignore_ascii_case("haste"))
    {
        return None;
    }

    let basic_types = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
    let mut kinds = 0;
    let mut amount = 0;
    if facts::is_land_type_line(&face.type_line)
        && let Some((_, subtypes)) = face.type_line.split_once('—')
    {
        for subtype in subtypes.split_whitespace() {
            if let Some(color) = basic_types.iter().position(|&land| land == subtype) {
                kinds |= 1 << color;
                amount = 1;
            }
        }
    }

    let rules = rules(face);
    for (choices, produced) in rules.lines().filter_map(tap_ability) {
        // The plain planner can combine choices of the same size. If a
        // permanent can make two different amounts, keep its smaller options.
        if amount == 0 || produced < amount {
            kinds = choices;
            amount = produced;
        } else if produced == amount && (produced == 1 || kinds == choices) {
            kinds |= choices;
        }
    }
    (amount > 0).then_some(FixedSource {
        kinds,
        amount,
        creature,
    })
}

fn controlled_since_turn_began(table: &Table, seat: Seat, card: &Object) -> bool {
    // CR 302.6 checks the beginning of the controller's most recent turn,
    // which may be earlier than the active player's turn.
    let seats = table.players.len() as u32;
    let since_own_turn = (u32::from(table.active.0) + seats - u32::from(seat.0)) % seats;
    card.controlled_since < table.turn.saturating_sub(since_own_turn)
}

fn tap_ability(line: &str) -> Option<(u8, u8)> {
    let output = line.trim().strip_prefix("{t}: add ")?.strip_suffix('.')?;
    if output == "one mana of any color" {
        return Some((0b01_1111, 1));
    }
    if output.contains(" or ") {
        let mut kinds = 0u8;
        for symbol in output
            .split([',', ' '])
            .filter(|word| !matches!(*word, "" | "or"))
        {
            kinds |= mana_symbol(symbol)?;
        }
        return (kinds != 0).then_some((kinds, 1));
    }
    let mut kinds = 0u8;
    let mut produced = 0u8;
    let mut remaining = output;
    while !remaining.is_empty() {
        kinds |= mana_symbol(remaining.get(..3)?)?;
        produced = produced.checked_add(1)?;
        remaining = &remaining[3..];
    }
    kinds.is_power_of_two().then_some((kinds, produced))
}

fn mana_symbol(symbol: &str) -> Option<u8> {
    let name = symbol.strip_prefix('{')?.strip_suffix('}')?;
    POOL.iter()
        .position(|color| name.eq_ignore_ascii_case(color))
        .map(|color| 1 << color)
}
