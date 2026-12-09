//! Cards found among several zones, and cards put into libraries in an order their owners
//! choose.

use crate::Types;
use crate::ability::Ability;
use crate::effect::build::{choose_cards, dig_up_to_top, permanents, put_into_library, you};
use crate::effect::{
    Amount, Effect, LibraryOrder, LibraryPosition, LibraryRest, Objects, Players, Taken,
};
use crate::filter::Filter;
use crate::ids::Zone;

use super::super::render_ability;

/// "Your library and graveyard", as one set.
const LIBRARY_AND_GRAVEYARD: Objects = Objects::CardsIn {
    players: &Players::You,
    zones: &[Zone::Library, Zone::Graveyard],
};

/// Terminus and Hallowed Burial: "Put all creatures on the bottom of their owners' libraries."
#[test]
fn creatures_put_on_the_bottom_in_their_owners_order_render_as_the_card_says() {
    const TERMINUS: Effect = put_into_library(
        permanents(Filter::Types(Types::CREATURE)),
        LibraryPosition::BottomAnyOrder,
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&TERMINUS)),
        "Put all creatures on the bottom of their owners' libraries."
    );
}

/// Doomsday's search: "Search your library and graveyard for five cards".
#[test]
fn a_search_of_two_zones_renders_as_the_card_says() {
    const SEARCH: Effect = choose_cards(Players::You, LIBRARY_AND_GRAVEYARD, 5);
    assert_eq!(
        render_ability(&Ability::spell().effect(&SEARCH)),
        "Search your library and graveyard for five cards."
    );
}

/// Devourer of Destiny: "look at the top four cards of your library. You may put one of those
/// cards back on top of your library. Exile the rest."
#[test]
fn a_look_that_may_put_one_back_and_exiles_the_rest_renders_as_the_card_says() {
    const DEVOURER: Effect =
        dig_up_to_top(you(), Amount::Fixed(4), Taken::None, 1, LibraryRest::Exile);
    assert_eq!(
        render_ability(&Ability::spell().effect(&DEVOURER)),
        "Look at the top four cards of your library. You may put one of those cards back on \
         top of your library. Exile the rest."
    );
}

/// Thassa's Oracle and Nael, Avizoa Aeronaut: "Put up to one of them on top of your library
/// and the rest on the bottom of your library in a random order."
#[test]
fn a_look_that_puts_up_to_one_on_top_renders_as_the_card_says() {
    const UP_TO_ONE: Effect = dig_up_to_top(
        you(),
        Amount::Fixed(3),
        Taken::None,
        1,
        LibraryRest::Bottom(LibraryOrder::Random),
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&UP_TO_ONE)),
        "Look at the top three cards of your library. Put up to one of them on top of your \
         library and the rest on the bottom of your library in a random order."
    );
}

/// Mind's Desire and Urza, Lord High Artificer: "Exile the top card of your library. Until end
/// of turn, you may play that card without paying its mana cost."
#[test]
fn a_free_permission_to_play_renders_as_the_card_says() {
    use crate::Duration;
    use crate::effect::CastTerms;
    use crate::effect::build::{exile, permit_cast, sequence, those, top_of_library};
    const DESIRE: Effect = sequence(&[
        exile(top_of_library(&Players::You, 1)),
        permit_cast(
            you(),
            those(),
            Duration::EndOfTurn,
            CastTerms::PLAIN.played().free(),
        ),
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&DESIRE)),
        "Exile the top card of your library. Until end of turn, you may play that card without \
         paying its mana cost."
    );
}

/// Surgical Extraction: "Search its owner's graveyard, hand, and library for any number of
/// cards with the same name as that card and exile them. Then that player shuffles."
#[test]
fn a_search_of_another_players_zones_renders_as_the_card_says() {
    use crate::Supertypes;
    use crate::effect::Found;
    use crate::effect::build::search_zones;
    use crate::index::SpecIx;
    use crate::target::TargetSpec;
    const THAT_CARD: Objects = Objects::Target(SpecIx::new(0));
    const NOT_BASIC_LAND: Filter = Filter::Not(&Filter::All(&[
        Filter::Supertypes(Supertypes::BASIC),
        Filter::Types(Types::LAND),
    ]));
    const EXTRACTION: Effect = search_zones(
        Players::You,
        &Players::OwnerOf(THAT_CARD),
        &[Zone::Graveyard, Zone::Hand, Zone::Library],
        Filter::SameNameAs(&THAT_CARD),
        Found::Exile,
    );
    const TARGETS: &[TargetSpec] = &[TargetSpec::graveyard_card(NOT_BASIC_LAND)];
    let rendered = render_ability(&Ability::spell().targeting(TARGETS).effect(&EXTRACTION));
    // The card's first sentence, "Choose target card in a graveyard other than a basic land
    // card", is its own instruction: here the target is first said in the search.
    assert!(
        rendered.ends_with(
            "owner's graveyard, hand, and library for any number of cards with the same name as \
             that card and exile them. Then that player shuffles."
        ),
        "{rendered}"
    );
}

/// Ugin, Eye of the Storms: "Search your library for any number of colorless nonland cards,
/// exile them, then shuffle."
#[test]
fn a_search_of_your_library_into_exile_renders_as_the_card_says() {
    use crate::effect::Found;
    const UGIN: Effect = Effect::Search {
        player: Players::You,
        filter: Filter::All(&[Filter::Colorless, Filter::Not(&Filter::Types(Types::LAND))]),
        count: Amount::Fixed(u8::MAX),
        found: Found::Exile,
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&UGIN)),
        "Search your library for any number of colorless nonland cards, exile them, then \
         shuffle."
    );
}

/// Maelstrom Pulse: "Destroy target nonland permanent and all other permanents with the same
/// name as that permanent."
#[test]
fn permanents_with_the_same_name_as_a_target_render_as_the_card_says() {
    use crate::effect::build::destroy;
    use crate::index::SpecIx;
    use crate::target::TargetSpec;
    const THAT: Objects = Objects::Target(SpecIx::new(0));
    const OTHERS: Objects = Objects::Other(&Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::SameNameAs(&THAT),
    });
    const TARGETS: &[TargetSpec] = &[TargetSpec::permanent(Filter::Not(&Filter::Types(
        Types::LAND,
    )))];
    const PULSE: Effect = Effect::Sequence(&[destroy(THAT), destroy(OTHERS)]);
    let rendered = render_ability(&Ability::spell().targeting(TARGETS).effect(&PULSE));
    assert!(
        rendered.contains("with the same name as that permanent"),
        "{rendered}"
    );
}

/// Cabal Therapy: "Choose a nonland card name, then target player reveals their hand and
/// discards all cards with that name."
#[test]
fn a_name_of_a_kind_and_the_cards_with_it_render_as_the_card_says() {
    use crate::effect::build::{
        cards_in, choose_name_among, discard_cards, hand_of, reveal, sequence, target_player,
    };
    use crate::target::TargetSpec;
    const NONLAND: Filter = Filter::Not(&Filter::Types(Types::LAND));
    const THERAPY: Effect = sequence(&[
        choose_name_among(Players::You, &NONLAND),
        reveal(hand_of(&target_player())),
        discard_cards(cards_in(
            Zone::Hand,
            &target_player(),
            Filter::HasChosenName,
        )),
    ]);
    const TARGETS: &[TargetSpec] = &[TargetSpec::player()];
    assert_eq!(
        render_ability(&Ability::spell().targeting(TARGETS).effect(&THERAPY)),
        "Choose a nonland card name, then target player reveals their hand and discards all \
         cards with that name."
    );
}

/// Balustrade Spy: "target player reveals cards from the top of their library until they
/// reveal a land card, then puts those cards into their graveyard."
#[test]
fn a_reveal_until_a_land_that_mills_what_it_revealed_renders_as_the_card_says() {
    use crate::effect::build::{put_into_graveyard, reveal_until, sequence, target_player, those};
    use crate::target::TargetSpec;
    const SPY: Effect = sequence(&[
        reveal_until(target_player(), Filter::Types(Types::LAND)),
        put_into_graveyard(those()),
    ]);
    const PLAYER: TargetSpec = TargetSpec::player();
    assert_eq!(
        render_ability(&Ability::spell().target(&PLAYER).effect(&SPY)),
        "Target player reveals cards from the top of their library until they reveal a land \
         card, then puts those cards into their graveyard."
    );
}

/// The card a reveal stopped at, apart from the rest: "Reveal cards from the top of your
/// library until you reveal a land card. Exile that card."
#[test]
fn the_card_a_reveal_stopped_at_renders_as_that_card() {
    use crate::effect::build::{exile, last_of_those, reveal_until, sequence};
    const REVEAL: Effect = sequence(&[
        reveal_until(you(), Filter::Types(Types::LAND)),
        exile(last_of_those()),
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&REVEAL)),
        "Reveal cards from the top of your library until you reveal a land card. Exile that \
         card."
    );
}

/// Endurance puts the target player's whole graveyard on the bottom of their library.
#[test]
fn putting_a_players_graveyard_on_the_bottom_names_the_player_as_the_subject() {
    use crate::effect::build::{graveyard_of, target_player};
    use crate::phrases::when_enters;
    use crate::prelude::{Face, FaceIx, TargetKind, TargetSpec, card};
    use crate::render::render_ability_of;

    const BOTTOM: Effect = put_into_library(
        graveyard_of(&target_player()),
        LibraryPosition::BottomRandom,
    );
    const ABILITY: Ability =
        when_enters(&BOTTOM).target(&TargetSpec::up_to_one(TargetKind::Player, Filter::Any));
    const CREATURE: crate::CardDef = card("Test Creature", &[Face::EMPTY.types(Types::CREATURE)]);
    assert_eq!(
        render_ability_of(&CREATURE, FaceIx::FRONT, &ABILITY),
        "When this creature enters, up to one target player puts all the cards from their \
         graveyard on the bottom of their library in a random order."
    );
}

#[test]
fn a_search_can_reveal_the_card_before_shuffling_it_to_the_top() {
    use crate::effect::Found;
    use crate::effect::build::search;

    const SEARCH: Effect = search(
        you(),
        Filter::Types(Types::SORCERY),
        Found::RevealOnTopAfterShuffle,
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&SEARCH)),
        "Search your library for a sorcery card, reveal it, then shuffle and put that card on top."
    );
}

#[test]
fn conditional_dig_names_the_shared_graveyard_once_and_renders_both_counts() {
    use crate::effect::build::{cards_in, dig, graveyard_of, matching};
    use crate::effect::{Comparison, Condition};

    const INSTANTS: Objects = cards_in(
        Zone::Graveyard,
        &Players::You,
        Filter::Types(Types::INSTANT),
    );
    const SORCERIES: Objects =
        matching(&graveyard_of(&Players::You), Filter::Types(Types::SORCERY));
    const BOTH: Condition = Condition::All(&[
        Condition::Compare(
            Amount::Count(&INSTANTS),
            Comparison::AtLeast,
            Amount::Fixed(1),
        ),
        Condition::Compare(
            Amount::Count(&SORCERIES),
            Comparison::AtLeast,
            Amount::Fixed(1),
        ),
    ]);
    const DIG: Effect = dig(
        you(),
        3,
        Taken::PutIf {
            base: 1,
            condition: &BOTH,
            instead: 2,
        },
        LibraryOrder::Any,
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&DIG)),
        concat!(
            "Look at the top three cards of your library. Put one of them into your hand and the ",
            "rest on the bottom of your library in any order. If there is an instant card and a ",
            "sorcery card in your graveyard, instead put two of them into your hand and the rest ",
            "on the bottom of your library in any order."
        )
    );
}
