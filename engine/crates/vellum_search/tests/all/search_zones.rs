//! The rollout policy's answer to a search of another player's zones for cards with the same
//! name as a target (`Effect::SearchZones`): it takes every card offered.

use std::sync::LazyLock;

use vellum_cards::{CARDS, names};
use vellum_engine::card::{
    Ability, Amount, CardDef, CardShape, Effect, Face, Found, Objects, Players, SpecIx, TargetSpec,
    Types,
};
use vellum_engine::event::Sink;
use vellum_engine::filter::Filter;
use vellum_engine::two_player::TwoPlayerSeat as _;
use vellum_engine::zone::Place;
use vellum_engine::{
    CardTable, Choice, DecisionKind, Format, GameTable, Opt, Profile, Replay, Scratch, Slot, State,
    Step, Zone, ZoneKey, apply, card::Purpose, next, observe,
};
use vellum_search::RolloutPolicy;

const THAT_CARD: Objects = Objects::Target(SpecIx::new(0));

/// Surgical Extraction's text, as an instant with no cost.
static EXTRACTION: CardDef = CardDef {
    name: "Test Extraction",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::graveyard_card(Filter::Any))
            .effect(&Effect::SearchZones {
                searcher: Players::You,
                owner: &Players::OwnerOf(THAT_CARD),
                zones: &[Zone::Graveyard, Zone::Hand, Zone::Library],
                filter: Filter::SameNameAs(&THAT_CARD),
                count: Amount::Fixed(u8::MAX),
                found: Found::Exile,
            })])],
};

#[test]
fn a_rollout_takes_every_card_a_search_for_a_name_offers() {
    static TEST_CARDS: &[&CardDef] = &[&EXTRACTION];
    static WITH_EXTRACTION: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    // Sixteen Islands keep the picks within the small layout's record of answers: more go on
    // in the large layout, which `next` alone reports as a stall.
    let deck = &[(44, EXTRACTION.name), (16, names::ISLAND)][..];
    let t = GameTable::new(Format::CONSTRUCTED, &WITH_EXTRACTION, [deck, deck]).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut s = State::new(&t, 1, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    // Both players keep, up to the first priority.
    let me = loop {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended before it began");
        };
        if d.kind == DecisionKind::Priority {
            break d.player;
        }
        let keep = (0..d.len())
            .map(|i| Choice(i as u16))
            .find(|&c| d.candidates.option(c) == Some(Opt::Keep))
            .unwrap_or(Choice(0));
        apply(&mut s, &t, &mut x, &mut Replay, keep);
    };
    let them = me.opponent();
    let named = |s: &State, player, zone, name: &str| -> Vec<Slot> {
        let set = s.zone(ZoneKey::Of(player, zone));
        Slot::all()
            .filter(|&slot| set.contains(slot) && s.definition_name(&t, slot) == name)
            .collect()
    };
    // An Island of theirs in their graveyard, and an Extraction in our hand.
    let island = named(&s, them, Zone::Library, names::ISLAND)[0];
    s.move_object(&mut Sink::off(), island, Zone::Graveyard, Place::Top)
        .unwrap();
    if named(&s, me, Zone::Hand, EXTRACTION.name).is_empty() {
        let card = named(&s, me, Zone::Library, EXTRACTION.name)[0];
        s.move_object(&mut Sink::off(), card, Zone::Hand, Place::Top)
            .unwrap();
    }
    let islands = |s: &State| {
        [Zone::Graveyard, Zone::Hand, Zone::Library]
            .iter()
            .map(|&zone| named(s, them, zone, names::ISLAND).len())
            .sum::<usize>()
    };
    let offered = islands(&s);
    assert!(offered > 1);

    // Cast it on the Island and pass until the search asks.
    let mut searched = false;
    for _ in 0..200 {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        let choice = if d.kind == DecisionKind::ChooseUpTo && d.prompt.purpose == Purpose::Search {
            searched = true;
            assert_eq!(d.player, me);
            policy.choose(&t, observe(&s, &t, &mut x, d.decider), &d)
        } else if searched {
            break;
        } else {
            // Only we cast, and only once: the other player passes.
            let wanted = |c: Choice| match d.candidates.option(c) {
                Some(Opt::Cast { slot, .. }) => {
                    d.player == me
                        && s.stack().is_empty()
                        && s.definition_name(&t, slot) == EXTRACTION.name
                }
                Some(Opt::Object(slot)) => slot == island,
                _ => false,
            };
            (0..d.len())
                .map(|i| Choice(i as u16))
                .find(|&c| wanted(c))
                .unwrap_or(Choice(0))
        };
        apply(&mut s, &t, &mut x, &mut Replay, choice);
    }
    assert!(searched, "the search never asked");
    assert_eq!(islands(&s), 0, "every Island was taken");
    assert_eq!(named(&s, them, Zone::Exile, names::ISLAND).len(), offered);
}
