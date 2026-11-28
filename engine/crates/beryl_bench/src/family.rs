//! The present-cost benchmark: what a family of cards costs a rollout while one of them is in
//! play (`docs/benchmarking.md`, "The present-cost gate").
//!
//! A family is a few cards swapped into [`WU_CONTROL`] ([`Family`], [`FAMILIES`]). Its
//! positions are cut from seeded games between greedy agents playing that deck, each with a
//! card of the family on the battlefield, on the stack or the source of an effect in force
//! ([`FamilyWorkload::new`]). Each position is rolled out under the rollout policy, and every
//! step of every rollout is paired: from the state S the rollout is at, [`control`] builds S',
//! the same state with the family taken out, and the rollout's choice is applied to both and
//! the game advanced to the next decision, each in a function of its own
//! ([`present_step`], [`control_step`]), which is what Callgrind counts. The rollout goes on
//! from S; S' is dropped. Rollouts with and without the family would play different games, and
//! a game with more combat or more passes moves the instructions per decision by more than a
//! mechanism does; a step from one state isolates the mechanism.
//!
//! The control replaces each permanent and spell of the family with its stand-in
//! ([`stand_in`]), the same card with no static or triggered ability and no keyword, and ends
//! every effect a card of the family created. A card of the family in a hand, a library or a
//! graveyard stays: no ability of these cards works there.
//!
//! The control runs on a table of its own ([`control_table`]): the same cards under the same
//! indices, with the capabilities ([`beryl_engine::table::Capability`]) the game would have if
//! no card of the family, no stand-in and no token only they make were in it. The engine
//! switches a path on for every game whose cards can use it (banding's combat, a turn plan, a
//! split card's characteristics), so a control on the present table would pay for every path
//! the family switches on, and the ratio would see only what its permanents' abilities do.

use std::hint::black_box;

use beryl_cards::CARDS;
use beryl_cards::decks::WU_CONTROL;
use beryl_cards::names;
use beryl_engine::card::{Ability, AbilityIx, AbilityKind, CardDef, CastingOption, Face, Keywords};
use beryl_engine::state::{Affects, Payload};
use beryl_engine::{
    CardIx, Choice, Decision, Format, GameTable, Observation, Outcome, Profile, Replay, Scratch,
    StallReason, State, Step, Stops, Zone, apply, apply_decided, next, observe, rederive,
};
use beryl_search::{Agent, AgentDecision, GreedyAgent, Inline, RolloutPolicy};
use beryl_session::save::Chosen;

use crate::rollout::SEED;

/// A family: cards swapped into [`WU_CONTROL`], each `(count, card, replaced)`: `count` copies of
/// `card` in place of as many of `replaced`, so the deck keeps its size.
#[derive(Clone, Copy, Debug)]
pub struct Family {
    /// The name `just count-gate --family` takes and `count-gate.toml` keys its bar by.
    pub name: &'static str,
    pub swaps: &'static [(u8, &'static str, &'static str)],
}

/// Every family with a corpus. Adding one: an entry here, its id on both benchmarks in
/// `benches/family_counts.rs`, and its bar in `count-gate.toml` (`docs/benchmarking.md`).
pub const FAMILIES: &[Family] = &[
    // The control of the method: Tundra has no static or triggered ability, so its stand-in
    // is the same card under another index and the family must measure 1.00.
    Family {
        name: "blank",
        swaps: &[(1, names::TUNDRA, names::PLAINS)],
    },
    // The two cards whose static abilities the layers apply: an Aura that changes the
    // enchanted permanent's types and grants it crew, and an Equipment that gives +1/+1.
    Family {
        name: "attachments",
        swaps: &[
            (1, names::SWIFT_RECONFIGURATION, names::STOCK_UP),
            (1, names::SWIFT_RECONFIGURATION, names::THIRST_FOR_DISCOVERY),
            (1, names::SWIFT_RECONFIGURATION, names::WINDS_OF_ABANDON),
            (1, names::LEONIN_SCIMITAR, names::CURRENCY_CONVERTER),
            (1, names::LEONIN_SCIMITAR, names::STAFF_OF_THE_STORYTELLER),
            (1, names::LEONIN_SCIMITAR, names::FRACTURED_IDENTITY),
        ],
    },
    // The cards whose effects need every layer: Blood Moon (type changing, layer 4),
    // Humility (abilities and power and toughness, layers 6 and 7b), Glorious Anthem
    // (layer 7c) and Tarmogoyf (a characteristic-defining ability reading graveyards,
    // layer 7a). Mountains and Forests stand in for basics so Blood Moon and Tarmogoyf
    // can be cast.
    Family {
        name: "layers",
        swaps: &[
            (1, names::BLOOD_MOON, names::REPRIEVE),
            (1, names::HUMILITY, names::OUST),
            (1, names::GLORIOUS_ANTHEM, names::PORTABLE_HOLE),
            (1, names::GLORIOUS_ANTHEM, names::NO_MORE_LIES),
            (1, names::TARMOGOYF, names::COUNTERSPELL),
            (1, names::TARMOGOYF, names::DAMN),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // The replacement pipeline's cards (CR 614, 616): Rest in Peace (graveyard to exile),
    // Chains of Mephistopheles (draws, with a choice of order against other replacements),
    // Containment Priest (creatures that were not cast) and Furnace of Rath (damage doubled).
    Family {
        name: "replacement",
        swaps: &[
            (1, names::REST_IN_PEACE, names::REPRIEVE),
            (1, names::CHAINS_OF_MEPHISTOPHELES, names::OUST),
            (1, names::CONTAINMENT_PRIEST, names::PORTABLE_HOLE),
            (1, names::FURNACE_OF_RATH, names::NO_MORE_LIES),
        ],
    },
    // The costs family: Trinisphere (a floor on a spell's total cost, CR 601.2f), Thalia (a
    // static increase on noncreature spells), Pithing Needle (a prohibition keyed on a chosen
    // name) and Cavern of Souls (mana that remembers what it may pay for). Cost rules are read
    // at every priority for every card in hand.
    Family {
        name: "costs",
        swaps: &[
            (1, names::TRINISPHERE, names::CURRENCY_CONVERTER),
            (1, names::THALIA_GUARDIAN_OF_THRABEN, names::TRINKET_MAGE),
            (1, names::PITHING_NEEDLE, names::STAFF_OF_THE_STORYTELLER),
            (2, names::CAVERN_OF_SOULS, names::PLAINS),
        ],
    },
    // The every-zone and text family: Painter's Servant (a color added to every card in
    // every zone, CR 613.1e), Mind Bend and Crystal Spray (a text-changing effect on a
    // permanent or spell, CR 612) and Underworld Breach (casting from the graveyard, with
    // an escape cost). Mountains stand in for Plains so Breach can be cast.
    Family {
        name: "zones-and-text",
        swaps: &[
            (1, names::PAINTERS_SERVANT, names::CURRENCY_CONVERTER),
            (1, names::MIND_BEND, names::STAFF_OF_THE_STORYTELLER),
            (1, names::CRYSTAL_SPRAY, names::THIRST_FOR_DISCOVERY),
            (1, names::UNDERWORLD_BREACH, names::WINDS_OF_ABANDON),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The copies family: Phantasmal Image and Quicksilver Gargantuan (a permanent that enters as
    // a copy of a creature, with a rewrite of entering), Thespian's Stage (a land that becomes
    // a copy of another land) and Fork (a copy of a spell on the stack). Copies are
    // permanents whose characteristics come from another object's through layer 1.
    Family {
        name: "copies",
        swaps: &[
            (1, names::PHANTASMAL_IMAGE, names::REPRIEVE),
            (1, names::PHANTASMAL_IMAGE, names::OUST),
            (1, names::QUICKSILVER_GARGANTUAN, names::PORTABLE_HOLE),
            (1, names::THESPIANS_STAGE, names::TRINKET_MAGE),
            (1, names::FORK, names::NO_MORE_LIES),
        ],
    },
    // The stack and identity family: Animate Dead (an Aura that enters from a graveyard and
    // reanimates), Gemrazer (a creature that mutates onto another, making a merged permanent,
    // CR 729 and 730), Teferi's Protection (phases out every permanent its controller has,
    // CR 702.26) and Stifle (a counterspell for an ability on the stack, an object that is not
    // a spell). Swamps and Forests stand in for basics so Animate Dead and Gemrazer can be cast.
    // Its positions also keep a merged permanent or a phased-out permanent (`in_play`). The
    // control leaves a phased-out permanent as it is, and makes no step while a card of the
    // family is merged with a permanent, since it cannot undo a merge (`control`).
    Family {
        name: "identity",
        swaps: &[
            (1, names::ANIMATE_DEAD, names::REPRIEVE),
            (1, names::ANIMATE_DEAD, names::OUST),
            (1, names::GEMRAZER, names::PORTABLE_HOLE),
            (1, names::TEFERIS_PROTECTION, names::CURRENCY_CONVERTER),
            (1, names::STIFLE, names::NO_MORE_LIES),
            (2, names::SWAMP, names::PLAINS),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // The card-shape family: cards with more than one face or a copiable shape the engine
    // reads for every card. Fire // Ice (a split card with combined characteristics off the
    // stack), Wear // Tear (a fuse card), Bonecrusher Giant (an Adventure), Valakut Awakening
    // (a modal double-faced card) and Delver of Secrets (a transforming card). Mountains
    // stand in for Plains so the red halves can be cast.
    Family {
        name: "two-faced",
        swaps: &[
            (1, names::FIRE_ICE, names::REPRIEVE),
            (1, names::WEAR_TEAR, names::OUST),
            (1, names::BONECRUSHER_GIANT, names::PORTABLE_HOLE),
            (1, names::VALAKUT_AWAKENING, names::TRINKET_MAGE),
            (1, names::DELVER_OF_SECRETS, names::NO_MORE_LIES),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The level family: The Eldest Reborn (a Saga, with chapters), Wizard Class and Case of the
    // Crimson Pulse (permanents whose abilities appear as a level or solve condition is
    // reached) and Student of Warfare (a creature with level up). Mountains stand in for
    // Plains so the red cards can be cast.
    Family {
        name: "levels",
        swaps: &[
            (1, names::THE_ELDEST_REBORN, names::REPRIEVE),
            (1, names::WIZARD_CLASS, names::OUST),
            (1, names::CASE_OF_THE_CRIMSON_PULSE, names::PORTABLE_HOLE),
            (1, names::STUDENT_OF_WARFARE, names::NO_MORE_LIES),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The face-down family: Exalted Angel (morph) and Gathan Raiders (morph with a hellbent
    // bonus). Illusionary Mask is left out: an activation that spends mana on its X records
    // that mana, which only `Large` can hold, so its rollouts stall on capacity in `Small`
    // and their steps are not what the game costs.
    Family {
        name: "face-down",
        swaps: &[
            (1, names::EXALTED_ANGEL, names::REPRIEVE),
            (1, names::GATHAN_RAIDERS, names::OUST),
        ],
    },
    // The outside-the-game family: Burning Wish (a sideboard card to hand) and Lurrus of the
    // Dream-Den (a companion with a graveyard permission).
    Family {
        name: "outside",
        swaps: &[
            (1, names::BURNING_WISH, names::STAFF_OF_THE_STORYTELLER),
            (
                1,
                names::LURRUS_OF_THE_DREAM_DEN,
                names::THIRST_FOR_DISCOVERY,
            ),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The turn-structure family: Time Stop (ends the turn during resolution, exiling the
    // stack), Paradox Haze (an additional upkeep, CR 500.8), Relentless Assault (additional
    // combat and main phases, CR 500.8) and Time Vault (a turn skipped, then an extra
    // turn, CR 614.10 and 500.7). Each changes the turn plan the step order reads.
    Family {
        name: "turn-structure",
        swaps: &[
            (1, names::TIME_STOP, names::REPRIEVE),
            (1, names::PARADOX_HAZE, names::OUST),
            (1, names::RELENTLESS_ASSAULT, names::PORTABLE_HOLE),
            (1, names::TIME_VAULT, names::NO_MORE_LIES),
        ],
    },
    // The restart family: Karn Liberated, whose -14 restarts the game from the cards in it
    // (CR 727). Three copies, so a game reaches one. A rollout step with Karn in play is a
    // step before the restart; a step after it is in a game with no card of the family.
    Family {
        name: "restart",
        swaps: &[
            (1, names::KARN_LIBERATED, names::CURRENCY_CONVERTER),
            (1, names::KARN_LIBERATED, names::STAFF_OF_THE_STORYTELLER),
            (1, names::KARN_LIBERATED, names::TRINKET_MAGE),
        ],
    },
    // The cast-in-resolution family: Bloodbraid Elf (cascade, a cast made inside a resolution),
    // Knowledge Pool (a cast trigger that exiles the spell and offers another card) and
    // Panglacial Wurm (cast from the library during a search, which Trinket Mage and Sylvan
    // Scrying give it). Mountains, Forests and Islands stand in for Plains so the red and
    // green cards can be cast.
    Family {
        name: "cast-in-resolution",
        swaps: &[
            (1, names::BLOODBRAID_ELF, names::REPRIEVE),
            (1, names::KNOWLEDGE_POOL, names::OUST),
            (1, names::PANGLACIAL_WURM, names::PORTABLE_HOLE),
            (1, names::SYLVAN_SCRYING, names::NO_MORE_LIES),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // The combat-assignment family: Benalish Hero (banding), Palace Guard (blocks any number
    // of creatures), Fencing Ace (double strike) and Master of the Hunt ("bands with other"
    // Wolves). Combat damage is assigned by the player `combat::assigner` names, and a band or
    // a multiple block widens what each assignment can be. Forests stand in for Islands so
    // Master of the Hunt can be cast.
    Family {
        name: "combat-assignment",
        swaps: &[
            (1, names::BENALISH_HERO, names::CURRENCY_CONVERTER),
            (1, names::PALACE_GUARD, names::STAFF_OF_THE_STORYTELLER),
            (1, names::FENCING_ACE, names::THIRST_FOR_DISCOVERY),
            (1, names::MASTER_OF_THE_HUNT, names::WINDS_OF_ABANDON),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // The mana-changes family: High Tide (every Island's mana doubles until end of turn), Mana
    // Flare (every land's mana doubles, always), Wild Growth (an Aura that adds {G} to a land),
    // Mana Reflection (all mana multiplied) and Reflecting Pool (mana of the types the other
    // lands could make). Each makes a payment take the slow path of `sources::source`.
    // Mountains and Forests stand in for Plains so Mana Flare, Wild Growth and Mana
    // Reflection can be cast, and a Pool stands in for a Plains.
    Family {
        name: "mana-changes",
        swaps: &[
            (1, names::HIGH_TIDE, names::REPRIEVE),
            (1, names::HIGH_TIDE, names::OUST),
            (1, names::MANA_FLARE, names::PORTABLE_HOLE),
            (1, names::WILD_GROWTH, names::NO_MORE_LIES),
            (1, names::MANA_REFLECTION, names::CURRENCY_CONVERTER),
            (1, names::REFLECTING_POOL, names::PLAINS),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::FOREST, names::PLAINS),
        ],
    },
];

/// The family called `name`.
pub fn family(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.name == name)
}

/// Positions a family's corpus keeps, at most.
pub const POSITIONS: usize = 12;

/// Games a family's corpus is cut from, at most, if fewer positions turn up.
pub const MAX_GAMES: u64 = 48;

/// Positions one game gives, at most: the first decision with a card of the family in play,
/// often the turn it arrives, then the first decision of every [`EVERY`]th turn after while
/// one is.
pub const PER_GAME: usize = 3;

/// Turns between the positions one game gives.
pub const EVERY: u16 = 3;

/// Rollouts per position, each from a copy reseeded so they diverge.
pub const ROLLOUTS: u64 = 2;

impl Family {
    /// [`WU_CONTROL`] with the family's cards swapped in.
    pub fn deck(&self) -> Vec<(u8, &'static str)> {
        let mut deck: Vec<(u8, &'static str)> = WU_CONTROL.to_vec();
        for &(count, card, replaced) in self.swaps {
            let out = deck
                .iter_mut()
                .find(|(_, name)| *name == replaced)
                .unwrap_or_else(|| panic!("{replaced} is not in the WU deck"));
            out.0 = out
                .0
                .checked_sub(count)
                .unwrap_or_else(|| panic!("the WU deck has too few {replaced}"));
            match deck.iter_mut().find(|(_, name)| *name == card) {
                Some(entry) => entry.0 += count,
                None => deck.push((count, card)),
            }
        }
        deck.retain(|&(count, _)| count > 0);
        deck
    }

    /// The family's distinct cards.
    pub fn cards(&self) -> Vec<&'static CardDef> {
        let mut defs: Vec<&'static CardDef> = Vec::new();
        for &(_, card, _) in self.swaps {
            let def = CARDS.get(card).unwrap_or_else(|| panic!("no card {card}"));
            if !defs.iter().any(|d| std::ptr::eq(*d, def)) {
                defs.push(def);
            }
        }
        defs
    }
}

/// `def` with every static and triggered ability and every keyword taken off each face: a card
/// of the same name, cost, types and size that does nothing while it is a permanent. Its spell,
/// activated and mana abilities stay, so a spell of it resolves as one of `def` would, and an
/// activation of it is the same choice in a save's terms (an activated ability is named by its
/// place among those, `beryl_session::save`). Leaked: a game table holds `'static` cards.
pub fn stand_in(def: &'static CardDef) -> &'static CardDef {
    let faces: Vec<Face> = def
        .faces
        .iter()
        .map(|face| {
            let kept = |a: &&Ability| {
                !matches!(
                    a.kind(),
                    AbilityKind::Static
                        | AbilityKind::Replacement
                        | AbilityKind::Triggered
                        | AbilityKind::ManaChange
                )
            };
            // A casting option (overload, mutate) names the face's ability it adds by index,
            // and dropping abilities moves that index: count the kept ones before it.
            let moved = |ability: AbilityIx| {
                let before = face.abilities[..ability.index()]
                    .iter()
                    .filter(kept)
                    .count();
                AbilityIx::new(u8::try_from(before).expect("a face has few abilities"))
            };
            let casting: Vec<CastingOption> = face
                .casting
                .iter()
                .map(|&option| match option {
                    CastingOption::Overload { cost, ability } => CastingOption::Overload {
                        cost,
                        ability: moved(ability),
                    },
                    CastingOption::Mutate { cost, ability } => CastingOption::Mutate {
                        cost,
                        ability: moved(ability),
                    },
                    other => other,
                })
                .collect();
            let abilities: Vec<_> = face.abilities.iter().filter(kept).copied().collect();
            Face {
                keywords: Keywords::NONE,
                abilities: abilities.leak(),
                casting: casting.leak(),
                ..*face
            }
        })
        .collect();
    Box::leak(Box::new(CardDef {
        name: def.name,
        shape: def.shape,
        faces: faces.leak(),
        tokens: def.tokens,
    }))
}

/// A family in one game table: each of its cards' game index beside its stand-in's.
#[derive(Clone, Debug)]
pub struct InTable {
    pub pairs: Vec<(CardIx, CardIx)>,
    /// Whether merged and phased-out permanents make a position (the identity family).
    pub identity: bool,
}

impl InTable {
    /// The family's deck, both seats, in a table that also holds the stand-ins.
    pub fn table(family: &Family) -> (GameTable, InTable) {
        let deck = family.deck();
        let cards = family.cards();
        let stand_ins: Vec<&'static CardDef> = cards.iter().map(|&def| stand_in(def)).collect();
        let t = GameTable::with_extra(Format::CONSTRUCTED, &CARDS, [&deck, &deck], &stand_ins)
            .expect("the family's deck makes a table");
        let pairs = cards
            .iter()
            .zip(&stand_ins)
            .map(|(&card, &stand_in)| {
                (
                    t.index_of(card).expect("the card is in its deck"),
                    t.index_of(stand_in).expect("the stand-in is an extra"),
                )
            })
            .collect();
        (
            t,
            InTable {
                pairs,
                identity: family.name == "identity",
            },
        )
    }

    fn stand_in_of(&self, card: CardIx) -> Option<CardIx> {
        self.pairs
            .iter()
            .find(|&&(of, _)| of == card)
            .map(|&(_, stand_in)| stand_in)
    }

    /// The permanents and spells in `s` that are cards of the family, each with its stand-in.
    fn objects(&self, s: &State) -> Vec<(beryl_engine::Slot, CardIx)> {
        let mut found = Vec::new();
        let mut look = |slot| {
            // A permanent or a spell always has an owner.
            let Some(owner) = s.object(slot).owner() else {
                return;
            };
            if let Some(stand_in) = Observation::new(s, owner)
                .card(slot)
                .and_then(|card| self.stand_in_of(card))
            {
                found.push((slot, stand_in));
            }
        };
        for (slot, _) in s.permanents_with_derived() {
            look(slot);
        }
        for entry in s.stack() {
            if let Some(spell) = entry.spell()
                && s.object(spell.slot).zone() == Zone::Stack
            {
                look(spell.slot);
            }
        }
        found
    }

    /// Whether a card of the family is in play in `s`: a permanent, a spell, or the source of
    /// an effect in force. For the identity family a merged permanent (one with cards under it)
    /// or a phased-out permanent counts too: they are what its cards make.
    pub fn in_play(&self, s: &State) -> bool {
        !self.objects(s).is_empty()
            || (self.identity
                && (!s.phased_out().is_empty()
                    || s.permanents_with_derived()
                        .any(|(slot, _)| s.pile(slot).next().is_some())))
            || s.effects()
                .iter()
                .any(|e| self.stand_in_of(e.source).is_some())
    }
}

/// The control's table: `t` with the capabilities it would have if the cards of `family`,
/// their stand-ins and every token or emblem that only they make were in no deck. A stand-in
/// counts as out because it keeps its card's spell and activated abilities (Time Stop's
/// stand-in still ends the turn), so leaving it in would keep the capability the family is
/// measured for.
pub fn control_table(t: &GameTable, family: &InTable) -> GameTable {
    let mut without: Vec<CardIx> = family.pairs.iter().flat_map(|&(c, s)| [c, s]).collect();
    let made_by = |cards: &mut dyn Iterator<Item = CardIx>| {
        let mut made = Vec::new();
        for card in cards {
            t.def(card)
                .creates(&mut |def| made.extend(t.index_of::<CardIx>(def)));
        }
        made
    };
    let only_theirs = made_by(&mut without.iter().copied());
    let others = made_by(&mut t.indices::<CardIx>().filter(|c| !without.contains(c)));
    without.extend(only_theirs.into_iter().filter(|c| !others.contains(c)));
    t.without_capabilities_of(&without)
}

/// The control state: `s` with the family taken out, its layer results current under the
/// control's table `tc` ([`control_table`]). Each permanent and spell of the family becomes its
/// stand-in, every effect a card of the family created ends, and every tracker and count that
/// no card of `tc` reads is forgotten. Nothing else changes. `None` if the recompute had no
/// room.
///
/// The swaps are recomputed under the present table `t` first: a list the layers keep only in
/// a game with the capability, such as the effects that reach other zones, is rebuilt there
/// without the family's, and a recompute under `tc` would leave it as it was.
pub fn control(s: &State, t: &GameTable, tc: &GameTable, family: &InTable) -> Option<State> {
    // A question about which of several legendary permanents to keep is asked of a state with
    // such a group, which the control has no longer if a copy by the family was in it.
    if matches!(s.pending(), beryl_engine::state::Pending::LegendRule { .. })
        && s.effects()
            .iter()
            .any(|e| family.stand_in_of(e.source).is_some())
    {
        return None;
    }
    // A merged permanent (CR 731.2) is held together by a copy effect whose source is the card
    // that merged with it, such as Gemrazer cast for mutate. Its other cards wait in the merged
    // zone, each with a `Memo::PartOf` naming it. Ending that effect, as `end_effects_from`
    // below does, clears the permanent's `Flag::Copy` but leaves those memos, and the kernel
    // moves a leaving permanent's other cards with it only while that flag is set. Once the
    // permanent left the battlefield, its cards would stay in the merged zone as part of a
    // permanent that has gone. The control cannot undo a merge, so such a state has none.
    if s.effects().iter().any(|e| {
        family.stand_in_of(e.source).is_some()
            && matches!(e.payload, Payload::Copy(_))
            && matches!(e.affected, Affects::Object { slot, .. } if s.pile(slot).next().is_some())
    }) {
        return None;
    }
    let mut c = *s;
    let mut board = c.board();
    for &(card, _) in &family.pairs {
        board.end_effects_from(card);
    }
    // After the effects end: a permanent that was a copy by a card of the family is that card
    // again, and is swapped like any other.
    rederive(&mut c, t).ok()?;
    let objects = family.objects(&c);
    let mut board = c.board();
    for (slot, stand_in) in objects {
        board.set_card(slot, stand_in);
    }
    rederive(&mut c, t).ok()?;
    c.board().forget_unread_trackers(tc);
    rederive(&mut c, tc).ok()?;
    Some(c)
}

/// One game's positions: plays greedy agents with `family`'s deck under smart stops and keeps
/// the state at the first decision with a card of the family in play, then at the first
/// decision of every [`EVERY`]th turn after while one is, [`PER_GAME`] at most.
fn cut(t: &GameTable, family: &InTable, seed: u64, out: &mut Vec<State>) {
    let mut s = State::new(t, seed, Profile::SMART).expect("decks that fit Small");
    let mut x = Scratch::new();
    let mut agents = [GreedyAgent::new(t), GreedyAgent::new(t)];
    let mut asked = [AgentDecision(0); 2];
    let (mut kept, mut next_turn) = (0, 0);
    while kept < PER_GAME {
        let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) else {
            return;
        };
        if s.turn().number() >= next_turn && family.in_play(&s) {
            out.push(s);
            kept += 1;
            next_turn = s.turn().number() + EVERY;
        }
        let i = d.decider.index();
        let c = agents[i].choose(observe(&s, t, &mut x, d.decider), &d, asked[i].take());
        apply(&mut s, t, &mut x, &mut Replay, c);
    }
}

/// A family's table, positions and rollout starts, built before measuring.
pub struct FamilyWorkload {
    pub family: &'static Family,
    pub table: GameTable,
    /// The table the control states run on ([`control_table`]).
    pub control_table: GameTable,
    pub in_table: InTable,
    pub policy: RolloutPolicy,
    pub positions: Vec<State>,
    pub starts: Vec<State>,
}

impl FamilyWorkload {
    /// Plays the family's seeded games, cuts its positions and reseeds its starts.
    /// Deterministic: `family_corpora_are_deterministic_and_full` checks it.
    pub fn new(name: &str) -> FamilyWorkload {
        let family = family(name).unwrap_or_else(|| panic!("no family {name}"));
        let (table, in_table) = InTable::table(family);
        let mut positions = Vec::new();
        for game in 0..MAX_GAMES {
            if positions.len() >= POSITIONS {
                break;
            }
            cut(&table, &in_table, SEED ^ (game << 1), &mut positions);
        }
        positions.truncate(POSITIONS);
        let mut starts = Vec::new();
        for (i, position) in positions.iter().enumerate() {
            for r in 0..ROLLOUTS {
                let mut s = *position;
                s.reseed(SEED ^ ((i as u64) << 8 | r));
                s.set_profile(Profile {
                    stops: Stops::Smart,
                    breakpoint: None,
                    full_control: None,
                    asks_targets: None,
                    taps_mana: None,
                    ..s.profile()
                });
                starts.push(s);
            }
        }
        let policy = RolloutPolicy::new(&table);
        let control_table = control_table(&table, &in_table);
        FamilyWorkload {
            family,
            table,
            control_table,
            in_table,
            policy,
            positions,
            starts,
        }
    }
}

/// What the paired rollouts did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pairing {
    /// Steps counted on both sides.
    pub paired: u64,
    /// Steps left out of both: the control offered no candidate that does what the
    /// rollout's choice did, or its recompute had no room.
    pub skipped: u64,
    /// Rollouts that ended in `Stalled(Capacity)`: a fixed-capacity list filled, which a game
    /// in the `Large` layout would have gone on past. Their steps are in the sums, but a
    /// state of `Small` that cannot go on is not what a `Large` one costs.
    pub capacity_stalls: u64,
    /// `layer_recomputes` the present side's steps made, from the rollout's own counts.
    pub layer_recomputes: u64,
    /// `state_copies` the present side's steps made: the engine's whole-state copies for
    /// transactional replay, so the advances that ran as transactions.
    pub transactions: u64,
    /// `layer_recomputes` the control side's paired steps made, so a gap between the sides
    /// can be put down to the layers or to something else.
    pub control_layer_recomputes: u64,
    /// `state_copies` the control side made, building its states and stepping them.
    pub control_transactions: u64,
}

/// One transition of the rollout, the one the present side counts: `c` applied to `s`, then
/// the game advanced to its next decision. Out of line, so Callgrind counts from its entry
/// (`benches/family_counts.rs`); the constant keeps the linker from folding it into
/// [`control_step`], which has the same body.
#[inline(never)]
pub fn present_step(
    s: &mut State,
    t: &GameTable,
    x: &mut Scratch,
    a: &mut Inline<'_>,
    d: &Decision,
    c: Choice,
) -> Step {
    black_box(0x5052_4553);
    apply_decided(s, t, x, a, d, c);
    next(s, t, x, a)
}

/// [`present_step`] on the control state: the transition the control side counts.
#[inline(never)]
pub fn control_step(
    s: &mut State,
    t: &GameTable,
    x: &mut Scratch,
    a: &mut Inline<'_>,
    d: &Decision,
    c: Choice,
) -> Step {
    black_box(0x434F_4E54);
    apply_decided(s, t, x, a, d, c);
    next(s, t, x, a)
}

/// The control's step for the rollout's choice `c` of `d` in `s`, if the control `sc` offers a
/// candidate that does the same; none, and nothing counted, otherwise. `a` answers on the
/// control's table.
fn pair(
    w: &FamilyWorkload,
    s: &State,
    d: &Decision,
    c: Choice,
    sc: &mut State,
    xc: &mut Scratch,
    a: &mut Inline<'_>,
) -> bool {
    let tc = &w.control_table;
    let Step::Decide(dc) = next(sc, tc, xc, a) else {
        return false;
    };
    let Some(cc) = Chosen::new(&w.table, s, d, c).find(tc, sc, &dc) else {
        return false;
    };
    black_box(control_step(sc, tc, xc, a, &dc, cc));
    true
}

/// Rolls each start out under the rollout policy, pairing every step with the control's.
pub fn roll_paired(w: &FamilyWorkload) -> Pairing {
    let t = &w.table;
    let mut a = Inline {
        policy: &w.policy,
        t,
    };
    let mut ac = Inline {
        policy: &w.policy,
        t: &w.control_table,
    };
    // The control side is checked in a debug build ([`Scratch::new`]): its states run on a
    // table with fewer capabilities than the game they were cut from, and a step that reaches
    // a path the table switched off would be counted wrong. A release build checks neither.
    let mut xc = Scratch::new();
    let mut x = Scratch::unchecked();
    let mut pairing = Pairing::default();
    for start in &w.starts {
        let mut s = *start;
        let mut step = next(&mut s, t, &mut x, &mut a);
        let mut before = x.counts.layer_recomputes;
        let mut copies = x.counts.state_copies;
        while let Step::Decide(d) = step {
            let c = w.policy.choose(t, Observation::new(&s, d.decider), &d);
            let paired = control(&s, t, &w.control_table, &w.in_table)
                .is_some_and(|mut sc| pair(w, &s, &d, c, &mut sc, &mut xc, &mut ac));
            if paired {
                pairing.paired += 1;
                step = present_step(&mut s, t, &mut x, &mut a, &d, c);
            } else {
                pairing.skipped += 1;
                step = next_unpaired(&mut s, t, &mut x, &mut a, &d, c);
            }
            pairing.layer_recomputes += x.counts.layer_recomputes - before;
            before = x.counts.layer_recomputes;
            pairing.transactions += x.counts.state_copies - copies;
            copies = x.counts.state_copies;
        }
        if matches!(step, Step::Over(Outcome::Stalled(StallReason::Capacity))) {
            pairing.capacity_stalls += 1;
        }
    }
    pairing.control_layer_recomputes = xc.counts.layer_recomputes;
    pairing.control_transactions = xc.counts.state_copies;
    pairing
}

/// The rollout's transition on a step left out of both sums: [`present_step`]'s work under
/// another name, so neither side counts it.
fn next_unpaired(
    s: &mut State,
    t: &GameTable,
    x: &mut Scratch,
    a: &mut Inline<'_>,
    d: &Decision,
    c: Choice,
) -> Step {
    apply_decided(s, t, x, a, d, c);
    next(s, t, x, a)
}

#[cfg(test)]
mod tests;
