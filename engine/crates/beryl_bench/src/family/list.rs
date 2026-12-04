//! Deck swaps used by the present-cost families.

use super::Family;
use beryl_cards::names;

pub const FAMILIES: &[Family] = &[
    Family {
        name: "exile-casts",
        board_groups: &[],
        swaps: &[
            (1, names::RAGAVAN_NIMBLE_PILFERER, names::JACE_VRYNS_PRODIGY),
            (1, names::QUANTUM_RIDDLER, names::BEZA_THE_BOUNDING_SPRING),
            (1, names::BRAZEN_BORROWER, names::TRINKET_MAGE),
            (1, names::SOWING_MYCOSPAWN, names::ABHORRENT_OCULUS),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // Evoke creatures and Troll exercise their triggered and combat abilities; Daze is a
    // counterspell with an alternative cost. Mountains and Swamps pay creature mana costs.
    Family {
        name: "evoke",
        board_groups: &[&[names::FURY, names::GRIEF, names::SOLITUDE]],
        swaps: &[
            (1, names::FURY, names::BEZA_THE_BOUNDING_SPRING),
            (1, names::GRIEF, names::ABHORRENT_OCULUS),
            (1, names::SOLITUDE, names::TRINKET_MAGE),
            (1, names::TROLL_OF_KHAZAD_DUM, names::JACE_VRYNS_PRODIGY),
            (1, names::DAZE, names::COUNTERSPELL),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::SWAMP, names::ISLAND),
        ],
    },
    // Swamps and Forests let the deck cast and escape the graveyard creatures.
    Family {
        name: "graveyard-picks",
        board_groups: &[],
        swaps: &[
            (1, names::REANIMATE, names::REPRIEVE),
            (1, names::ENTOMB, names::OUST),
            (1, names::DEATHRITE_SHAMAN, names::PORTABLE_HOLE),
            (1, names::PSYCHIC_FROG, names::NO_MORE_LIES),
            (
                1,
                names::URO_TITAN_OF_NATURES_WRATH,
                names::CURRENCY_CONVERTER,
            ),
            (1, names::ANIMATE_DEAD, names::FRACTURED_IDENTITY),
            (3, names::SWAMP, names::PLAINS),
            (3, names::FOREST, names::ISLAND),
        ],
    },
    Family {
        name: "hand-attack",
        board_groups: &[],
        swaps: &[
            (1, names::THOUGHTSEIZE, names::COUNTERSPELL),
            (1, names::THOUGHTSEIZE, names::NO_MORE_LIES),
            (1, names::MIND_TWIST, names::REPRIEVE),
            (1, names::MIND_TWIST, names::OUST),
            (1, names::MEGRIM, names::FRACTURED_IDENTITY),
            (1, names::ELITE_SPELLBINDER, names::STOCK_UP),
            (4, names::SWAMP, names::ISLAND),
        ],
    },
    Family {
        name: "mana-choices",
        board_groups: &[],
        swaps: &[
            (1, names::CHROME_MOX, names::MANA_CRYPT),
            (1, names::CHROME_MOX, names::CURRENCY_CONVERTER),
            (1, names::CHROMATIC_STAR, names::PORTABLE_HOLE),
            (1, names::CHROMATIC_STAR, names::STAFF_OF_THE_STORYTELLER),
            (1, names::DARK_RITUAL, names::COUNTERSPELL),
            (1, names::MANAMORPHOSE, names::REPRIEVE),
            (1, names::LIONS_EYE_DIAMOND, names::NO_MORE_LIES),
            (2, names::SWAMP, names::ISLAND),
            (2, names::FOREST, names::PLAINS),
        ],
    },
    // Swamps let the deck cast the black library searches.
    Family {
        name: "library-moves",
        board_groups: &[],
        swaps: &[
            (1, names::PONDER, names::STOCK_UP),
            (1, names::VAMPIRIC_TUTOR, names::COUNTERSPELL),
            (1, names::MISHRAS_BAUBLE, names::CURRENCY_CONVERTER),
            (1, names::POLLUTED_DELTA, names::SEACHROME_COAST),
            (2, names::SWAMP, names::PLAINS),
        ],
    },
    // Mountains let Channeler cast alongside the surveil lands.
    Family {
        name: "surveil",
        board_groups: &[],
        swaps: &[
            (1, names::UNDERCITY_SEWERS, names::SEACHROME_COAST),
            (1, names::HEDGE_MAZE, names::FLOODFARM_VERGE),
            (1, names::DRAGONS_RAGE_CHANNELER, names::TRINKET_MAGE),
            (1, names::DRAGONS_RAGE_CHANNELER, names::SNAPCASTER_MAGE),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // Multiple artifacts give the Ironworks sacrifices and the Signet a mana source.
    Family {
        name: "priced-mana",
        board_groups: &[
            &[names::KRARK_CLAN_IRONWORKS],
            &[names::AZORIUS_SIGNET],
            &[
                names::MYR_RETRIEVER,
                names::GOLD_MYR,
                names::CURRENCY_CONVERTER,
                names::STAFF_OF_THE_STORYTELLER,
                names::PORTABLE_HOLE,
            ],
        ],
        swaps: &[
            (1, names::KRARK_CLAN_IRONWORKS, names::COUNTERSPELL),
            (1, names::KRARK_CLAN_IRONWORKS, names::NO_MORE_LIES),
            (1, names::KRARK_CLAN_IRONWORKS, names::FRACTURED_IDENTITY),
            (1, names::AZORIUS_SIGNET, names::REPRIEVE),
            (1, names::AZORIUS_SIGNET, names::OUST),
            (1, names::AZORIUS_SIGNET, names::DAMN),
            (1, names::MYR_RETRIEVER, names::STOCK_UP),
            (1, names::MYR_RETRIEVER, names::THIRST_FOR_DISCOVERY),
            (1, names::GOLD_MYR, names::WINDS_OF_ABANDON),
        ],
    },
    // Forests and Mountains let the deck cast the green and red creatures.
    Family {
        name: "swarm",
        board_groups: &[],
        swaps: &[
            (1, names::SCUTE_SWARM, names::JACE_VRYNS_PRODIGY),
            (1, names::SCUTE_SWARM, names::TRINKET_MAGE),
            (1, names::SCUTE_SWARM, names::ABHORRENT_OCULUS),
            (1, names::SCUTE_SWARM, names::BEZA_THE_BOUNDING_SPRING),
            (1, names::MONASTERY_MENTOR, names::SUBTLETY),
            (1, names::MONASTERY_MENTOR, names::JACE_WIELDER_OF_MYSTERIES),
            (1, names::YOUNG_PYROMANCER, names::TEFERI_HERO_OF_DOMINARIA),
            (1, names::YOUNG_PYROMANCER, names::STAFF_OF_THE_STORYTELLER),
            (2, names::FOREST, names::ISLAND),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The Cauldron and Ooze lend abilities from creatures in exile and graveyards.
    Family {
        name: "lent-abilities",
        board_groups: &[],
        swaps: &[
            (1, names::AGATHAS_SOUL_CAULDRON, names::CURRENCY_CONVERTER),
            (
                1,
                names::AGATHAS_SOUL_CAULDRON,
                names::STAFF_OF_THE_STORYTELLER,
            ),
            (1, names::AGATHAS_SOUL_CAULDRON, names::PORTABLE_HOLE),
            (1, names::AGATHAS_SOUL_CAULDRON, names::FRACTURED_IDENTITY),
            (1, names::NECROTIC_OOZE, names::REPRIEVE),
            (1, names::NECROTIC_OOZE, names::OUST),
            (1, names::NECROTIC_OOZE, names::COUNTERSPELL),
            (1, names::NECROTIC_OOZE, names::NO_MORE_LIES),
            (1, names::DRUDGE_SKELETONS, names::THIRST_FOR_DISCOVERY),
            (1, names::DRUDGE_SKELETONS, names::STOCK_UP),
            (1, names::DRUDGE_SKELETONS, names::DAMN),
            (1, names::DRUDGE_SKELETONS, names::WINDS_OF_ABANDON),
            (1, names::GOLD_MYR, names::JACE_WIELDER_OF_MYSTERIES),
            (1, names::GOLD_MYR, names::TEFERI_HERO_OF_DOMINARIA),
            (1, names::MOTHER_OF_RUNES, names::JACE_THE_MIND_SCULPTOR),
            (1, names::STUDENT_OF_WARFARE, names::TEFERI_TIME_RAVELER),
            (6, names::SWAMP, names::ISLAND),
        ],
    },
    // Green sources let the replacement effects and Hydra be cast; Mentor makes tokens on spells.
    Family {
        name: "doubling",
        board_groups: &[
            &[names::DOUBLING_SEASON, names::HARDENED_SCALES],
            &[names::KALONIAN_HYDRA, names::MONASTERY_MENTOR],
        ],
        swaps: &[
            (1, names::DOUBLING_SEASON, names::COUNTERSPELL),
            (1, names::PARALLEL_LIVES, names::REPRIEVE),
            (1, names::HARDENED_SCALES, names::OUST),
            (1, names::KALONIAN_HYDRA, names::FRACTURED_IDENTITY),
            (1, names::MONASTERY_MENTOR, names::STOCK_UP),
            (1, names::MONASTERY_MENTOR, names::THIRST_FOR_DISCOVERY),
            (1, names::MONASTERY_MENTOR, names::WINDS_OF_ABANDON),
            (1, names::HARDENED_SCALES, names::PORTABLE_HOLE),
            (1, names::HARDENED_SCALES, names::NO_MORE_LIES),
            (1, names::DOUBLING_SEASON, names::DAMN),
            (1, names::DOUBLING_SEASON, names::CURRENCY_CONVERTER),
            (5, names::FOREST, names::ISLAND),
        ],
    },
    // Slivers grant abilities to each other. Forests and Swamps let the deck cast them.
    Family {
        name: "grants",
        board_groups: &[],
        swaps: &[
            (1, names::GEMHIDE_SLIVER, names::COUNTERSPELL),
            (1, names::GEMHIDE_SLIVER, names::NO_MORE_LIES),
            (1, names::GEMHIDE_SLIVER, names::THIRST_FOR_DISCOVERY),
            (1, names::MUSCLE_SLIVER, names::STOCK_UP),
            (1, names::MUSCLE_SLIVER, names::DAMN),
            (1, names::MUSCLE_SLIVER, names::FRACTURED_IDENTITY),
            (1, names::NECROTIC_SLIVER, names::REPRIEVE),
            (1, names::HARMONIC_SLIVER, names::OUST),
            (1, names::HIBERNATION_SLIVER, names::PORTABLE_HOLE),
            (1, names::ACIDIC_SLIVER, names::WINDS_OF_ABANDON),
            (4, names::FOREST, names::ISLAND),
            (2, names::SWAMP, names::PLAINS),
        ],
    },
    // Cheap creatures give convoke spells bodies to tap. Forests and Mountains let the
    // green and red spells be cast alongside the white and blue cards in the deck.
    Family {
        name: "convoke",
        board_groups: &[],
        swaps: &[
            (1, names::CHORD_OF_CALLING, names::COUNTERSPELL),
            (1, names::STOKE_THE_FLAMES, names::REPRIEVE),
            (1, names::VENERATED_LOXODON, names::FRACTURED_IDENTITY),
            (1, names::MONASTERY_SWIFTSPEAR, names::STOCK_UP),
            (1, names::GOLD_MYR, names::CURRENCY_CONVERTER),
            (1, names::THALIA_GUARDIAN_OF_THRABEN, names::OUST),
            (1, names::MONASTERY_SWIFTSPEAR, names::PORTABLE_HOLE),
            (1, names::WILD_NACATL, names::DAMN),
            (1, names::WILD_NACATL, names::WINDS_OF_ABANDON),
            (2, names::FOREST, names::ISLAND),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // The control of the method: Tundra has no static or triggered ability, so its stand-in
    // is the same card under another index and the family must measure 1.00.
    Family {
        name: "blank",
        board_groups: &[],
        swaps: &[(1, names::TUNDRA, names::PLAINS)],
    },
    // The two cards whose static abilities the layers apply: an Aura that changes the
    // enchanted permanent's types and grants it crew, and an Equipment that gives +1/+1.
    Family {
        name: "attachments",
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
        swaps: &[
            (1, names::EXALTED_ANGEL, names::REPRIEVE),
            (1, names::GATHAN_RAIDERS, names::OUST),
        ],
    },
    // The outside-the-game family: Burning Wish (a sideboard card to hand) and Lurrus of the
    // Dream-Den (a companion with a graveyard permission).
    Family {
        name: "outside",
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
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
        board_groups: &[],
        swaps: &[
            (1, names::BENALISH_HERO, names::CURRENCY_CONVERTER),
            (1, names::PALACE_GUARD, names::STAFF_OF_THE_STORYTELLER),
            (1, names::FENCING_ACE, names::THIRST_FOR_DISCOVERY),
            (1, names::MASTER_OF_THE_HUNT, names::WINDS_OF_ABANDON),
            (2, names::FOREST, names::ISLAND),
        ],
    },
    // Cheap creatures give Lure and Silent Arbiter combat declarations to constrain.
    // Forests provide the green mana needed to cast Lure and Taunting Elf.
    Family {
        name: "combat-requirements",
        board_groups: &[],
        swaps: &[
            (1, names::LURE, names::CURRENCY_CONVERTER),
            (1, names::LURE, names::REPRIEVE),
            (1, names::SILENT_ARBITER, names::STAFF_OF_THE_STORYTELLER),
            (1, names::SILENT_ARBITER, names::FRACTURED_IDENTITY),
            (1, names::PROPAGANDA, names::THIRST_FOR_DISCOVERY),
            (1, names::TAUNTING_ELF, names::WINDS_OF_ABANDON),
            (1, names::TAUNTING_ELF, names::DAMN),
            (1, names::TAUNTING_ELF, names::PORTABLE_HOLE),
            (1, names::PALACE_GUARD, names::STOCK_UP),
            (1, names::PALACE_GUARD, names::NO_MORE_LIES),
            (1, names::PALACE_GUARD, names::COUNTERSPELL),
            (1, names::GOLD_MYR, names::OUST),
            (1, names::GOLD_MYR, names::TEFERI_TIME_RAVELER),
            (1, names::GOLD_MYR, names::JACE_WIELDER_OF_MYSTERIES),
            (4, names::FOREST, names::ISLAND),
        ],
    },
    // High Tide and Mana Flare change mana production during payment; the other cards
    // exercise an Aura, a multiplier, and a land that reads other lands' mana types.
    Family {
        name: "mana-changes",
        board_groups: &[],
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
    // Atraxa, Malevolent Rumble, and Stock Up reveal cards from the library; Forests and Swamps
    // let the deck cast Atraxa and Malevolent Rumble.
    Family {
        name: "reveals",
        board_groups: &[],
        swaps: &[
            (1, names::ATRAXA_GRAND_UNIFIER, names::WINDS_OF_ABANDON),
            (1, names::ATRAXA_GRAND_UNIFIER, names::FRACTURED_IDENTITY),
            (1, names::MALEVOLENT_RUMBLE, names::PORTABLE_HOLE),
            (1, names::MALEVOLENT_RUMBLE, names::CURRENCY_CONVERTER),
            (1, names::STOCK_UP, names::THIRST_FOR_DISCOVERY),
            (2, names::FOREST, names::PLAINS),
            (2, names::SWAMP, names::ISLAND),
        ],
    },
    // Mystic Confluence and Sheoldred's Edict are modal spells; Swamps let the deck cast
    // Sheoldred's Edict.
    Family {
        name: "modes",
        board_groups: &[],
        swaps: &[
            (1, names::MYSTIC_CONFLUENCE, names::REPRIEVE),
            (1, names::MYSTIC_CONFLUENCE, names::OUST),
            (1, names::SHEOLDREDS_EDICT, names::PORTABLE_HOLE),
            (1, names::SHEOLDREDS_EDICT, names::CURRENCY_CONVERTER),
            (3, names::SWAMP, names::PLAINS),
        ],
    },
    // The One Ring, Guide of Souls and Teferi's Protection exercise player-level states
    // (protection from everything, energy counters and phasing out) with WU Control's own
    // Plains and Islands.
    Family {
        name: "player-states",
        board_groups: &[],
        swaps: &[
            (1, names::THE_ONE_RING, names::CURRENCY_CONVERTER),
            (1, names::THE_ONE_RING, names::STAFF_OF_THE_STORYTELLER),
            (1, names::GUIDE_OF_SOULS, names::REPRIEVE),
            (1, names::TEFERIS_PROTECTION, names::FRACTURED_IDENTITY),
        ],
    },
    // Orcish Bowmasters and Notion Thief exercise draw triggers, draw replacements and amass.
    // Swamps stand in for Plains so the black spells can be cast.
    Family {
        name: "amass",
        board_groups: &[],
        swaps: &[
            (1, names::ORCISH_BOWMASTERS, names::REPRIEVE),
            (1, names::ORCISH_BOWMASTERS, names::OUST),
            (1, names::ORCISH_BOWMASTERS, names::PORTABLE_HOLE),
            (1, names::NOTION_THIEF, names::FRACTURED_IDENTITY),
            (1, names::NOTION_THIEF, names::WINDS_OF_ABANDON),
            (3, names::SWAMP, names::PLAINS),
        ],
    },
    // Sagas, Classes and Impending: Fable of the Mirror-Breaker, Stormchaser's Talent and
    // Overlord of the Balemurk. Mountains and Swamps stand in for Plains and Islands so the
    // red and black cards can be cast.
    Family {
        name: "sagas-and-classes",
        board_groups: &[],
        swaps: &[
            (1, names::FABLE_OF_THE_MIRROR_BREAKER, names::REPRIEVE),
            (
                1,
                names::FABLE_OF_THE_MIRROR_BREAKER,
                names::CURRENCY_CONVERTER,
            ),
            (1, names::STORMCHASERS_TALENT, names::OUST),
            (
                1,
                names::STORMCHASERS_TALENT,
                names::STAFF_OF_THE_STORYTELLER,
            ),
            (1, names::OVERLORD_OF_THE_BALEMURK, names::PORTABLE_HOLE),
            (
                1,
                names::OVERLORD_OF_THE_BALEMURK,
                names::THIRST_FOR_DISCOVERY,
            ),
            (2, names::MOUNTAIN, names::PLAINS),
            (2, names::SWAMP, names::ISLAND),
        ],
    },
    // Equipment and Vehicles: Lightning Greaves, Skullclamp and Smuggler's Copter.
    Family {
        name: "equipment-and-vehicles",
        board_groups: &[],
        swaps: &[
            (1, names::LIGHTNING_GREAVES, names::REPRIEVE),
            (1, names::LIGHTNING_GREAVES, names::CURRENCY_CONVERTER),
            (1, names::SKULLCLAMP, names::OUST),
            (1, names::SKULLCLAMP, names::STAFF_OF_THE_STORYTELLER),
            (1, names::SMUGGLERS_COPTER, names::PORTABLE_HOLE),
            (1, names::SMUGGLERS_COPTER, names::THIRST_FOR_DISCOVERY),
        ],
    },
    // Colorless mana and spells: Eldrazi Temple, Ugin's Labyrinth, Ugin, Eye of the Storms,
    // Glaring Fleshraker, Kozilek's Command and The One Ring.
    Family {
        name: "colorless",
        board_groups: &[],
        swaps: &[
            (1, names::ELDRAZI_TEMPLE, names::PLAINS),
            (1, names::UGINS_LABYRINTH, names::ISLAND),
            (1, names::GLARING_FLESHRAKER, names::REPRIEVE),
            (1, names::UGIN_EYE_OF_THE_STORMS, names::CURRENCY_CONVERTER),
            (1, names::KOZILEKS_COMMAND, names::OUST),
            (1, names::THE_ONE_RING, names::PORTABLE_HOLE),
        ],
    },
    // Fast mana: Ancient Tomb, City of Traitors, Chalice of the Void and Simian Spirit Guide.
    Family {
        name: "fast-mana",
        board_groups: &[],
        swaps: &[
            (1, names::ANCIENT_TOMB, names::PLAINS),
            (1, names::CITY_OF_TRAITORS, names::ISLAND),
            (1, names::CHALICE_OF_THE_VOID, names::REPRIEVE),
            (1, names::SIMIAN_SPIRIT_GUIDE, names::OUST),
        ],
    },
    // A library rebuilt by hand, a loop the player stops and winning or losing by an effect:
    // Doomsday, Thassa's Oracle, Ad Nauseam and Pact of Negation. Swamps pay for the first and
    // the third.
    Family {
        name: "piles",
        board_groups: &[],
        swaps: &[
            (1, names::DOOMSDAY, names::REPRIEVE),
            (1, names::THASSAS_ORACLE, names::OUST),
            (1, names::AD_NAUSEAM, names::PORTABLE_HOLE),
            (1, names::PACT_OF_NEGATION, names::NO_MORE_LIES),
            (3, names::SWAMP, names::PLAINS),
        ],
    },
    // Actions between the mulligan and the first turn: Leyline of the Void, Gemstone Caverns and
    // Devourer of Destiny. Swamps pay for the Leyline.
    Family {
        name: "opening-hand",
        board_groups: &[],
        swaps: &[
            (1, names::LEYLINE_OF_THE_VOID, names::REPRIEVE),
            (1, names::GEMSTONE_CAVERNS, names::PLAINS),
            (1, names::DEVOURER_OF_DESTINY, names::OUST),
            (2, names::SWAMP, names::ISLAND),
        ],
    },
    // The monarch, the initiative and a dungeon: Palace Jailer, Caves of Chaos Adventurer,
    // Ragavan, Nimble Pilferer and Mother of Runes. Mountains stand in for Plains so the red
    // cards can be cast.
    Family {
        name: "player-designations",
        board_groups: &[],
        swaps: &[
            (1, names::PALACE_JAILER, names::REPRIEVE),
            (
                1,
                names::CAVES_OF_CHAOS_ADVENTURER,
                names::CURRENCY_CONVERTER,
            ),
            (1, names::RAGAVAN_NIMBLE_PILFERER, names::OUST),
            (1, names::MOTHER_OF_RUNES, names::PORTABLE_HOLE),
            (2, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // Permanents that skip their cost and spells cast free: Sneak Attack, Emrakul, the Aeons
    // Torn, Omniscience, Stoneforge Mystic and Batterskull. A Mountain stands in for a Plains
    // so Sneak Attack can be cast.
    Family {
        name: "put-into-play",
        board_groups: &[],
        swaps: &[
            (1, names::SNEAK_ATTACK, names::REPRIEVE),
            (1, names::EMRAKUL_THE_AEONS_TORN, names::CURRENCY_CONVERTER),
            (1, names::OMNISCIENCE, names::OUST),
            (1, names::STONEFORGE_MYSTIC, names::PORTABLE_HOLE),
            (1, names::BATTERSKULL, names::STAFF_OF_THE_STORYTELLER),
            (1, names::MOUNTAIN, names::PLAINS),
        ],
    },
    // A land that is a Saga, every artifact a mana source and a cost that falls with a count:
    // Urza's Saga, Mox Opal, Urza, Lord High Artificer and Thought Monitor.
    Family {
        name: "artifact-engines",
        board_groups: &[],
        swaps: &[
            (1, names::URZAS_SAGA, names::REPRIEVE),
            (1, names::MOX_OPAL, names::OUST),
            (1, names::URZA_LORD_HIGH_ARTIFICER, names::PORTABLE_HOLE),
            (1, names::THOUGHT_MONITOR, names::NO_MORE_LIES),
        ],
    },
    // Ninjutsu, a planeswalker that is a creature on its controller's turn, the third draw and
    // costs paid from a graveyard: Kaito, Bane of Nightmares, Tamiyo, Inquisitive Student,
    // Murktide Regent and Nethergoyf. Swamps pay for Kaito and Nethergoyf.
    Family {
        name: "tempo-threats",
        board_groups: &[],
        swaps: &[
            (1, names::KAITO_BANE_OF_NIGHTMARES, names::REPRIEVE),
            (1, names::TAMIYO_INQUISITIVE_STUDENT, names::OUST),
            (1, names::MURKTIDE_REGENT, names::PORTABLE_HOLE),
            (1, names::NETHERGOYF, names::NO_MORE_LIES),
            (2, names::SWAMP, names::ISLAND),
        ],
    },
];
