//! Builds the native recordings pack with `vellum_cli`'s fixture and card spec recorders.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use vellum_cli::specs::{self, Moment, View};
use vellum_cli::{Catalog, fixture};
use vellum_session::ipc::FixtureMessage;
use vellum_session::{GameUpdate, Seat, SessionId, card_records};

use vellum_inspect::pack::{Copies, NoCopies, Recorded, Recorder};
use vellum_inspect::recordings::FIXTURE_DEFINITIONS;

/// Every implemented card and what is built from their files, which the recorders play with.
/// This program links the cards and hands them to `vellum_cli`'s library, which names no card
/// crate, so an edit to a card file recompiles none of that library.
static CATALOG: Catalog = Catalog {
    cards: &vellum_cards::CARDS,
    scenarios: vellum_cards::scenarios,
    library_scenarios: || vellum_cards::library::by_card().collect(),
    derived_scenarios: |def| vellum_cards::derive::for_card(def).scenarios,
    fuzz_deck_from: vellum_cards::decks::fuzz_deck_from,
    keystone_family: vellum_cards::decks::keystone_family,
    combos: vellum_cards::COMBOS,
};

/// `vellum_cli`'s recorders, reading the fixture definitions in the repository at `root`.
pub struct Cli {
    pub root: PathBuf,
    pub selection: Selection,
    /// What each recording reads beyond the cards its messages name, made on first use.
    pub extra: OnceLock<reads::Extra>,
}

/// Which fixtures and card spec moments an invocation records.
pub enum Selection {
    Corpus(BTreeSet<String>),
    All,
    Prefix(String),
    Cards(BTreeSet<String>),
}

impl Selection {
    pub fn parse(root: &Path, arguments: &[String]) -> Result<Self, String> {
        match arguments {
            [] => vellum_inspect::corpus::names(root).map(Self::Corpus),
            [all] if all == "--all" => Ok(Self::All),
            [switch, prefix] if switch == "--prefix" && !prefix.is_empty() => Ok(Self::Prefix(
                prefix.trim_start_matches("client:").to_owned(),
            )),
            [switch, cards @ ..] if switch == "--cards" => {
                Ok(Self::Cards(cards.iter().cloned().collect()))
            }
            _ => Err("usage: record [--all | --prefix <recording> | --cards <card>...]".into()),
        }
    }

    fn fixture(&self, name: &str) -> bool {
        match self {
            Self::All | Self::Corpus(_) => true,
            Self::Prefix(prefix) => matches_prefix(name, prefix),
            Self::Cards(_) => false,
        }
    }

    fn card(&self, spec: &specs::Spec) -> bool {
        match self {
            Self::All => true,
            Self::Corpus(names) => {
                let prefix = format!("{}/", spec.slug);
                names
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|name| name.starts_with(&prefix))
            }
            Self::Prefix(prefix) => {
                spec.slug.starts_with(prefix.as_str())
                    || prefix
                        .strip_prefix(&spec.slug)
                        .is_some_and(|rest| rest.starts_with('/'))
            }
            Self::Cards(cards) => cards.contains(spec.card),
        }
    }

    fn moment(&self, name: &str) -> bool {
        match self {
            Self::Corpus(names) => names.contains(name),
            Self::Prefix(prefix) => matches_prefix(name, prefix),
            Self::All | Self::Cards(_) => true,
        }
    }
}

/// A test prefix may extend past the recording's name into the seat and window.
fn matches_prefix(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix)
        || prefix
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// One recording still to make.
enum Job<'a> {
    Fixture(&'a fixture::Definition, Seat),
    Moment(&'a str, &'static Moment, View),
}

impl Recorder for Cli {
    /// Every selected fixture and card spec moment, from both seats, on as many threads as
    /// Ignite grants. A fixture that has one viewer (a manual table,
    /// or a board with a prop, which stands only in its human's view) is recorded from that
    /// seat alone ([`fixture::Definition::seats`]).
    fn record(&self, write: &(dyn Fn(Recorded) -> io::Result<()> + Sync)) -> io::Result<()> {
        self.record_except(&NoCopies, write)
    }

    /// The cards a recording read ([`crate::reads`]).
    fn reads(&self, recorded: &Recorded, json: Option<&[u8]>) -> Option<BTreeSet<String>> {
        let source = self.root.join(FIXTURE_DEFINITIONS);
        let extra = self
            .extra
            .get_or_init(|| reads::Extra::new(&CATALOG, &source));
        extra.reads(&CATALOG, &recorded.name, json?)
    }

    /// [`Recorder::record`], leaving out the fixtures and moments `copies` supplies. A card
    /// whose every moment is copied is not played to find its moments.
    fn record_except(
        &self,
        copies: &dyn Copies,
        write: &(dyn Fn(Recorded) -> io::Result<()> + Sync),
    ) -> io::Result<()> {
        let source = self.root.join(FIXTURE_DEFINITIONS);
        let definitions = match fixture::definitions(&source) {
            Ok(definitions) => definitions,
            Err(why) => {
                // No fixture can be named, so the failure is a recording of its own.
                write(Recorded {
                    name: "fixtures".to_owned(),
                    seat: Seat::P0,
                    messages: Err(why),
                })?;
                Vec::new()
            }
        };
        let mut cards: Vec<&specs::Spec> = specs::cards(&CATALOG)
            .iter()
            .filter(|spec| self.selection.card(spec))
            .collect();
        // A card complete from the store has no file, so `specs::cards` leaves it out. A prefix
        // that names one by its whole slug (`dryad-arbor`, as `just client spec` lists it) or
        // one of its moments (`dryad-arbor/<moment>`) records that card's spec.
        if let Selection::Prefix(prefix) = &self.selection
            && cards.is_empty()
            && let Some(spec) = specs::spec(
                &CATALOG,
                prefix
                    .split_once('/')
                    .map_or(prefix.as_str(), |(slug, _)| slug),
            )
        {
            cards.push(spec);
        }
        cards.retain(|spec| !copies.copy_all(&format!("{}/", spec.slug)));
        // Play only the selected cards' candidates to discover their available moments.
        let next = AtomicUsize::new(0);
        vellum_inspect::runner::spread(cards.len(), &next, || {
            while let Some(spec) = cards.get(next.fetch_add(1, Ordering::Relaxed)) {
                spec.moments();
            }
        });
        let mut jobs = Vec::new();
        for def in definitions
            .iter()
            .filter(|def| self.selection.fixture(def.name()))
        {
            match def.seats() {
                Ok(_) if copies.copy(def.name()) => {}
                Ok(seats) => jobs.extend(seats.into_iter().map(|seat| Job::Fixture(def, seat))),
                Err(why) => write(Recorded {
                    name: def.name().to_owned(),
                    seat: Seat::P0,
                    messages: Err(format!("fixture {}: {why}", def.name())),
                })?,
            }
        }
        for spec in &cards {
            for moment in spec.moments() {
                let name = format!("{}/{}", spec.slug, moment.name);
                if self.selection.moment(&name) && !copies.copy(&name) {
                    jobs.extend(View::ALL.map(|view| Job::Moment(&spec.slug, moment, view)));
                }
            }
        }
        let write_error = Mutex::new(None);
        let next = AtomicUsize::new(0);
        vellum_inspect::runner::spread(jobs.len(), &next, || {
            while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                if let Err(error) = write(record(&CATALOG, job, &source)) {
                    next.store(jobs.len(), Ordering::Relaxed);
                    write_error
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get_or_insert(error);
                    break;
                }
            }
        });
        write_error
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .map_or(Ok(()), Err)
    }
}

fn record(catalog: &'static Catalog, job: &Job, source: &std::path::Path) -> Recorded {
    match job {
        Job::Fixture(def, seat) => Recorded {
            name: def.name().to_owned(),
            seat: *seat,
            messages: fixture::record_from(catalog, def, source, *seat)
                .map(|messages| with_card_records(catalog, messages))
                .map_err(|why| format!("fixture {}: {why}", def.name())),
        },
        Job::Moment(card, moment, view) => Recorded {
            name: format!("{card}/{}", moment.name),
            seat: match view {
                View::Yours => Seat::P0,
                View::Theirs => Seat::P1,
            },
            messages: specs::trace(catalog, moment, *view)
                .map(|(_, views)| {
                    let session = SessionId(1);
                    let messages = (views.into_iter())
                        .map(|view| FixtureMessage::game_update(&GameUpdate { session, view }))
                        .collect();
                    with_card_records(catalog, messages)
                })
                .map_err(|why| format!("{card}/{}: {why}", moment.name)),
        },
    }
}

/// `messages` headed by the card records of every card they name, as `vellum_cli`'s fixture
/// files are.
fn with_card_records(catalog: &Catalog, mut messages: Vec<FixtureMessage>) -> Vec<FixtureMessage> {
    messages.insert(0, card_records::fixture_message(&messages, catalog.cards));
    messages
}

pub mod reads {
    //! Which card files a recording read, so that a later pack copies it while none of them
    //! changes (`vellum_inspect::pack`'s `reuse`). A card file is named by its card's module, as
    //! `vellum_card_build` spells it from the card's name.
    //!
    //! A recording reads the cards its messages name, from either seat, and for a game played from
    //! decks every card of both decks, since an agent's choices depend on cards it cannot see. A
    //! spec moment also reads its own card's file. A recording is never copied when what it read
    //! cannot be told: it failed, it names a card whose module cannot be spelled, it plays a fuzz
    //! deck (which can hold any card) or a manual table's deck.

    use std::collections::{BTreeSet, HashMap};
    use std::path::Path;
    use std::sync::OnceLock;

    use vellum_cli::{Catalog, fixture, specs};

    /// The module of the card each card or face name belongs to, `None` for a name whose module
    /// cannot be spelled. Cards complete from the store are here too: a file written for one later
    /// changes what a recording naming it reads.
    fn modules(catalog: &'static Catalog) -> &'static HashMap<&'static str, Option<String>> {
        static MODULES: OnceLock<HashMap<&'static str, Option<String>>> = OnceLock::new();
        MODULES.get_or_init(|| {
            let mut found = HashMap::new();
            let cards = catalog.cards;
            for card in cards.cards().iter().chain(cards.from_store()) {
                let module = vellum_card_build::names::card_module(card.name).ok();
                let faces = card.faces.iter().map(|face| face.name);
                for name in std::iter::once(card.name).chain(faces) {
                    if !name.is_empty() {
                        found.entry(name).or_insert_with(|| module.clone());
                    }
                }
            }
            found
        })
    }

    /// What each recording reads beyond the cards its messages name, by recording: a fixture's
    /// decks' cards and a spec moment's card, by the fixture's name or the spec's slug. `None`
    /// where that cannot be told.
    pub struct Extra(HashMap<String, Option<BTreeSet<String>>>);

    impl Extra {
        pub fn new(catalog: &'static Catalog, definitions: &Path) -> Self {
            let mut found = HashMap::new();
            for spec in specs::cards(catalog) {
                let module = vellum_card_build::names::card_module(spec.card).ok();
                found.insert(spec.slug.clone(), module.map(|m| BTreeSet::from([m])));
            }
            let text = std::fs::read_to_string(definitions).unwrap_or_default();
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let fixtures = parsed["fixtures"].as_array().cloned().unwrap_or_default();
            for definition in fixtures {
                let Some(name) = definition["name"].as_str() else {
                    continue;
                };
                let decks = definition["decks"].as_array().map(|decks| {
                    decks
                        .iter()
                        .map(|deck| deck.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>()
                });
                let read = if definition["table"]["deck"].is_string() {
                    None
                } else if let Some(decks) = decks {
                    deck_modules(catalog, decks)
                } else {
                    Some(BTreeSet::new())
                };
                found.insert(name.to_owned(), read);
            }
            Self(found)
        }

        /// What the recording called `name`, whose messages are the JSON text `json`, read, or
        /// `None` when that cannot be told.
        pub fn reads(
            &self,
            catalog: &'static Catalog,
            name: &str,
            json: &[u8],
        ) -> Option<BTreeSet<String>> {
            // A moment's recording is named `<slug>/<moment>`, and a fixture's by its own name.
            let key = match self.0.get(name) {
                Some(_) => name,
                None => name.split_once('/').map_or("", |(slug, _)| slug),
            };
            let mut read = self.0.get(key)?.clone()?;
            let text = std::str::from_utf8(json).ok()?;
            let modules = modules(catalog);
            // A card's name holds no quote, so a JSON string that is a name is a piece of the text
            // between two quotes. A piece after an escaped quote can only add a card.
            for piece in text.split('"') {
                if let Some(module) = modules.get(piece) {
                    read.insert(module.clone()?);
                }
            }
            Some(read)
        }
    }

    /// The modules of every card both `decks` hold, or `None` for a fuzz deck or a deck that cannot
    /// be dealt.
    fn deck_modules(catalog: &'static Catalog, decks: Vec<String>) -> Option<BTreeSet<String>> {
        if decks.iter().any(|deck| deck.contains("fuzz:")) {
            return None;
        }
        let decks: [String; 2] = decks.try_into().ok()?;
        let (_, lists) = fixture::start_decks(catalog, &decks).ok()?;
        let mut found = BTreeSet::new();
        for (_, name) in lists.iter().flatten() {
            found.insert(vellum_card_build::names::card_module(name).ok()?);
        }
        Some(found)
    }
}
