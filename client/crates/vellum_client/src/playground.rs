//! The card playground of a tools build: the session thread's side of the testing screen's
//! card field and of the playground dock. It finds the card a person types, lists the card's
//! playground examples, and sets up the game of one of them, which `Live` starts in its own
//! sessions so that its views reach the client as an ordinary game's do
//! (`vellum_cli::specs::playground`).

use app_screens::screens::testing::playground::{Card, Example};
use vellum_cli::Catalog;
use vellum_cli::specs::{self, playground};
use vellum_session::{GameUpdate, Prepared, Seat};

/// The cards the playground's games are played with, and the scenarios their examples are set
/// up from.
static CATALOG: Catalog = Catalog {
    cards: &vellum_cards::CARDS,
    scenarios: vellum_cards::scenarios,
    library_scenarios: || vellum_cards::library::by_card().collect(),
    derived_scenarios: |def| vellum_cards::derive::for_card(def).scenarios,
    fuzz_deck_from: vellum_cards::decks::fuzz_deck_from,
    keystone_family: vellum_cards::decks::keystone_family,
    combos: vellum_cards::COMBOS,
};

/// The name of the implemented card `text` names most nearly (`specs::closest`).
#[must_use]
pub fn find(text: &str) -> Option<String> {
    specs::closest(&CATALOG, text).map(|spec| spec.card.to_owned())
}

/// The playground examples of the card named `card`, every variant of each, made the first
/// time they are asked for, which plays each one for a moment.
///
/// # Errors
///
/// When no implemented card has that name.
pub fn examples(card: &str) -> Result<Card, String> {
    let spec = specs::spec(&CATALOG, card).ok_or_else(|| format!("No card named {card}"))?;
    let made = spec.playground();
    let examples = (made.examples.iter())
        .flat_map(|example| {
            example.variants.iter().map(|variant| Example {
                title: example.title.clone(),
                label: variant.label.clone(),
                name: variant.moment.name.to_owned(),
            })
        })
        .collect();
    Ok(Card {
        name: spec.card.to_owned(),
        slug: spec.slug.clone(),
        examples,
        missing: made.missing.clone(),
    })
}

/// The game of the variant `variant` of the card whose slug is `card`, set up to its first
/// live decision and seen from the seat of the player whose action it shows.
///
/// # Errors
///
/// When the card has no such variant, or its game cannot be set up.
pub fn prepared(card: &str, variant: &str) -> Result<Prepared, String> {
    let found = playground::find(&CATALOG, card, variant)
        .ok_or_else(|| format!("{card} has no example {variant}"))?;
    playground::prepared(&CATALOG, found, found.controller)
}

/// The game of the card spec moment `moment` of the card `card` (by its name or slug), seen
/// from `seat`, set up as `just client spec` starts it live (`specs::prepare`), and what turns
/// each view the game emits into the one the viewer is shown, or None for a view made while
/// the moment was still being set up, which the spec page never shows either.
///
/// # Errors
///
/// When the card has no such moment, or its game cannot be set up.
pub fn scenario(
    card: &str,
    moment: &str,
    seat: Seat,
) -> Result<
    (
        Prepared,
        impl Fn(GameUpdate) -> Option<GameUpdate> + Send + Sync + use<>,
    ),
    String,
> {
    let spec = specs::spec(&CATALOG, card).ok_or_else(|| format!("No card named {card}"))?;
    let found = (spec.moments().iter())
        .find(|m| m.name == moment)
        .ok_or_else(|| {
            let names: Vec<&str> = spec.moments().iter().map(|m| m.name).collect();
            format!(
                "{} has no moment {moment}; its moments are {}",
                spec.slug,
                names.join(", ")
            )
        })?;
    let view = specs::View::ALL
        .into_iter()
        .find(|view| view.seat() == seat)
        .unwrap_or(specs::View::Yours);
    let (prepared, shown) = specs::prepare(&CATALOG, found, view, None)?;
    Ok((prepared, move |update| {
        let (update, phase) = shown.show(update);
        (phase != specs::Phase::Setup).then_some(update)
    }))
}
