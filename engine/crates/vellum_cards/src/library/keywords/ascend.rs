//! Ascend as a spell resolves ([CR 702.131a](https://yawgatog.com/resources/magic-rules/#R702131a)).

use vellum_card::PlayerDesignation::CitysBlessing;
use vellum_scenario::prelude::{ME, P0, Resolve, Scenario, THEM, Zone};

use crate::names::{
    ISLAND, PLAINS, SECRETS_OF_THE_GOLDEN_CITY as SECRETS, SNUBHORN_SENTRY as SENTRY,
};

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new(
        "An ascend spell grants the city’s blessing and draws three cards at ten permanents",
    )
    .battlefield(P0, &[ISLAND; 10])
    .hand(P0, &[SECRETS])
    .library(P0, &[ISLAND; 4])
    .actions(&[
        ME.casts(SECRETS),
        Resolve,
        ME.designation(CitysBlessing, true),
        THEM.designation(CitysBlessing, false),
        ME.has(Zone::Hand, ISLAND, 3),
    ]),
    Scenario::new("An ascend spell does not count itself as a tenth permanent")
        .battlefield(P0, &[ISLAND; 9])
        .hand(P0, &[SECRETS])
        .library(P0, &[ISLAND; 4])
        .actions(&[
            ME.casts(SECRETS),
            Resolve,
            ME.designation(CitysBlessing, false),
            ME.has(Zone::Hand, ISLAND, 2),
            THEM.has(Zone::Hand, ISLAND, 0),
        ]),
];

pub const PERMANENT_SCENARIOS: &[Scenario] =
    &[
        Scenario::new("The tenth permanent grants the city’s blessing and the Sentry’s bonus")
            .battlefield(P0, &[PLAINS; 8])
            .hand(P0, &[SENTRY, PLAINS])
            .actions(&[
                ME.casts(SENTRY),
                Resolve,
                ME.designation(CitysBlessing, false),
                ME.pt(SENTRY, 0, 3),
                ME.plays(PLAINS),
                ME.designation(CitysBlessing, true),
                ME.pt(SENTRY, 3, 3),
            ]),
    ];
