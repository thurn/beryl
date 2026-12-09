//! Devoid ([CR 702.114](https://yawgatog.com/resources/magic-rules/#R702114)).

use vellum_engine::card::Colors;
use vellum_scenario::prelude::{ME, P0, Scenario, Zone};

use crate::names;

pub const VESTIGE: &str = names::VESTIGE_OF_EMRAKUL;

/// The permanent snapshot compares devoid and trample alongside the card's color.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Vestige of Emrakul is colorless with devoid and trample")
            .battlefield(P0, &[VESTIGE])
            .hand(P0, &[names::MOUNTAIN])
            .actions(&[ME.colored(Zone::Battlefield, VESTIGE, Colors::NONE)]),
    ];
