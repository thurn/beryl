//! Public counts shown when either player inspects a permanent.

use vellum_card::{Ability, Amount, Comparison, Condition, FaceIx, Filter, Objects, Players};
use vellum_engine::filter::Evaluate as _;
use vellum_engine::static_ability::{GraveyardScope, state_condition};
use vellum_engine::{
    GameTable, Layout, Observation, PlayerSet, Seat, UnsignedNumber as _, Zone, ZoneKey,
};
use vellum_messages::{Arg, Msg};

use super::{ConditionProgress, rules_text};

pub(super) fn of<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Vec<ConditionProgress> {
    let object = obs.object(slot);
    if object.zone() != Zone::Battlefield || object.face() == FaceIx::DOWN || object.is_phased_out()
    {
        return Vec::new();
    }
    let mut progress: Vec<(Amount, bool, ConditionProgress)> = Vec::new();
    let controller = obs.controller(slot);
    for (id, ability) in obs.shown().abilities(t, slot) {
        let Some((amount, of)) = threshold(ability) else {
            continue;
        };
        let label = super::candidates::face_ability(t, obs, slot, id)
            .and_then(|(card, face, index)| rules_text::ability_word(t, card, face, index));
        let counted = match amount {
            Amount::CardTypesAmong(objects) => graveyard_types(t, obs, controller, objects),
            Amount::Counters(Objects::This, kind) => Some(Counted {
                count: obs.shown().counters_of(slot, *kind).to_u32_saturating(),
                subject: Msg::hud_progress_counters(kind.name()),
                description: Msg::default(),
                items: Vec::new(),
            }),
            Amount::Count(Objects::All {
                zone: Zone::Battlefield,
                filter,
            }) => {
                let words = obs.ability_words(slot, id);
                let count = obs
                    .battlefield()
                    .iter()
                    .copied()
                    .filter(|&other| {
                        !obs.object(other).is_phased_out()
                            && filter.matches(obs.shown(), t, other, controller, &words)
                    })
                    .count();
                Some(Counted {
                    count: u32::try_from(count).expect("the battlefield fits in u32"),
                    // The card renderer's words for the filter: card text, which is data.
                    subject: Msg::literal(vellum_card::render::render_card_filter(*filter, &words)),
                    description: Msg::default(),
                    items: Vec::new(),
                })
            }
            Amount::Count(Objects::InZoneOf {
                zone,
                players: Players::You,
                filter: Filter::Any,
            }) if matches!(zone, Zone::Graveyard | Zone::Hand | Zone::Library) => {
                let count = obs.zone(ZoneKey::Of(controller, *zone)).count();
                Some(Counted {
                    count,
                    subject: Msg::hud_progress_cards_in(zone_name(obs, controller, *zone)),
                    description: Msg::default(),
                    items: Vec::new(),
                })
            }
            _ => None,
        };
        if let Some(counted) = counted {
            let printed = label.is_some();
            let fact = ConditionProgress {
                label: label.map_or(counted.subject, Msg::Literal),
                count: counted.count,
                of,
                description: counted.description,
                // Card type names, as a type line prints them: card text, which is data.
                items: counted.items.into_iter().map(Msg::Literal).collect(),
            };
            // One paragraph can supply both a continuous effect and a rule change.
            let same_count = progress.iter_mut().find(|(source, named, entry)| {
                source == amount
                    && entry.of == of
                    && (!*named || !printed || entry.label == fact.label)
            });
            if let Some((_, named, entry)) = same_count {
                if printed && !*named {
                    *named = true;
                    *entry = fact;
                }
            } else {
                progress.push((*amount, printed, fact));
            }
        }
    }
    progress.into_iter().map(|(_, _, fact)| fact).collect()
}

fn threshold(ability: &Ability) -> Option<(&Amount, u8)> {
    let condition = ability
        .layer()
        .and_then(|layer| layer.condition.as_ref())
        .or_else(|| ability.condition())
        .or_else(|| state_condition(ability))?;
    // Progress counts up toward a threshold, so only a condition that turns on once a count
    // reaches a number has any: "four or more" is 4, "more than three" is 4. "One or fewer"
    // and "exactly two" are no threshold to count toward.
    match condition {
        Condition::Compare(amount, Comparison::AtLeast, Amount::Fixed(of))
        | Condition::Compare(Amount::Fixed(of), Comparison::AtMost, amount) => Some((amount, *of)),
        Condition::Compare(amount, Comparison::MoreThan, Amount::Fixed(below))
        | Condition::Compare(Amount::Fixed(below), Comparison::LessThan, amount) => {
            Some((amount, below.checked_add(1)?))
        }
        _ => None,
    }
}

struct Counted {
    count: u32,
    subject: Msg,
    description: Msg,
    items: Vec<String>,
}

/// The graveyards whose card types a condition counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Graveyards {
    All,
    Shared,
    Yours,
    Theirs,
}

impl Graveyards {
    fn words(self) -> Msg {
        match self {
            Graveyards::All => Msg::hud_progress_all_graveyards(),
            Graveyards::Shared => Msg::hud_progress_shared_graveyard(),
            Graveyards::Yours => Msg::hud_progress_your_graveyard(),
            Graveyards::Theirs => Msg::hud_progress_their_graveyard(),
        }
    }
}

fn graveyard_types<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    controller: Seat,
    objects: &Objects,
) -> Option<Counted> {
    let scope = GraveyardScope::of(objects)?;
    let (owners, place) = match scope {
        GraveyardScope::All => (obs.zone_owners(Zone::Graveyard), Graveyards::All),
        GraveyardScope::Controller => (
            PlayerSet::only(controller),
            if obs.shares_zones() {
                Graveyards::Shared
            } else if obs.viewer() == controller {
                Graveyards::Yours
            } else {
                Graveyards::Theirs
            },
        ),
    };
    let types = obs.shown().graveyard_card_types(t, owners);
    let items = vellum_engine::card::Types::NAMED
        .iter()
        .filter(|&&(kind, _)| types.contains(kind))
        .map(|&(_, name)| {
            let (first, rest) = name.split_at(1);
            format!("{first}{}", rest.to_ascii_lowercase())
        })
        .collect();
    let count = types.0.count_ones();
    let description = if types == vellum_engine::card::Types::NONE {
        match place {
            Graveyards::Yours => Msg::hud_progress_your_graveyard_empty(),
            Graveyards::Theirs => Msg::hud_progress_their_graveyard_empty(),
            Graveyards::All | Graveyards::Shared => Msg::hud_progress_no_card_types(),
        }
    } else if place == Graveyards::Yours {
        Msg::hud_progress_your_card_types(count.into())
    } else {
        Msg::hud_progress_card_types_in(place.words())
    };
    Some(Counted {
        count,
        subject: Msg::hud_progress_card_types(),
        description,
        items,
    })
}

fn zone_name<L: Layout>(obs: Observation<'_, L>, controller: Seat, zone: Zone) -> Arg {
    Arg::from(match (zone, obs.viewer() == controller) {
        (Zone::Graveyard, true) => Msg::hud_progress_your_graveyard(),
        (Zone::Graveyard, false) => Msg::hud_progress_their_graveyard(),
        (Zone::Hand, true) => Msg::hud_progress_your_hand(),
        (Zone::Hand, false) => Msg::hud_progress_their_hand(),
        (Zone::Library, true) => Msg::hud_progress_your_library(),
        (Zone::Library, false) => Msg::hud_progress_their_library(),
        _ => unreachable!("only hands, libraries and graveyards are counted here"),
    })
}
