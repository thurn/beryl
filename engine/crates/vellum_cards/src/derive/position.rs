//! The positions generated scenarios start from: basic lands, the designated props and the
//! card, which the position holds only where the card starts.

use std::cell::Cell;

use vellum_card::{
    Amount, CastingOption, CostAction, CostPart, LibraryOrder, LibraryRest, Measure,
};
use vellum_engine::card::{
    Ability, AbilityKind, Behavior, CardDef, Cost, Effect, Face, FaceIx, Keywords, ManaColor,
    ManaCost, Players, Rewrite, Supertypes, TriggerEvent, Types,
};
use vellum_engine::state::CounterKind;
use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Permanent, PlayerSetup, Scenario};

use super::PREFIX;
use super::play::Stimulus;
use super::witness::Witness;
use crate::{names, props};

mod partners;

pub(super) use partners::printed;

/// The turn a scenario's main phase is in, player 0 active.
pub(super) const TURN: u16 = 3;

/// The last turn a run plays into: the opponent's, where its "each opponent's" steps are.
pub(super) const LAST_TURN: u16 = TURN + 1;

/// Player 0's lands: three each of Plains and Island and two each of Swamp and Mountain, enough to cast any card
/// of the pool and pay an "unless" or an offspring beside it.
const LANDS: &[&str] = &[
    names::PLAINS,
    names::PLAINS,
    names::PLAINS,
    names::ISLAND,
    names::ISLAND,
    names::ISLAND,
    names::SWAMP,
    names::SWAMP,
    names::MOUNTAIN,
    names::MOUNTAIN,
];

/// Player 0's other cards in hand: a land to discard, a sorcery to cast, which a "whenever
/// you cast" ability waits for and a counterspell answers, a creature spell for a response
/// that wants one, and a blue card to exile for an evoke.
const HAND: &[&str] = &[names::PLAINS, props::SORCERY.card, props::VANILLA.card];

/// The opponent's permanents: one of each kind a target or a sacrifice may want, among them a
/// tapped creature of mana value 2. No planeswalker: neither oracle's exporter can say which
/// a creature put onto the battlefield attacking attacks.
const OPPONENT_PERMANENTS: &[Permanent] = &[
    Permanent::new(props::FLIER.card),
    Permanent::new(props::VANILLA.card).tapped(),
    Permanent::new(props::ARTIFACT.card),
    Permanent::new(props::NONBASIC_LAND.card),
    Permanent::new(names::ISLAND),
    Permanent::new(names::ISLAND),
];

/// The opponent's hand: a look at it, or a discard from it, finds a choice.
const OPPONENT_HAND: &[&str] = &[props::INSTANT.card, props::REMOVAL.card, names::ISLAND];

/// Each library, top first: lands and spells for a draw, a dig or a search to find, and few
/// enough that drawing seven, as an ultimate may, finds it empty. Two cards of distinct names
/// pass a search for a land, and two a search for an instant or sorcery of mana value 2 or
/// less, so that such a search for one card and the same search for two end differently: the
/// search for two asks again, with the first card it found still in the library.
const LIBRARY: &[&str] = &[
    names::ISLAND,
    props::ARTIFACT.card,
    names::PLAINS,
    props::FLIER.card,
    props::INSTANT.card,
    props::SORCERY.card,
];

/// If offspring makes an enters trigger look twice, keep both looks above the cards
/// the first look puts on the bottom at random. Each oracle randomizes independently.
fn library_for(def: &CardDef, library: &'static [&'static str]) -> &'static [&'static str] {
    // A shuffle that always happens leaves chance which card is on top, and each oracle
    // shuffles its own way, so a scenario that then looks at the top card would end
    // differently in each. A library of one name gives every shuffle the same result.
    if def.faces.iter().any(|face| {
        face.abilities.iter().any(
            |ability| matches!(ability.body(), Behavior::Data(effect) if always_shuffles(effect)),
        )
    }) {
        return leak(vec![names::ISLAND; library.len()]);
    }
    let needed = Cell::new(library.len());
    for face in def.faces.iter().filter(|face| {
        face.casting
            .iter()
            .any(|option| matches!(option, CastingOption::Offspring(_)))
    }) {
        for ability in face.abilities.iter().filter(|ability| {
            ability
                .trigger()
                .is_some_and(|trigger| matches!(trigger.event, TriggerEvent::Enters))
        }) {
            if let Behavior::Data(effect) = ability.body() {
                effect.any(&|instruction| {
                    if let Effect::Dig {
                        look: Amount::Fixed(look),
                        rest: LibraryRest::Bottom(LibraryOrder::Random),
                        ..
                    } = *instruction
                    {
                        needed.set(needed.get().max(2 * usize::from(look)));
                    }
                    false
                });
            }
        }
    }
    if needed.get() == library.len() {
        return library;
    }
    let mut padded = library.to_vec();
    padded.resize(needed.get(), names::ISLAND);
    leak(padded)
}

/// Whether the effect shuffles a library every time it resolves, as opposed to a shuffle that a
/// player may choose or that a condition decides.
fn always_shuffles(effect: &Effect) -> bool {
    match effect {
        Effect::Shuffle { .. } => true,
        Effect::Sequence(effects) => effects.iter().any(always_shuffles),
        _ => false,
    }
}

/// The basic lands a mana source of the card's pays beside, one at a time: whichever its
/// owner taps, the card pays the rest.
const BESIDE: [&str; 2] = [names::ISLAND, names::PLAINS];

/// Where a scenario's card starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Hand,
    /// On the battlefield with this face up.
    Battlefield(FaceIx),
    Graveyard,
    Exile,
    /// On the battlefield with this face up, a mana ability's, beside this basic land, the
    /// only other mana its owner has.
    Mana(FaceIx, &'static str),
}

impl Place {
    /// The places a scenario of `def` starts from.
    pub(super) fn of(def: &'static CardDef) -> Vec<Place> {
        let mut places = vec![Place::Hand, Place::Battlefield(FaceIx::FRONT)];
        if matches!(
            def.shape,
            vellum_card::definition::Shape::Transforming | vellum_card::definition::Shape::Flip
        ) {
            places.push(Place::Battlefield(FaceIx::BACK));
        }
        places.push(Place::Graveyard);
        if def
            .faces
            .iter()
            .flat_map(|face| face.abilities)
            .any(|a| !a.zones().contains(Zone::Battlefield) && a.zones().contains(Zone::Exile))
        {
            places.push(Place::Exile);
        }
        for (f, face) in def.faces.iter().enumerate() {
            let makes_mana = face.abilities.iter().any(|a| a.kind() == AbilityKind::Mana);
            if makes_mana && is_permanent(face) {
                let face = if f == 0 { FaceIx::FRONT } else { FaceIx::BACK };
                places.extend(BESIDE.map(|land| Place::Mana(face, land)));
            }
        }
        places
    }

    pub(super) fn words(self) -> String {
        let face = |face: FaceIx| {
            if face == FaceIx::FRONT {
                ""
            } else {
                " transformed"
            }
        };
        match self {
            Place::Hand => "from hand".to_owned(),
            Place::Battlefield(f) => format!("on the battlefield{}", face(f)),
            Place::Graveyard => "from the graveyard".to_owned(),
            Place::Exile => "from exile".to_owned(),
            Place::Mana(f, land) => format!("paying beside {land}{}", face(f)),
        }
    }
}

fn is_permanent(face: &Face) -> bool {
    face.types.intersects(
        Types::ARTIFACT
            .union(Types::CREATURE)
            .union(Types::ENCHANTMENT)
            .union(Types::LAND)
            .union(Types::PLANESWALKER),
    )
}

/// `names` without the card `except`.
fn without(names: &[&'static str], except: &str) -> Vec<&'static str> {
    names.iter().copied().filter(|&n| n != except).collect()
}

fn leak<T>(v: Vec<T>) -> &'static [T] {
    Vec::leak(v)
}

/// Whether a face has an ability that triggers before its controller's precombat main phase
/// begins, in their own turn: a scenario that starts there with the card on the battlefield
/// would skip it, where the oracles play turn 3's beginning phase first.
fn triggers_before_main(face: &Face) -> bool {
    face.abilities.iter().any(|a| {
        a.trigger().is_some_and(|trigger| {
            !trigger.delayed
                && !matches!(trigger.whose, Players::EachOpponent)
                && match trigger.event {
                    TriggerEvent::Step(step) | TriggerEvent::FirstStep(step) => {
                        (step as u8) < TurnStep::PrecombatMain as u8
                    }
                    TriggerEvent::MainPhase => true,
                    _ => false,
                }
        })
    })
}

/// Whether the card starts on the battlefield in `place` with an ability that triggers before
/// the main phase, so that its scenarios play the beginning phase first.
pub(super) fn early(def: &'static CardDef, place: Place) -> bool {
    match place {
        Place::Battlefield(f) | Place::Mana(f, _) => triggers_before_main(def.face(f)),
        Place::Hand | Place::Graveyard | Place::Exile => false,
    }
}

/// The card as a permanent with face `f` up: a planeswalker with the loyalty its costliest
/// ability takes, a permanent that enters with counters with those, and one whose ability
/// removes a counter with one of that kind.
fn permanent(def: &'static CardDef, f: FaceIx) -> Permanent {
    let face = def.face(f);
    let mut permanent = Permanent::new(def.name);
    if f != FaceIx::FRONT {
        permanent = permanent.transformed();
    }
    let costs = || face.abilities.iter().map(Ability::cost);
    let most = costs()
        .filter_map(Cost::loyalty_change)
        .map(|change| -i16::from(change))
        .max();
    if let (Some(most), Some(printed)) = (most, face.loyalty)
        && most > i16::from(printed)
    {
        permanent = permanent.counters(CounterKind::Loyalty, most as u8);
    }
    // The counters it enters with, as a permanent that entered has them ("enters with ten
    // ice counters on it"). One cast for X is placed as if X were 1, so that a 0/0 that
    // enters with X +1/+1 counters starts on the battlefield alive.
    let enters_with = (face.abilities.iter())
        .filter_map(Ability::replacement)
        .find_map(|r| match r.rewrite {
            Rewrite::EntersWithCounters(kind, &Amount::Fixed(n)) => Some((kind, n)),
            Rewrite::EntersWithCounters(kind, _) => Some((kind, 1)),
            // Sunburst's counters, as a spell cast with two colors of mana puts them on.
            Rewrite::Sunburst if face.types.contains(Types::CREATURE) => {
                Some((CounterKind::PlusOne, 2))
            }
            Rewrite::Sunburst => Some((CounterKind::Charge, 2)),
            _ => None,
        });
    if let Some((kind, n)) = enters_with {
        permanent = permanent.counters(kind, n);
    } else if let Some((kind, n)) = costs().find_map(Cost::removes) {
        permanent = permanent.counters(kind, n);
    }
    permanent
}

/// `library` with the cards `witness` puts on top of it.
fn with_witness_library(
    library: &'static [&'static str],
    witness: Option<&Witness>,
) -> &'static [&'static str] {
    match witness {
        Some(witness) if !witness.mine_library.is_empty() => {
            leak([witness.mine_library, library].concat())
        }
        _ => library,
    }
}

/// The position a scenario of `def` starting in `place` begins from, before any action, with
/// what `witness` adds.
pub(super) fn start(def: &'static CardDef, place: Place, witness: Option<&Witness>) -> Scenario {
    let card = def.name;
    let lands = if let Place::Mana(_, land) = place {
        vec![land]
    } else {
        let mut lands = without(LANDS, card);
        lands.extend(more_lands(def, place));
        lands
    };
    let mut battlefield: Vec<Permanent> = lands.into_iter().map(Permanent::new).collect();
    let mut hand = without(HAND, card);
    let mut opponent_added: &[Permanent] = &[];
    let mut opponent_graveyard = without(&[props::SORCERY.card], card);
    let mut graveyard = without(&[props::INSTANT.card], card);
    if let Some(witness) = witness {
        for &added in witness.theirs_graveyard.iter().rev() {
            opponent_graveyard.insert(0, added);
        }
        for &added in witness.mine_graveyard.iter().rev() {
            graveyard.insert(0, added);
        }
        battlefield.extend_from_slice(witness.mine);
        hand.extend_from_slice(witness.hand);
        opponent_added = witness.theirs;
    }
    let exile = leak(
        (place == Place::Exile)
            .then_some(card)
            .into_iter()
            .collect(),
    );
    match place {
        Place::Hand => hand.insert(0, card),
        Place::Battlefield(f) | Place::Mana(f, _) => battlefield.push(permanent(def, f)),
        Place::Graveyard => graveyard.insert(0, card),
        Place::Exile => {}
    }
    let before = battlefield.len();
    if !matches!(place, Place::Mana(..)) {
        battlefield.extend(std::iter::repeat_n(
            Permanent::new(names::STRIP_MINE),
            colorless_symbols(def, place),
        ));
    }
    if matches!(place, Place::Hand | Place::Graveyard | Place::Exile) {
        partners::add_return_costs(def, &mut battlefield);
    }
    let library = leak(without(LIBRARY, card));
    let own_library = with_witness_library(library_for(def, library), witness);
    let early = early(def, place);
    // XMage untaps the permanents of the player active as a scenario starts, so in the
    // opponent's turn theirs start untapped.
    let opponent: Vec<Permanent> = OPPONENT_PERMANENTS
        .iter()
        .chain(opponent_added)
        .filter(|p| p.card != card)
        .map(|&p| Permanent {
            tapped: p.tapped && !early,
            ..p
        })
        .collect();
    let at = if early {
        (TURN - 1, P1, TurnStep::PostcombatMain)
    } else {
        (TURN, P0, TurnStep::PrecombatMain)
    };
    let witness_cards = witness
        .iter()
        .flat_map(|witness| witness.hand.iter().copied());
    let cost_partners = battlefield[before..].iter().map(|p| p.card);
    let interactions = interaction_cards(witness_cards.chain(cost_partners));
    let mut scenario = Scenario::new(PREFIX)
        .at(at.0, at.1, at.2)
        .interaction(leak(interactions));
    scenario.setup.players[0] = PlayerSetup {
        hand: leak(hand),
        permanents: leak(battlefield),
        graveyard: leak(graveyard),
        exile,
        library: own_library,
        ..PlayerSetup::NEW
    };
    scenario.setup.players[1] = PlayerSetup {
        hand: leak(without(OPPONENT_HAND, card)),
        permanents: leak(opponent),
        graveyard: leak(opponent_graveyard),
        library,
        ..PlayerSetup::NEW
    };
    scenario
}

/// Play the original openings as well as this board. Adding legal targets can
/// hide the case where a spell or ability has no legal target.
pub(super) fn with_filter_partners(
    def: &'static CardDef,
    place: Place,
    start: &Scenario,
) -> Option<Scenario> {
    if matches!(place, Place::Mana(..)) {
        return None;
    }
    let players = &start.setup.players;
    let mut battlefield = [
        players[0].permanents.to_vec(),
        players[1].permanents.to_vec(),
    ];
    let before = battlefield.each_ref().map(Vec::len);
    if !partners::add(def, &mut battlefield, early(def, place)) {
        return None;
    }

    let [mine, theirs] = battlefield;
    let added = mine[before[0]..]
        .iter()
        .chain(&theirs[before[1]..])
        .map(|permanent| permanent.card);
    let other = interaction_cards(start.interaction.iter().copied().chain(added));
    let mut scenario = (*start).interaction(leak(other));
    scenario.setup.players[0].permanents = leak(mine);
    scenario.setup.players[1].permanents = leak(theirs);
    Some(scenario)
}

/// Keep the ordinary position and also try one with enough cards for fixed exile costs.
/// Distinct names let the runner identify a payment even when it has to ask which card to exile.
pub(super) fn with_graveyard_payment(
    def: &CardDef,
    place: Place,
    start: &Scenario,
) -> Option<Scenario> {
    let costs: Vec<_> = match place {
        Place::Hand => def.faces.iter().map(|face| face.additional_cost).collect(),
        Place::Graveyard => def
            .faces
            .iter()
            .flat_map(|face| face.casting)
            .filter(|option| option.from_graveyard())
            .map(|option| option.parts())
            .collect(),
        Place::Battlefield(face) => def
            .face(face)
            .abilities
            .iter()
            .filter(|ability| ability.zones().contains(Zone::Battlefield))
            .map(|ability| ability.cost().parts())
            .collect(),
        Place::Exile | Place::Mana(..) => return None,
    };
    let setup = start.setup.players[P0.index()];
    let mut graveyard = setup.graveyard.to_vec();
    for parts in costs {
        // Cards spent on one part cannot pay a later part of the same cost.
        let mut available = graveyard.clone();
        for part in parts {
            // Craft's materials may be graveyard cards too (see CR 702.167b).
            let (CostPart::Chosen(CostAction::Exile, chosen) | CostPart::Materials(chosen)) = part
            else {
                continue;
            };
            let Measure::Count(mut needed) = chosen.measure else {
                continue;
            };
            if chosen.zone != Zone::Graveyard {
                continue;
            }
            let eligible = |name: &str| {
                name != def.name
                    && crate::CARDS.get(name).is_some_and(|card| {
                        partners::matches(chosen.filter, P0, &|filter| {
                            printed(
                                filter,
                                Permanent::new(card.name),
                                card.front(),
                                Zone::Graveyard,
                            )
                        }) == Some(true)
                    })
            };
            available.retain(|name| {
                if needed > 0 && eligible(name) {
                    needed -= 1;
                    false
                } else {
                    true
                }
            });
            let candidates = props::ALL
                .iter()
                .map(|prop| prop.card)
                .chain(LANDS.iter().copied())
                .chain(crate::CARDS.cards().iter().map(|card| card.name));
            let mut added = 0;
            for name in candidates {
                if added == needed {
                    break;
                }
                if !graveyard.contains(&name) && eligible(name) {
                    graveyard.push(name);
                    added += 1;
                }
            }
        }
    }
    let added = &graveyard[setup.graveyard.len()..];
    if added.is_empty() {
        return None;
    }
    let interactions = interaction_cards(
        start
            .interaction
            .iter()
            .copied()
            .chain(added.iter().copied()),
    );
    let mut scenario = (*start).interaction(leak(interactions));
    scenario.setup.players[P0.index()].graveyard = leak(graveyard);
    Some(scenario)
}

/// Adds objects that can pay a spell's mana cost when mana itself is forbidden.
pub(super) fn with_object_payment(
    def: &CardDef,
    place: Place,
    start: &Scenario,
) -> Option<Scenario> {
    let face = def.front();
    let casts_here = match place {
        Place::Hand => true,
        Place::Graveyard => face
            .abilities
            .iter()
            .any(|a| a.self_cast_zone() == Some(Zone::Graveyard)),
        _ => false,
    };
    if !casts_here || !face.cant_spend_mana() {
        return None;
    }
    let mut scenario = *start;
    let setup = &mut scenario.setup.players[P0.index()];
    let mut graveyard = setup.graveyard.to_vec();
    // Start with the objects needed for the payment. XMage's automatic payer can tap
    // otherwise unused lands while setting up a no-mana payment.
    let mut permanents: Vec<_> = setup
        .permanents
        .iter()
        .copied()
        .filter(|permanent| {
            crate::CARDS.get(permanent.card).is_none_or(|card| {
                !card
                    .face(permanent.face)
                    .abilities
                    .iter()
                    .any(|a| a.kind() == AbilityKind::Mana)
            })
        })
        .collect();
    if face.keywords.contains(Keywords::DELVE) {
        graveyard.extend(std::iter::repeat_n(
            names::SWAMP,
            usize::from(face.cost.generic),
        ));
    } else if face.keywords.contains(Keywords::CONVOKE) {
        permanents.extend(std::iter::repeat_n(
            Permanent::new(props::COLORLESS_CREATURE.card),
            usize::from(face.cost.generic),
        ));
    }
    if face.keywords.contains(Keywords::CONVOKE) {
        let colored = (0..5).filter_map(|i| {
            let count = face.cost.symbols[i];
            (count > 0).then_some((1 << i, count))
        });
        for (colors, count) in colored.chain(face.cost.hybrid.pairs()) {
            let creature = [
                props::GREEN_CREATURE,
                props::GREEN_WHITE_CREATURE,
                props::FLIER,
            ]
            .into_iter()
            .map(|prop| prop.card)
            .filter(|&name| name != def.name)
            .find(|name| {
                crate::CARDS
                    .get(name)
                    .is_some_and(|card| card.front().colors.0 & colors != 0)
            })?;
            permanents.extend(std::iter::repeat_n(
                Permanent::new(creature),
                usize::from(count),
            ));
        }
    }
    setup.graveyard = leak(graveyard);
    setup.permanents = leak(permanents);
    Some(scenario)
}

/// Name added cards outside the props and the basic lands as explicit interactions.
fn interaction_cards(cards: impl Iterator<Item = &'static str>) -> Vec<&'static str> {
    let mut cards: Vec<_> = cards
        .filter(|card| !props::ALL.iter().any(|prop| prop.card == *card))
        .filter(|card| {
            crate::CARDS
                .cards()
                .iter()
                .any(|def| def.name == *card && !def.front().supertypes.contains(Supertypes::BASIC))
        })
        .collect();
    cards.sort_unstable();
    cards.dedup();
    cards
}

/// Supplement the base lands for the card's colored costs: a Mountain for each {R} and a Forest
/// for each {G}, and the Plains, Islands or Swamps that a cost needs beyond those in [`LANDS`],
/// as Doomsday's {B}{B}{B} needs a third Swamp. Battlefield openings also need to pay the
/// visible face's activation costs.
fn more_lands(def: &'static CardDef, place: Place) -> Vec<&'static str> {
    let abilities = match place {
        Place::Battlefield(face) => def.face(face).abilities,
        _ => &[],
    };
    let most = |color: ManaColor| {
        // The costs that cast the card from a graveyard: escape's and flashback's, and an
        // option a permission casts it from there with, as blitz's.
        let escape = def
            .faces
            .iter()
            .flat_map(|face| face.casting.iter().map(move |option| (face, option)))
            .filter(|(face, option)| {
                place == Place::Graveyard
                    && (option.from_graveyard()
                        || face.casts_self_using(Zone::Graveyard, option.option_kind()))
            })
            .map(|(_, option)| option.cost());
        let printed = def.faces.iter().map(|face| {
            let symbols = |cost: ManaCost| u16::from(cost.symbols[color.index()]);
            // A spell can pay both kickers in the same cast.
            let kicker: u16 = face
                .casting
                .iter()
                .filter_map(|option| match *option {
                    CastingOption::Kicker { cost, .. } => Some(symbols(cost)),
                    _ => None,
                })
                .sum();
            symbols(face.cost) + kicker + most_mode_mana(face, symbols)
        });
        printed
            .chain(escape.map(|cost| u16::from(cost.symbols[color.index()])))
            .chain(
                abilities
                    .iter()
                    .filter(|ability| ability.zones().contains(Zone::Battlefield))
                    .map(|ability| u16::from(ability.cost().mana.symbols[color.index()])),
            )
            .max()
            .unwrap_or(0)
    };
    let mut lands = Vec::new();
    for (color, land) in [
        (ManaColor::White, names::PLAINS),
        (ManaColor::Blue, names::ISLAND),
        (ManaColor::Black, names::SWAMP),
    ] {
        let have = LANDS.iter().filter(|&&l| l == land).count();
        lands.extend(vec![land; usize::from(most(color)).saturating_sub(have)]);
    }
    lands.extend(vec![names::MOUNTAIN; usize::from(most(ManaColor::Red))]);
    lands.extend(vec![names::FOREST; usize::from(most(ManaColor::Green))]);
    let total = def
        .faces
        .iter()
        .filter_map(|face| {
            let extra = most_mode_mana(face, |cost| {
                u16::try_from(cost.total(0)).unwrap_or(u16::MAX)
            });
            (extra != 0)
                .then(|| usize::try_from(face.cost.total(0)).unwrap_or(0) + usize::from(extra))
        })
        .max()
        .unwrap_or(0);
    lands.extend(std::iter::repeat_n(
        names::PLAINS,
        total.saturating_sub(LANDS.len() + lands.len()),
    ));
    without(&lands, def.name)
}

/// An opening funds the most expensive set of mode picks for each kind of mana, so
/// every tier can appear among the answers the generator walks.
fn most_mode_mana(face: &Face, amount: impl Fn(ManaCost) -> u16) -> u16 {
    let Some(modal) = face.spell_ability().and_then(Ability::modes) else {
        return 0;
    };
    if !modal.has_mode_costs() {
        return 0;
    }
    let mut costs: Vec<_> = modal.modes.iter().map(|mode| amount(mode.cost)).collect();
    costs.sort_unstable_by(|a, b| b.cmp(a));
    let picks = modal.extra.map_or(modal.choose, |extra| extra.max);
    if modal.repeat {
        return costs.first().copied().unwrap_or(0) * u16::from(picks);
    }
    costs.into_iter().take(usize::from(picks)).sum()
}

/// How many one-mana colorless sources can be needed in one payment. An additional
/// cost can be paid alongside the printed or an alternative cost.
fn colorless_symbols(def: &CardDef, place: Place) -> usize {
    let symbols =
        |cost: vellum_card::ManaCost| usize::from(cost.symbols[ManaColor::Colorless.index()]);
    let casting = def.faces.iter().map(|face| {
        let mut base = symbols(face.cost);
        let mut additional = 0;
        for &option in face.casting {
            if option.is_alternative() {
                base = base.max(symbols(option.cost()));
            } else {
                additional += symbols(option.cost());
            }
        }
        base + additional
            + usize::from(most_mode_mana(face, |cost| {
                u16::from(cost.symbols[ManaColor::Colorless.index()])
            }))
    });
    let (face, zone) = match place {
        Place::Hand => (FaceIx::FRONT, Zone::Hand),
        Place::Battlefield(face) | Place::Mana(face, _) => (face, Zone::Battlefield),
        Place::Graveyard => (FaceIx::FRONT, Zone::Graveyard),
        Place::Exile => (FaceIx::FRONT, Zone::Exile),
    };
    let activations = def
        .face(face)
        .abilities
        .iter()
        .filter(|ability| ability.zones().contains(zone))
        .map(|ability| symbols(ability.cost().mana));
    casting.chain(activations).max().unwrap_or_default()
}

/// What a scenario does before its opening: for a card on the battlefield with an ability
/// that triggers in its controller's beginning phase, play that phase from the turn before,
/// resolving what triggers. Passing priority, rather than advancing straight to the step, lets
/// each question such an ability asks ("you may draw two additional cards") be asked and its
/// answers explored.
pub(super) fn preamble(def: &'static CardDef, place: Place) -> Vec<Stimulus> {
    if early(def, place) {
        [TurnStep::Upkeep, TurnStep::PrecombatMain]
            .map(|step| Stimulus::PassUntil(TURN, step))
            .to_vec()
    } else {
        Vec::new()
    }
}
