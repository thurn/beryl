use super::*;
use vellum_cards::names;
use vellum_engine::table::Capability;

use crate::rollout::stable_hash;

#[test]
fn exile_casts_corpus_is_full_and_pairs_its_steps() {
    let w = FamilyWorkload::new("exile-casts");
    assert_eq!(w.positions.len(), POSITIONS);
    let p = roll_paired(&w);
    assert!(p.paired > 0);
    assert!(p.skipped * 10 <= p.paired + p.skipped, "{p:?}");
    assert_eq!(p.capacity_stalls, 0, "{p:?}");
}

/// The evoke workload must reach a creature whose enter and evoke abilities are measured.
#[test]
fn evoke_corpus_reaches_an_incarnation() {
    let w = FamilyWorkload::new("evoke");
    let names = [names::FURY, names::GRIEF, names::SOLITUDE];
    assert_eq!(w.positions.len(), POSITIONS);
    assert!(
        w.positions.iter().all(|s| s
            .permanents_with_derived()
            .any(|(slot, _)| names.contains(&s.definition_name(&w.table, slot)))),
        "no evoke creature reached the battlefield"
    );
}

/// The swarm workload must include the landfall copy threshold and both token makers that
/// trigger on noncreature spells, rather than measuring only their early casts.
#[test]
fn swarm_corpus_reaches_its_permanents() {
    use vellum_engine::card::Types;

    let w = FamilyWorkload::new("swarm");
    let mut scute_with_six_lands = false;
    let mut most_lands = 0;
    let mut mentor = false;
    let mut pyromancer = false;
    for s in &w.positions {
        for (slot, _) in s.permanents_with_derived() {
            let name = s.definition_name(&w.table, slot);
            if name == names::SCUTE_SWARM {
                let controller = s.controller(slot);
                let lands = s
                    .permanents_with_derived()
                    .filter(|&(land, _)| {
                        s.controller(land) == controller
                            && s.types(&w.table, land).intersects(Types::LAND)
                    })
                    .count();
                most_lands = most_lands.max(lands);
                scute_with_six_lands |= lands >= 6;
            }
            mentor |= name == names::MONASTERY_MENTOR;
            pyromancer |= name == names::YOUNG_PYROMANCER;
        }
    }
    assert!(
        scute_with_six_lands && mentor && pyromancer,
        "most lands with Scute Swarm: {most_lands}; Mentor: {mentor}; Pyromancer: {pyromancer}"
    );
}

/// The control takes every card of the family out of play and leaves the rest alone: each
/// permanent of the family is its stand-in, under the same slot, and no effect of a card of the
/// family is left.
#[test]
fn control_takes_the_family_out() {
    let w = FamilyWorkload::new("attachments");
    for s in &w.positions {
        assert!(w.in_table.in_play(s));
        let c = control(s, &w.table, &w.control_table, &w.in_table).expect("room to recompute");
        assert!(!w.in_table.in_play(&c));
        let slots = |s: &State| {
            s.permanents_with_derived()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>()
        };
        assert_eq!(slots(s), slots(&c));
        assert_eq!(s.stack().len(), c.stack().len());
        assert_eq!(s.turn().number(), c.turn().number());
    }
}

/// A stand-in is its card without its static and triggered abilities and keywords, and keeps
/// what it is cast and activated as.
#[test]
fn a_stand_in_keeps_spell_and_activated_abilities() {
    let scimitar = CARDS.get(names::LEONIN_SCIMITAR).expect("Leonin Scimitar");
    let blank = stand_in(scimitar);
    assert_eq!(blank.name, scimitar.name);
    let kinds = |def: &CardDef| -> Vec<AbilityKind> {
        def.front()
            .abilities
            .iter()
            .map(vellum_engine::card::Ability::kind)
            .collect()
    };
    assert_eq!(kinds(blank), vec![AbilityKind::Activated]);
    assert_eq!(blank.front().types, scimitar.front().types);
    assert_eq!(blank.front().subtypes, scimitar.front().subtypes);
    let tundra = CARDS.get(names::TUNDRA).expect("Tundra");
    assert_eq!(kinds(stand_in(tundra)), kinds(tundra));
}

/// The count gate compares counts from separate runs, so a family's corpus must be the same
/// every time it is built, and it must be full. The corpus is cut from games the engine plays,
/// so its exact states move with every engine change that alters play: they are not pinned
/// (a pin failed after unrelated engine changes and was only ever updated to match).
#[test]
fn family_corpora_are_deterministic_and_full() {
    for f in FAMILIES {
        let a = FamilyWorkload::new(f.name);
        let b = FamilyWorkload::new(f.name);
        assert_eq!(a.positions.len(), POSITIONS, "{}: a short corpus", f.name);
        assert_eq!(
            stable_hash(&a.positions),
            stable_hash(&b.positions),
            "{}: two builds differ",
            f.name
        );
    }
}

/// Each family pairs nearly all its steps, which `just count-gate --family` needs (it fails
/// past a tenth skipped, `SKIPPED_LIMIT` in `tools/src/vellum_tools/count_gate.py`); the
/// do-nothing family pairs every one in `Small`; every rollout finishes after widening if
/// needed; the control's steps keep the engine's invariants on the control's table,
/// which `roll_paired` checks in a debug build; and the counts are the same on a second run,
/// since the gate compares counts from separate runs. The exact counts are not pinned: they
/// move with every change to the engine or the rollout policy, and the corpora are checked by
/// `family_corpora_are_deterministic_and_full`.
#[test]
fn families_pair_their_steps() {
    let boundaries = [
        (TransitionSide::Control, true),
        (TransitionSide::Control, false),
        (TransitionSide::Present, true),
        (TransitionSide::Present, false),
    ];
    for (i, f) in FAMILIES.iter().enumerate() {
        let w = FamilyWorkload::new(f.name);
        let mut measured = 0;
        let p = roll_paired_with_measurement(&w, |side, collecting| {
            assert_eq!((side, collecting), boundaries[measured % boundaries.len()]);
            measured += 1;
        });
        assert!(p.paired > 0, "{}: {p:?}", f.name);
        assert!(
            p.skipped * 10 <= p.paired + p.skipped,
            "{}: over a tenth of the steps skipped: {p:?}",
            f.name
        );
        if f.name == "blank" {
            assert_eq!(p.skipped, 0, "{p:?}");
            assert_eq!(p.large_rollouts, 0, "{p:?}");
        }
        assert_eq!(p.capacity_stalls, 0, "{}: {p:?}", f.name);
        assert_eq!(measured as u64, p.paired * 4, "{}: boundaries", f.name);
        // Check repeatability on blank and one capability family without doubling every family's
        // paired rollout.
        if f.name == "blank" || i == 0 {
            assert_eq!(roll_paired(&w), p, "{}: a second run differs", f.name);
        }
    }
}

/// The control runs on a table without the capabilities the family's cards switch on, so its
/// steps skip the paths they pay for: banding's combat for the combat-assignment family, the
/// turn plan for the turn-structure family. The present table keeps them.
#[test]
fn the_control_table_lacks_the_family_capabilities() {
    for (name, capability) in [
        ("combat-assignment", Capability::Banding),
        ("turn-structure", Capability::TurnStructure),
    ] {
        let (t, in_table) = InTable::table(family(name).expect("a family"));
        assert!(t.can(capability), "{name}: {capability:?}");
        assert!(
            !control_table(&t, &in_table).can(capability),
            "{name}: {capability:?}"
        );
    }
}

/// The control can still pay with Reflecting Pool, resolve Wrath of the Skies and cast
/// Cabal Therapy for flashback, so it needs the capabilities those choices use.
#[test]
fn the_control_table_keeps_capabilities_of_retained_abilities() {
    for (name, capability) in [
        ("mana-changes", Capability::ManaChanges),
        ("dynamic-cast-limit", Capability::PlayerCounters),
        ("source-zone-restrictions", Capability::GraveyardCasts),
        ("source-zone-restrictions", Capability::MovesPermanentToCast),
    ] {
        let (table, in_table) = InTable::table(family(name).expect("a family"));
        assert!(control_table(&table, &in_table).can(capability), "{name}");
    }
}

/// Every convoke position has the requested board and a spell in hand. The
/// control removes the keyword from that same card, so it cannot use creatures.
#[test]
fn convoke_controls_remove_the_keywords_from_spells_in_hand() {
    let w = FamilyWorkload::new("convoke");
    for s in &w.positions {
        assert!(hand::eligible(s, &w.table, &w.in_table));
        let cards = hand::objects(s, &w.table, &w.in_table);
        assert!(!cards.is_empty());
        let control = control(s, &w.table, &w.control_table, &w.in_table).expect("room");
        for (slot, stand_in) in cards {
            let owner = control
                .object(slot)
                .owner()
                .expect("hand card has an owner");
            assert_eq!(Observation::new(&control, owner).card(slot), Some(stand_in));
            let keywords = w.control_table.def(stand_in).front().keywords;
            assert!(!keywords.intersects(Keywords::CONVOKE));
            assert!(!keywords.intersects(Keywords::IMPROVISE));
        }
    }
}

/// The workload must reach both lending effects with an ability to list.
#[test]
fn lent_abilities_corpus_exercises_both_lenders() {
    use vellum_engine::card::ObjectAbility;
    let w = FamilyWorkload::new("lent-abilities");
    let mut ooze = false;
    let mut cauldron = false;
    for s in &w.positions {
        for (slot, _) in s.permanents_with_derived() {
            for (ability, _) in s.abilities(&w.table, slot) {
                let ObjectAbility::Lent(row, _) = ability else {
                    continue;
                };
                let lender = s.grant_rows()[usize::from(row)]
                    .lender()
                    .expect("a lending row has a source");
                let name = s.definition_name(&w.table, lender);
                ooze |= name == names::NECROTIC_OOZE && lender == slot;
                cauldron |= name == names::AGATHAS_SOUL_CAULDRON && lender != slot;
            }
        }
    }
    assert!(ooze, "no Ooze lists a lent ability");
    assert!(cauldron, "no Cauldron borrower lists a lent ability");
}

/// The priced-mana corpus keeps an outlet, a priced source and another artifact on one board.
#[test]
fn priced_mana_corpus_has_an_outlet_and_a_signet() {
    let w = FamilyWorkload::new("priced-mana");
    assert_eq!(w.positions.len(), POSITIONS);
    for s in &w.positions {
        assert!(s.permanents_with_derived().any(|(slot, _)| {
            let controller = s.controller(slot);
            w.family.board_groups.iter().all(|group| {
                s.permanents_with_derived().any(|(other, _)| {
                    s.controller(other) == controller
                        && group.contains(&s.copiable(other).name(&w.table))
                })
            })
        }));
    }
}

#[test]
fn doubling_corpus_has_both_replacements_and_counter_or_token_makers() {
    let w = FamilyWorkload::new("doubling");
    assert_eq!(w.positions.len(), POSITIONS);
    for s in &w.positions {
        assert!(s.permanents_with_derived().any(|(slot, _)| {
            let controller = s.controller(slot);
            w.family.board_groups.iter().all(|group| {
                s.permanents_with_derived().any(|(other, _)| {
                    s.controller(other) == controller
                        && group.contains(&s.copiable(other).name(&w.table))
                })
            })
        }));
    }
}

/// The grants workload must include a board where several grant effects coexist.
#[test]
fn grants_corpus_has_several_grants() {
    let w = FamilyWorkload::new("grants");
    assert_eq!(w.positions.len(), POSITIONS, "the grants corpus is short");
    let paired = roll_paired(&w);
    assert!(
        paired.skipped * 10 <= paired.paired + paired.skipped,
        "{paired:?}"
    );
    assert!(
        w.positions.iter().all(|s| s.grant_rows().len() >= 4),
        "a grants corpus position has fewer than four granting effects"
    );
}
