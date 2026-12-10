//! Witnesses: fragments of a starting position under which two values of one field of a
//! vocabulary entry give different outcomes.
//!
//! The positions of [`super::position`] exist to make a card playable. Nothing in them puts a
//! regeneration shield in front of a destroy effect, or a permanent its owner does not control
//! in front of "its controller". A witness adds that: permanents and cards in hand, and a
//! fixed prelude of actions that player 0 takes before the opening, such as casting Death Ward
//! on a creature. The generator plays every opening of a card again from each witness of each
//! entry its effect data uses, whichever value the card's definition chose for the field: a
//! Damn written as a plain destroy still meets a shielded creature, and `XMage` and Forge, which
//! read the Oracle text for themselves, then disagree with Vellum.
//!
//! The mutation check (`crate::mutation`) finds a field no witness covers: a mutant of the
//! card with that field changed survives every scenario.

use vellum_card::words::Words;
use vellum_card::{
    Amount, Colors, Condition, CostAction, CostPart, CounterKind, Filter, Governed, KeywordEffect,
    Keywords, Modification, Node, Subtype, Zone as CardZone,
};
use vellum_engine::Zone;
use vellum_engine::card::{
    Ability, AbilityKind, Behavior, CardDef, Castings, Effect, FaceIx, Objects, Players, Rewrite,
    TargetKind, Types,
};
use vellum_scenario::{Action, P0, Permanent};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

mod entry;

/// A fragment of a starting position, played before an opening.
pub(super) struct Witness {
    /// What it adds, in words, for the names of the scenarios it starts.
    pub(super) words: &'static str,
    /// Player 0's added permanents, which also pay for the prelude.
    pub(super) mine: &'static [Permanent],
    /// Player 1's added permanents.
    pub(super) theirs: &'static [Permanent],
    /// Player 0's added cards in hand, which the prelude casts.
    pub(super) hand: &'static [&'static str],
    /// Player 1's added cards in their graveyard, on top.
    pub(super) theirs_graveyard: &'static [&'static str],
    /// Player 0's added cards in their graveyard, on top.
    pub(super) mine_graveyard: &'static [&'static str],
    /// Player 0's added cards on top of their library, top first.
    pub(super) mine_library: &'static [&'static str],
    /// What player 0 does before the opening, every question answered.
    pub(super) prelude: &'static [Action],
}

/// `Effect::Destroy`'s `regeneration`: a creature that is also a land, with a regeneration
/// shield from Death Ward, so that "can't be regenerated" is tested on a destroy effect that
/// takes creatures and on one that takes lands. With `Regeneration::Allowed` the shield
/// applies and the permanent stays; with `Forbidden` it is destroyed ([CR 701.19c]): "they
/// cause regeneration shields to not be applied."
///
/// [CR 701.19c]: https://yawgatog.com/resources/magic-rules/#R70119c
const REGENERATION_SHIELD: Witness = Witness {
    words: "with a regeneration shield",
    mine: &[
        Permanent::new(names::PLAINS),
        Permanent::new(names::DRYAD_ARBOR),
    ],
    theirs: &[],
    hand: &[props::REGENERATION.card],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        ME.casts(props::REGENERATION.card),
        ME.targets(names::DRYAD_ARBOR),
        Resolve,
    ],
};

/// A target that is an ability on the stack: player 0's Equipment and their one creature,
/// whose equip ability they activate for the card to respond to (`play.rs`), since nothing in
/// the starting positions puts an ability on the stack while its owner holds priority.
const ABILITY_TO_TARGET: Witness = Witness {
    words: "with an ability to target",
    mine: &[
        Permanent::new(props::EQUIPMENT.card),
        Permanent::new(props::THIEF.card),
    ],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// A `Players::ControllerOf` or `Players::OwnerOf` in any field: a permanent player 1 owns
/// and player 0 controls, an artifact creature Thieving Skydiver stole, so that "its
/// controller" and "its owner" name different players.
const STOLEN: Witness = Witness {
    words: "with a stolen creature",
    mine: &[
        Permanent::new(names::ISLAND),
        Permanent::new(names::ISLAND),
        Permanent::new(names::ISLAND),
    ],
    theirs: &[Permanent::new(names::ORNITHOPTER)],
    hand: &[props::THIEF.card],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        Action::Cast {
            player: P0,
            card: props::THIEF.card,
            face: FaceIx::FRONT,
            costs: Castings::only(0),
        },
        ME.x(1),
        Resolve,
        ME.targets(names::ORNITHOPTER),
        Resolve,
    ],
};

/// `Effect::ExchangeControl`: an artifact player 0 controls, `props::ARTIFACT`, already on the
/// battlefield, so that an exchange has a permanent of each player's to trade. The opening
/// positions give player 0 lands alone, and an exchange of a permanent "you control" for one
/// an opponent controls then has nothing to target.
const OWN_ARTIFACT: Witness = Witness {
    words: "with an artifact of one's own",
    mine: &[Permanent::new(props::ARTIFACT.card)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Each player has a choice of creature and artifact when the keep effect resolves.
const KEEP_CHOICES: Witness = Witness {
    words: "with several permanents of the same type",
    mine: &[
        Permanent::new(props::VANILLA.card),
        Permanent::new(props::FLIER.card),
        Permanent::new(props::ARTIFACT.card),
        Permanent::new(props::EQUIPMENT.card),
    ],
    theirs: &[
        Permanent::new(props::VANILLA.card),
        Permanent::new(props::FLIER.card),
        Permanent::new(props::ARTIFACT.card),
        Permanent::new(props::EQUIPMENT.card),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `KeywordEffect::Bolster`: two creatures of player 0's tied for the least toughness, a 3/1
/// and a 2/1, so that the player chooses which gets the counters (CR 701.39a).
const TIED_CREATURES: Witness = Witness {
    words: "with two creatures tied for the least toughness",
    mine: &[
        Permanent::new(props::FLIER.card),
        Permanent::new(props::VANILLA.card),
    ],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `KeywordEffect::Bolster`: a 2/1 that Holy Strength makes a 3/3 beside a 2/2, so that
/// bolster reading printed toughness would choose the 2/1 and reading toughness as continuous
/// effects leave it chooses the 2/2.
const CHANGED_TOUGHNESS: Witness = Witness {
    words: "with a creature whose toughness an Aura raised",
    mine: &[
        Permanent::new(names::PLAINS),
        Permanent::new(props::VANILLA.card),
        Permanent::new(props::GREEN_CREATURE.card),
    ],
    theirs: &[],
    hand: &[names::HOLY_STRENGTH],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        ME.casts(names::HOLY_STRENGTH),
        ME.targets(props::VANILLA.card),
        Resolve,
    ],
};

/// A spell that targets an Aura needs one cast onto a creature. A loose Aura on the starting
/// battlefield would go to the graveyard before the spell could target it.
pub(super) const ATTACHED_AURA: Witness = Witness {
    words: "with an attached Aura",
    mine: &[Permanent::new(props::THIEF.card)],
    theirs: &[],
    hand: &[names::HOLY_STRENGTH],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        ME.casts(names::HOLY_STRENGTH),
        ME.targets(props::THIEF.card),
        Resolve,
    ],
};

pub(super) fn requires_aura(filter: Filter) -> bool {
    match filter {
        Filter::SubtypeWord(word) => word.read(&Words::NONE) == Subtype::Aura,
        Filter::All(parts) => parts.iter().copied().any(requires_aura),
        Filter::AnyOf(parts) => parts.iter().copied().all(requires_aura),
        _ => false,
    }
}

/// A creature card in player 1's graveyard, for a spell that targets one, as Animate Dead's
/// "enchant creature card in a graveyard": the starting graveyards hold an instant and a
/// sorcery alone, so such a spell could never be cast.
const CREATURE_CARD_IN_GRAVEYARD: Witness = Witness {
    words: "with a creature card in a graveyard",
    mine: &[],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[props::VANILLA.card],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// A creature card in player 0's own graveyard, for a spell that targets one only in "your
/// graveyard", as Dread Return's: the witness above puts the creature in player 1's graveyard,
/// where such a spell has no target.
const CREATURE_CARD_IN_YOUR_GRAVEYARD: Witness = Witness {
    words: "with a creature card in your graveyard",
    mine: &[],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[props::VANILLA.card],
    mine_library: &[],
    prelude: &[],
};

/// A Spirit card in player 0's own graveyard, for an ability that returns a card of that
/// creature type from "your graveyard", as soulshift does: the witnesses above hold a vanilla
/// Elk, which no Spirit filter matches.
const SPIRIT_CARD_IN_YOUR_GRAVEYARD: Witness = Witness {
    words: "with a Spirit card in your graveyard",
    mine: &[],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[props::FLIER.card],
    mine_library: &[],
    prelude: &[],
};

fn targets_a_spirit_card_of_yours(ability: &Ability) -> bool {
    ability.targets().iter().any(|spec| {
        let mut yours = false;
        let mut spirit = false;
        spec.filter.walk(&mut |node| match node {
            Node::Filter(Filter::Whose(Players::You)) => yours = true,
            Node::Filter(Filter::SubtypeWord(word)) => {
                spirit |= word.read(&Words::NONE) == Subtype::Spirit;
            }
            _ => {}
        });
        yours && spirit && spec.kind == TargetKind::GraveyardCard
    })
}

fn targets_a_creature_card_of_yours(ability: &Ability) -> bool {
    ability.targets().iter().any(|spec| {
        let mut yours = false;
        spec.filter.walk(&mut |node| {
            if let Node::Filter(Filter::Whose(Players::You)) = node {
                yours = true;
            }
        });
        yours && targets_a_creature_card(ability)
    })
}

fn targets_a_creature_card(ability: &Ability) -> bool {
    ability.targets().iter().any(|spec| {
        let mut creature = false;
        spec.filter.walk(&mut |node| {
            if let Node::Filter(Filter::Types(types)) = node {
                creature |= types.intersects(Types::CREATURE);
            }
        });
        spec.kind == TargetKind::GraveyardCard && creature
    })
}

/// The starting positions put creatures on the opponent's battlefield. A static
/// effect on creatures its source's controller controls needs one on that side too, as does
/// an entering permanent that can copy one of its controller's creatures.
const OWN_CREATURE: Witness = Witness {
    words: "with a creature of one's own",
    mine: &[Permanent::new(props::THIEF.card)],
    theirs: &[],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `Effect::SkipNextUntap`, and stun counters put by an effect: a tapped creature of player
/// 1's, beside the untapped ones the starting positions give them, so that the effect meets a
/// permanent already tapped, which still skips its controller's next untap step (or loses a
/// stun counter there), as well as one the card itself taps.
const TAPPED_CREATURE: Witness = Witness {
    words: "with a tapped creature",
    mine: &[],
    theirs: &[Permanent::new(props::VANILLA.card).tapped()],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Flanking's "a creature without flanking" (CR 702.25a): player 1 gets an untapped Benalish
/// Cavalry, which has flanking, beside Balduvian Bears, which has none, so that a flanking
/// attacker meets a blocker its trigger ignores as well as one it shrinks. A mutant that drops
/// the filter shrinks the Cavalry too.
const FLANKING_BLOCKER: Witness = Witness {
    words: "with a blocker with flanking",
    mine: &[],
    theirs: &[
        Permanent::new(names::BENALISH_CAVALRY),
        Permanent::new(names::BALDUVIAN_BEARS),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// Fear, intimidate, skulk and horsemanship (CR 702.36b, CR 702.13b, CR 702.118b,
/// CR 702.31b): player 1 gets untapped blockers of each kind, Balduvian Bears (a green 2/2),
/// Ornithopter (an artifact creature), Dross Prowler (a black 2/1), Shu Cavalry (with
/// horsemanship) and Craw Wurm (a 6/4). Each is a legal blocker under some of the keywords
/// and not under others, so a mutant that swaps one keyword for another changes which blocks
/// are offered.
const EVASION_BLOCKERS: Witness = Witness {
    words: "with blockers of each kind",
    mine: &[],
    theirs: &[
        Permanent::new(names::BALDUVIAN_BEARS),
        Permanent::new(names::ORNITHOPTER),
        Permanent::new(names::DROSS_PROWLER),
        Permanent::new(names::SHU_CAVALRY),
        Permanent::new(names::CRAW_WURM),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// The keywords [`EVASION_BLOCKERS`] tells apart.
const BLOCKING_RESTRICTIONS: Keywords = Keywords::FEAR
    .union(Keywords::INTIMIDATE)
    .union(Keywords::SKULK)
    .union(Keywords::HORSEMANSHIP);

/// Whether a face of `def` has, or a static ability of it grants, one of
/// [`BLOCKING_RESTRICTIONS`].
fn restricts_blockers(def: &CardDef) -> bool {
    def.faces.iter().any(|face| {
        face.keywords.intersects(BLOCKING_RESTRICTIONS)
            || (face.abilities.iter().chain(face.grants))
                .filter_map(Ability::layer)
                .flat_map(|layer| layer.modifications)
                .any(|m| {
                    matches!(m, Modification::AddKeywords(k) if k.intersects(BLOCKING_RESTRICTIONS))
                })
    })
}

/// `Effect::Proliferate`: a creature of player 0's with a +1/+1 counter and one of player 1's
/// with a -1/-1 counter, so that proliferate has permanents to choose and each player's choice
/// shows which kinds it adds to. Player 1's creature is tapped so that it never blocks: how much
/// of a trampler's damage goes to a blocker with a -1/-1 counter is the attacker's choice,
/// which the generated scenarios leave to each engine.
const COUNTERS: Witness = Witness {
    words: "with counters on creatures",
    mine: &[Permanent::new(props::THIEF.card).counters(CounterKind::PlusOne, 1)],
    theirs: &[Permanent::new(props::GREEN_CREATURE.card)
        .counters(CounterKind::MinusOne, 1)
        .tapped()],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// `Condition::DealtDamageThisTurn`: Lightning Bolt already cast at player 1 this turn, so that a
/// bloodthirst permanent cast afterwards ("if an opponent was dealt damage this turn") enters
/// with its counters. The opening positions deal no damage before the card acts.
const DAMAGED_OPPONENT: Witness = Witness {
    words: "after damage to the opponent",
    mine: &[Permanent::new(names::MOUNTAIN)],
    theirs: &[],
    hand: &[names::LIGHTNING_BOLT],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[
        ME.casts(names::LIGHTNING_BOLT),
        ME.targets_player(THEM),
        Resolve,
    ],
};

/// Whether an ability's condition asks if a player was dealt damage this turn.
fn asks_if_damage_was_dealt(ability: &Ability) -> bool {
    matches!(ability.condition(), Some(Condition::DealtDamageThisTurn(_)))
}

/// Whether an instruction of `def` keeps permanents from untapping in their controller's next
/// untap step, by skipping it or with stun counters, so that its runs go on past that step
/// (`play.rs`). A stun counter makes the untap step remove it instead (CR 122.1d).
pub(super) fn skips_untap(def: &CardDef) -> bool {
    (def.faces
        .iter()
        .flat_map(|face| face.abilities.iter().chain(face.grants)))
    .any(|a| {
        matches!(a.body(), Behavior::Data(effect)
            if effect.any(&|e| matches!(e, Effect::SkipNextUntap(_)) || stuns(e)))
    })
}

/// Whether the instruction puts stun counters on permanents.
fn stuns(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::AddCounters {
            kind: CounterKind::Stun,
            ..
        }
    )
}

/// `TargetSpec::up_to_carried`: two more creatures of player 1's, so that "up to that many
/// target creatures" has three to choose from and the number the ability carries, from none
/// to two in the openings, decides how many it takes.
const THREE_TARGETS: Witness = Witness {
    words: "with three creatures to target",
    mine: &[],
    theirs: &[
        Permanent::new(props::FLIER.card),
        Permanent::new(props::GREEN_CREATURE.card),
    ],
    hand: &[],
    theirs_graveyard: &[],
    mine_graveyard: &[],
    mine_library: &[],
    prelude: &[],
};

/// A casting option can exile a card from hand. Supply a card of the color the cost asks
/// for, separately from the blue creature spell used to set up a response.
const fn exile_witness(words: &'static str, hand: &'static [&'static str]) -> Witness {
    Witness {
        words,
        hand,
        mine: &[],
        theirs: &[],
        theirs_graveyard: &[],
        mine_graveyard: &[],
        mine_library: &[],
        prelude: &[],
    }
}

static CARDS_TO_EXILE: [(Colors, Witness); 5] = [
    (
        Colors::WHITE,
        exile_witness("with another white card in hand", &[props::FLIER.card]),
    ),
    (
        Colors::BLUE,
        exile_witness(
            "with another blue card in hand",
            &[props::UNTARGETED_SPELL.card],
        ),
    ),
    (
        Colors::BLACK,
        exile_witness(
            "with another black card in hand",
            &[props::FLASH_CREATURE.card],
        ),
    ),
    (
        Colors::RED,
        exile_witness("with another red card in hand", &[names::LIGHTNING_BOLT]),
    ),
    (
        Colors::GREEN,
        exile_witness(
            "with another green card in hand",
            &[props::GREEN_CREATURE.card],
        ),
    ),
];

fn exile_witnesses(def: &CardDef) -> impl Iterator<Item = &'static Witness> {
    let mut colors = Colors::NONE;
    for part in def.faces.iter().flat_map(|face| {
        face.additional_cost
            .iter()
            .chain(face.casting.iter().flat_map(|option| option.parts()))
    }) {
        if let CostPart::Chosen(CostAction::Exile, chosen) = part
            && chosen.zone == Zone::Hand
        {
            let mut named = Colors::NONE;
            chosen.filter.walk(&mut |node| {
                if let Node::Filter(Filter::ColorWords(word)) = node {
                    named = named.union(word.read(&Words::NONE));
                }
            });
            colors = colors.union(if named == Colors::NONE {
                Colors::BLUE
            } else {
                named
            });
        }
    }
    CARDS_TO_EXILE
        .iter()
        .filter_map(move |(color, witness)| colors.intersects(*color).then_some(witness))
}

fn affects_own_creatures(ability: &Ability) -> bool {
    let Some(Objects::All {
        zone: Zone::Battlefield,
        filter,
    }) = ability.layer().map(|layer| layer.affected)
    else {
        return false;
    };
    let mut creature = false;
    let mut own = false;
    filter.walk(&mut |node| match node {
        Node::Filter(Filter::Types(types)) => creature |= types.intersects(Types::CREATURE),
        Node::Filter(Filter::Whose(Players::You)) => own = true,
        _ => {}
    });
    creature && own
}

fn copies_as_it_enters(ability: &Ability) -> bool {
    ability
        .replacement()
        .is_some_and(|replacement| matches!(replacement.rewrite, Rewrite::EnterAsCopy { .. }))
}

/// An `Amount::Counters` over objects other than the card itself: a creature player 0 controls
/// with one counter of `kind`, so that a condition on the counters among permanents, such as
/// "if you control a creature with a +1/+1 counter on it", is true in some starting position.
/// The starting positions put no counters on any permanent but the card, so without this the
/// true branch of such a condition is never played.
fn counter_on_creature(kind: CounterKind) -> &'static Witness {
    let words = format!("with a {} counter on a creature", kind.name());
    Box::leak(Box::new(Witness {
        words: Box::leak(words.into_boxed_str()),
        mine: Vec::leak(vec![Permanent::new(props::THIEF.card).counters(kind, 1)]),
        theirs: &[],
        hand: &[],
        theirs_graveyard: &[],
        mine_graveyard: &[],
        mine_library: &[],
        prelude: &[],
    }))
}

/// The kinds of counter `def` counts on permanents other than itself.
fn counted_kinds(def: &CardDef) -> Vec<CounterKind> {
    let mut kinds = Vec::new();
    def.walk(&mut |node| {
        if let Node::Amount(Amount::Counters(objects, kind)) = node
            && !matches!(objects, Objects::This)
            && !kinds.contains(kind)
        {
            kinds.push(*kind);
        }
    });
    kinds
}

/// The witnesses of one instruction's own fields, its children aside.
fn of(effect: &Effect) -> Vec<&'static Witness> {
    let mut out = Vec::new();
    match effect {
        Effect::Destroy { .. } => out.push(&REGENERATION_SHIELD),
        Effect::KeepByTypeSacrificeRest { .. } => out.push(&KEEP_CHOICES),
        Effect::ExchangeControl(..) => out.push(&OWN_ARTIFACT),
        Effect::SkipNextUntap(_) => out.push(&TAPPED_CREATURE),
        Effect::Keyword(KeywordEffect::Bolster { .. }) => {
            out.extend([&TIED_CREATURES, &CHANGED_TOUGHNESS]);
        }
        Effect::Proliferate => out.push(&COUNTERS),
        effect if stuns(effect) => out.push(&TAPPED_CREATURE),
        _ => {}
    }
    let operands = effect.operands();
    let names_an_object_s_player = [operands.players, operands.others]
        .into_iter()
        .flatten()
        .any(|p| matches!(p, Players::ControllerOf(_) | Players::OwnerOf(_)));
    if names_an_object_s_player {
        out.push(&STOLEN);
    }
    out
}

/// The witnesses of `def`'s static abilities and resolving instructions, each once.
/// Augur of Autumn's coven met: creatures of powers 1, 2 and 3 for player 0.
const THREE_POWERS: &[Permanent] = &[
    Permanent::new(names::EAGER_CADET),
    Permanent::new(names::GRIZZLY_BEARS),
    Permanent::new(names::CENTAUR_COURSER),
];

/// A card on top of player 0's library for a rule change that lets them play lands or cast
/// spells from there (`Governed::PlayLandsFrom(Zone::Library)`, `Governed::CastFromLibraryTop`):
/// a land; a creature with creatures of three powers, so a coven condition holds; the same
/// creature with three creatures of one power, so it does not; and a noncreature spell with
/// three powers. The opening that plays or casts the top card is `play.rs`'s.
const LIBRARY_TOPS: [Witness; 4] = {
    const fn top(
        words: &'static str,
        mine: &'static [Permanent],
        card: &'static [&'static str],
    ) -> Witness {
        Witness {
            words,
            mine,
            theirs: &[],
            hand: &[],
            theirs_graveyard: &[],
            mine_graveyard: &[],
            mine_library: card,
            prelude: &[],
        }
    }
    [
        top("with a land on top of the library", &[], &[names::FOREST]),
        top(
            "with a creature on top of the library and three powers",
            THREE_POWERS,
            &[names::SAVANNAH_LIONS],
        ),
        top(
            "with a creature on top of the library and one power",
            &[Permanent::new(names::GRIZZLY_BEARS); 3],
            &[names::SAVANNAH_LIONS],
        ),
        top(
            "with an artifact on top of the library and three powers",
            THREE_POWERS,
            &[props::ARTIFACT.card],
        ),
    ]
};

/// Whether a static ability of `def` lets its controller play or cast the top card of their
/// library ([`LIBRARY_TOPS`]).
fn plays_library_top(def: &CardDef) -> bool {
    (def.faces.iter().flat_map(|face| face.abilities)).any(|a| {
        a.rule().is_some_and(|rule| {
            matches!(
                rule.what,
                Governed::PlayLandsFrom(CardZone::Library) | Governed::CastFromLibraryTop(_)
            )
        })
    })
}

/// The top card of player 0's library in `start`, if `def` lets its controller play or cast
/// it ([`plays_library_top`]), so an opening may take that action.
pub(super) fn library_top(
    def: &CardDef,
    start: &vellum_scenario::Scenario,
) -> Option<&'static str> {
    (plays_library_top(def))
        .then(|| start.setup.players[0].library.first().copied())
        .flatten()
}

pub(super) fn witnesses(def: &'static CardDef) -> Vec<&'static Witness> {
    let found = std::cell::RefCell::new(Vec::<&'static Witness>::new());
    let resolves = |a: &Ability| {
        matches!(
            a.kind(),
            AbilityKind::Spell | AbilityKind::Activated | AbilityKind::Triggered
        )
    };
    let abilities = def
        .faces
        .iter()
        .flat_map(|face| face.abilities.iter().chain(face.grants));
    if abilities
        .clone()
        .any(|ability| affects_own_creatures(ability) || copies_as_it_enters(ability))
    {
        found.borrow_mut().push(&OWN_CREATURE);
    }
    if abilities.clone().any(Ability::is_flanking) {
        found.borrow_mut().push(&FLANKING_BLOCKER);
    }
    if restricts_blockers(def) {
        found.borrow_mut().push(&EVASION_BLOCKERS);
    }
    let targets_abilities =
        |a: &Ability| (a.targets().iter()).any(|t| t.kind.abilities().is_some());
    if abilities.clone().any(targets_abilities) {
        found.borrow_mut().push(&ABILITY_TO_TARGET);
    }
    if abilities.clone().any(|a| {
        a.targets()
            .iter()
            .any(|t| t.kind == TargetKind::Permanent && requires_aura(t.filter))
    }) {
        found.borrow_mut().push(&ATTACHED_AURA);
    }
    if abilities
        .clone()
        .any(|a| a.targets().iter().any(|t| t.up_to_carried))
    {
        found.borrow_mut().push(&THREE_TARGETS);
    }
    found.borrow_mut().extend(exile_witnesses(def));
    found
        .borrow_mut()
        .extend(entry::entry_witnesses(def).iter().copied());
    if abilities.clone().any(targets_a_creature_card) {
        found.borrow_mut().push(&CREATURE_CARD_IN_GRAVEYARD);
    }
    if abilities.clone().any(targets_a_creature_card_of_yours) {
        found.borrow_mut().push(&CREATURE_CARD_IN_YOUR_GRAVEYARD);
    }
    if abilities.clone().any(targets_a_spirit_card_of_yours) {
        found.borrow_mut().push(&SPIRIT_CARD_IN_YOUR_GRAVEYARD);
    }
    for kind in counted_kinds(def) {
        found.borrow_mut().push(counter_on_creature(kind));
    }
    if abilities.clone().any(asks_if_damage_was_dealt) {
        found.borrow_mut().push(&DAMAGED_OPPONENT);
    }
    if plays_library_top(def) {
        found.borrow_mut().extend(LIBRARY_TOPS.iter());
    }
    for ability in abilities.filter(|a| resolves(a)) {
        let Behavior::Data(effect) = ability.body() else {
            continue;
        };
        effect.any(&|instruction| {
            let mut found = found.borrow_mut();
            for witness in of(instruction) {
                if !found.iter().any(|&w| std::ptr::eq(w, witness)) {
                    found.push(witness);
                }
            }
            false
        });
    }
    found.into_inner()
}
