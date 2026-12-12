//! Builders for instructions that move objects between zones, or search, draw, discard,
//! mill and otherwise look through a library.

use crate::characteristics::Types;
use crate::effect::{
    Amount, Effect, Found, LibraryOrder, LibraryPosition, LibraryRest, Objects, Players, PutOnto,
    Regeneration, Taken,
};
use crate::filter::Filter;
use crate::ids::Zone;

/// [`Effect::Counter`]: "counter [spell]".
pub const fn counter(objects: Objects) -> Effect {
    Effect::Counter(objects)
}

/// [`Effect::CounterInto`] exile: "counter [spell]. If that spell is countered this way, exile
/// it instead of putting it into its owner's graveyard."
pub const fn counter_and_exile(spells: Objects) -> Effect {
    Effect::CounterInto {
        spells,
        zone: Zone::Exile,
    }
}

/// [`Effect::CounterInto`] the top of its owner's library: "counter [spell]. If that spell is
/// countered this way, put it on top of its owner's library instead of into that player's
/// graveyard."
pub const fn counter_to_top_of_library(spells: Objects) -> Effect {
    Effect::CounterInto {
        spells,
        zone: Zone::Library,
    }
}

/// [`Effect::Destroy`]: "destroy [permanents]".
pub const fn destroy(objects: Objects) -> Effect {
    Effect::Destroy {
        objects,
        regeneration: Regeneration::Allowed,
    }
}

/// [`Effect::Destroy`] with [`Regeneration::Forbidden`]: "destroy [permanents]. They can't be
/// regenerated."
pub const fn destroy_without_regeneration(objects: Objects) -> Effect {
    Effect::Destroy {
        objects,
        regeneration: Regeneration::Forbidden,
    }
}

/// [`Effect::Exile`]: "exile [objects]".
pub const fn exile(objects: Objects) -> Effect {
    Effect::Exile(objects)
}

/// [`Effect::ExileUntilThisLeaves`]: "exile [objects] until this leaves the battlefield".
pub const fn exile_until_this_leaves(objects: Objects) -> Effect {
    Effect::ExileUntilThisLeaves(objects)
}

/// [`Effect::ExileLinked`]: "exile [cards]", to be found among "the cards exiled with this".
pub const fn exile_linked(cards: Objects) -> Effect {
    Effect::ExileLinked(cards)
}

/// [`Effect::Sacrifice`]: "sacrifice [permanents]".
pub const fn sacrifice(objects: Objects) -> Effect {
    Effect::Sacrifice(objects)
}

/// [`Effect::SacrificeChosen`]: "[player] sacrifices [count] [permanents the filter accepts] of
/// their choice".
pub const fn sacrifice_chosen(player: Players, filter: Filter, count: u8) -> Effect {
    Effect::SacrificeChosen {
        player,
        filter,
        count: Amount::Fixed(count),
        distinct_types: Types::NONE,
        other: false,
    }
}

/// [`Effect::SacrificeChosen`] of "another [permanent the filter accepts]": never the
/// ability's own source, as Gut, True Soul Zealot's "sacrifice another creature or an artifact".
/// For a filter that is `Filter::AnyOf`, "another" modifies the first alternative only, so the
/// source can still be chosen as one of the others.
pub const fn sacrifice_another(player: Players, filter: Filter) -> Effect {
    Effect::SacrificeChosen {
        player,
        filter,
        count: Amount::Fixed(1),
        distinct_types: Types::NONE,
        other: true,
    }
}

/// Sacrifice one permanent of each listed type, assigning a different permanent to each type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a u16 has at most sixteen set bits"
)]
pub const fn sacrifice_one_of_each_type(player: Players, types: Types) -> Effect {
    Effect::SacrificeChosen {
        player,
        filter: Filter::Any,
        count: Amount::Fixed(types.0.count_ones() as u8),
        distinct_types: types,
        other: false,
    }
}

/// [`Effect::KeepByTypeSacrificeRest`]: each player keeps one permanent per category from
/// among those accepted by the filter, then sacrifices the rest of the filtered permanents.
pub const fn keep_by_type_sacrifice_rest(
    players: Players,
    among: Filter,
    types: &'static [Types],
) -> Effect {
    Effect::KeepByTypeSacrificeRest {
        players,
        among,
        types,
    }
}

/// [`Effect::ReturnToHand`]: "return [objects] to their owners' hands".
pub const fn return_to_hand(objects: Objects) -> Effect {
    Effect::ReturnToHand(objects)
}

/// [`Effect::PutIntoGraveyard`]: "put [objects] into their owners' graveyards".
pub const fn put_into_graveyard(objects: Objects) -> Effect {
    Effect::PutIntoGraveyard(objects)
}

/// [`Effect::ReturnToBattlefield`]: "return [cards] to the battlefield under their owners'
/// control".
pub const fn return_to_battlefield(cards: Objects) -> Effect {
    Effect::ReturnToBattlefield(cards)
}

/// [`Effect::PutOntoBattlefield`]: "return [objects] to the battlefield under [player]'s
/// control", untapped and not linked: [`PutOnto`] says the rest.
pub const fn put_onto_battlefield(onto: &'static PutOnto) -> Effect {
    Effect::PutOntoBattlefield(onto)
}

/// "Return [objects] to the battlefield under [player]'s control": a [`PutOnto`] for
/// [`put_onto_battlefield`], untapped and not linked.
pub const fn onto_battlefield_under(objects: Objects, player: Players) -> PutOnto {
    PutOnto {
        objects,
        under: Some(player),
        tapped: false,
        linked: false,
        attacking: None,
        counters: None,
    }
}

/// [`Effect::PutIntoLibrary`]: "put [objects] into their owners' libraries [position]".
pub const fn put_into_library(objects: Objects, position: LibraryPosition) -> Effect {
    Effect::PutIntoLibrary { objects, position }
}

/// [`Effect::PutBack`]: "[player] puts [count] cards from their hand on top of their library
/// in any order".
pub const fn put_back(player: Players, count: u8) -> Effect {
    Effect::PutBack {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::PutAnyOnBottom`]: "[player] puts any number of cards from their hand on the
/// bottom of their library."
pub const fn put_any_on_bottom(player: Players) -> Effect {
    Effect::PutAnyOnBottom { player }
}

/// [`Effect::Shuffle`]: "[player] shuffles their library".
pub const fn shuffle(player: Players) -> Effect {
    Effect::Shuffle { player }
}

/// [`Effect::ShuffleInto`]: "[player] shuffles [cards] into their library".
pub const fn shuffle_into(player: Players, cards: Objects) -> Effect {
    Effect::ShuffleInto { player, cards }
}

/// [`Effect::Dig`]: "[player] looks at the top [look] cards of their library", takes some
/// into their hand and puts the rest on the bottom.
pub const fn dig(player: Players, look: u8, take: Taken, rest: LibraryOrder) -> Effect {
    Effect::Dig {
        player,
        look: Amount::Fixed(look),
        take,
        top: 0,
        top_optional: false,
        rest: LibraryRest::Bottom(rest),
    }
}

/// [`Effect::Dig`]: "[player] looks at the top [look] cards of their library", takes some
/// into their hand, puts `top` on top of their library in any order, and puts the rest on
/// the bottom.
pub const fn dig_with_top(
    player: Players,
    look: u8,
    take: Taken,
    top: u8,
    rest: LibraryOrder,
) -> Effect {
    Effect::Dig {
        player,
        look: Amount::Fixed(look),
        take,
        top,
        top_optional: false,
        rest: LibraryRest::Bottom(rest),
    }
}

/// [`Effect::Dig`]: "[player] looks at the top [look] cards of their library", takes some
/// into their hand, puts up to `top` of them on top of their library in any order, and puts
/// the rest where `rest` names, as Thassa's Oracle ("Put up to one of them on top of your
/// library and the rest on the bottom of your library in a random order") and Devourer of
/// Destiny ("You may put one of those cards back on top of your library. Exile the rest.")
/// do.
pub const fn dig_up_to_top(
    player: Players,
    look: Amount,
    take: Taken,
    top: u8,
    rest: LibraryRest,
) -> Effect {
    Effect::Dig {
        player,
        look,
        take,
        top,
        top_optional: true,
        rest,
    }
}

/// [`Effect::Dig`]: "[player] looks at the top [look] cards of their library, then puts them
/// back in any order".
pub const fn reorder_top(player: Players, look: u8) -> Effect {
    Effect::Dig {
        player,
        look: Amount::Fixed(look),
        take: Taken::None,
        top: 0,
        top_optional: false,
        rest: LibraryRest::Top,
    }
}

/// [`Effect::Fateseal`] of one card: "[player] looks at the top card of [library]'s library
/// and may put it on the bottom of that library".
pub const fn fateseal(player: Players, library: Players) -> Effect {
    Effect::Fateseal {
        player,
        library,
        count: Amount::Fixed(1),
    }
}

/// The controller may reveal a matching card they own from outside the game and
/// put it into their hand.
pub const fn wish(filter: Filter) -> Effect {
    Effect::Wish { filter }
}

/// [`Effect::Search`] for one card. [`Found`] says where it goes and when to shuffle.
pub const fn search(player: Players, filter: Filter, found: Found) -> Effect {
    Effect::Search {
        player,
        filter,
        count: Amount::Fixed(1),
        found,
    }
}

/// [`Effect::SearchZones`]: "[searcher] searches [owner]'s [zones] for any number of [filter]
/// cards", as Surgical Extraction searches "its owner's graveyard, hand, and library for any
/// number of cards with the same name as that card and exile them".
pub const fn search_zones(
    searcher: Players,
    owner: &'static Players,
    zones: &'static [Zone],
    filter: Filter,
    found: Found,
) -> Effect {
    Effect::SearchZones {
        searcher,
        owner,
        zones,
        filter,
        count: Amount::Fixed(u8::MAX),
        found,
    }
}

/// The search made by a typecycling ability. The ability borrows the effect so it can
/// use the same instructions as any other library search.
pub struct TypecyclingSearch(pub(crate) Effect);

/// Search your library for a card of the given type, reveal it, put it into your hand,
/// then shuffle. Pass a subtype, a single card type or supertype, or a conjunction of
/// these in the order they appear in the keyword (for example, basic then land).
///
/// The rule ([CR 702.29e]): "This type is usually a subtype (as in 'mountaincycling') but can be any
/// card type, subtype, supertype, or combination thereof (as in 'basic landcycling')."
///
/// [CR 702.29e]: https://yawgatog.com/resources/magic-rules/#R70229e
pub const fn typecycling_search(filter: Filter) -> TypecyclingSearch {
    assert!(
        is_typecycling_type(filter),
        "typecycling searches for a type"
    );
    TypecyclingSearch(search(Players::You, filter, Found::RevealToHand))
}

pub(crate) const fn is_typecycling_type(filter: Filter) -> bool {
    match filter {
        Filter::SubtypeWord(_) => true,
        Filter::Types(types) => types.0.is_power_of_two(),
        Filter::Supertypes(types) => types.0.is_power_of_two(),
        Filter::All(parts) => {
            let mut i = 0;
            while i < parts.len() {
                if !is_typecycling_type(parts[i]) {
                    return false;
                }
                i += 1;
            }
            i != 0
        }
        Filter::Any
        | Filter::Keywords(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked => false,
    }
}

/// [`Effect::Draw`]: "[player] draws [count] cards".
pub const fn draw(player: Players, count: u8) -> Effect {
    Effect::Draw {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::Discard`]: "[player] discards [count] cards".
pub const fn discard(player: Players, count: u8) -> Effect {
    Effect::Discard {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::DiscardCards`]: the owners of the chosen cards discard them.
pub const fn discard_cards(cards: Objects) -> Effect {
    Effect::DiscardCards(cards)
}

/// [`Effect::DiscardUpTo`]: "[player] may discard up to [count] cards".
pub const fn discard_up_to(player: Players, count: u8) -> Effect {
    Effect::DiscardUpTo {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::DiscardAtRandom`]: "[player] discards [count] cards at random".
pub const fn discard_at_random(player: Players, count: Amount) -> Effect {
    Effect::DiscardAtRandom { player, count }
}

/// [`Effect::Mill`]: "[player] mills [count] cards".
pub const fn mill(player: Players, count: u8) -> Effect {
    Effect::Mill {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::Scry`]: "[player] scries [count]".
pub const fn scry(player: Players, count: u8) -> Effect {
    Effect::Scry {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::Surveil`]: "[player] surveils [count]".
pub const fn surveil(player: Players, count: u8) -> Effect {
    Effect::Surveil {
        player,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::Explore`]: "[permanents] explore".
pub const fn explore(permanents: Objects) -> Effect {
    Effect::Explore(permanents)
}

/// [`Effect::ManifestDread`]: "[player] manifests dread".
pub const fn manifest_dread(player: Players) -> Effect {
    Effect::ManifestDread(player)
}
