//! Vellum's headless command line (architecture §16).
//!
//! - `vellum_cli play <agent> <agent> [--seed N] [--out FILE] [--deck KEY] [budget]` plays one
//!   seeded game of the test deck pairing of its seed (`vellum_cards::decks::test_pairing`),
//!   or with `--deck` of the deck a fixture names that way in both seats (`forgetful-fish` for
//!   the shared-deck format), the first agent in the first seat, and writes its transcript to
//!   `FILE`, or to standard output.
//! - `vellum_cli tournament <agent>... [--games N] [--seed N] [--json FILE] [--check]
//!   [--family NAME] [--deck KEY] [budget]` plays a round robin, N games per pairing (an agent
//!   alone plays itself), and prints the table; `--json` also writes the results, `--check`
//!   checks the invariants at every decision, `--family` deals each game two fuzz decks of one
//!   keystone family's cards (`vellum_cards::decks::KEYSTONE_FAMILIES`) in place of the test
//!   deck pairing of each game's seed, and `--deck` plays the deck it names in both seats, as
//!   `play` does. Games run in parallel, one thread each.
//! - `vellum_cli ladder <challenger> [--vs NAME] [--work 3M] [--bar stronger|plausible|audit]
//!   [--cap N] [--seed N] [--positions DIR] [--out DIR]` plays a paired match against the
//!   champion up to the cap, with a sequential test for stronger and plausible, and prints a
//!   `docs/ladder.md` row ([`ladder`], `just ladder`). Each game is a child process,
//!   `vellum_cli ladder-game --match DIR --game N` ([`ladder::game`]).
//! - `vellum_cli campaign <plan.json> [--hours N] [--smoke] [--commit HASH] [--accept-commit]`
//!   plays a plan's stages in order as child processes and writes one report ([`campaign`],
//!   `just campaign`).
//! - `vellum_cli positions build [--games N] [--seed N] [--work 3M] [--out DIR]` cuts the
//!   ladder's balanced start positions from champion games; `vellum_cli positions sample
//!   [--count N] DIR` prints some as transcripts ([`positions`], `just positions`).
//! - `vellum_cli blunders [agent] [--work 3M,30M] [--seeds 5] [--only NAME,...] [--json FILE]`
//!   runs the blunder suite of `data/blunders.json` for an agent, the champion by default
//!   ([`blunders`], `just blunders`).
//! - `vellum_cli why ENTRY --a LABEL --b LABEL [--rollouts 2000]` compares the champion's
//!   paired rollouts after two choices at a blunder-suite position ([`why`], `just why`).
//! - `vellum_cli gate <challenger> --claims NAME,...|none [--vs NAME]` reports the suite's
//!   results for two search families ([`gate`], `just gate`).
//! - `vellum_cli screen <challenger> <match-dir> [--vs NAME] [--recheck N] [--work 3M]
//!   [--games N]` replays the champion's match games, asks a challenger each of the
//!   champion's decisions and re-searches where they differ ([`screen`], `just screen`).
//! - The budget flags `--iterations N` and `--trees K` set a searching agent's iterations
//!   per decision and how many independent trees share them (`vellum_search::Budget`).
//! - `vellum_cli record-fixture <definitions.json> <out-dir> [name...]` plays the seeded games,
//!   boards and manual tables in a definitions file such as `data/client/fixtures.json`.
//!   It writes a stream of recorded session messages to `<out-dir>/<name>.json`.
//! - `vellum_cli eval-fit [--games N] [--seed N]` fits the board evaluation's weights on
//!   seeded games and prints them ([`evalfit`]).
//! - `vellum_cli value-test <match-dir>... [--seed N] [--out DIR]` asks whether a small model
//!   trained on who won calls the winners of searched positions better than the search's
//!   own estimate, and writes `value.json` ([`value`]).
//! - `vellum_cli review <replay.json> [--agent NAME] [--turn N] [--out FILE]` replays an app game's replay
//!   file and writes its transcript; `--agent recorded` or another agent adds its search at
//!   each of the opponent's decisions ([`review`]).
//! - `vellum_cli freeze-saves <dir>` adds seeded games or a single `--replay FILE` to the
//!   frozen replay corpus. `--table FILE` adds a manual-table save to the adjacent table corpus
//!   ([`freeze`]).
//! - `vellum_cli specs-check [--digests] [card...]` lists
//!   each generated moment and the candidates generation skipped, with `--digests` a digest
//!   of what each moment played from each seat;
//!   `vellum_cli specs-describe [--views] <card> [moment]` prints what each moment shows from
//!   each seat, each view whole with `--views`; `vellum_cli specs-script <card> [moment]`
//!   prints each seat's scripts, view by view ([`specs`]).

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use vellum_cli::transcript::Transcript;
use vellum_cli::{
    Catalog, agreement, anchor_replay, blunders, campaign, evalfit, fit, fixture, freeze, game,
    gate, hunt, ladder, number, positions, review, screen, script_check, specs, tournament, value,
    why,
};
use vellum_search::Budget;

const USAGE: &str = "usage:
  vellum_cli play <agent> <agent> [--seed N] [--out FILE] [--deck KEY] [--iterations N]
      [--trees K]
  vellum_cli play --format commander --decks KEY,KEY,... [--agents NAME,... | <agent>]
      [--work 1M] [--seed N] [--out FILE] [--max-turns N] [--decisions FILE]
      (2 to 6 seats, one deck each; one agent name plays every seat)
  vellum_cli tournament <agent>... [--games N] [--seed N] [--json FILE] [--check]
      [--paired] [--family NAME] [--deck KEY] [--iterations N] [--trees K]
  vellum_cli tournament --seats N [--decks KEY,...] <agent>... [--games N] [--seed N]
      [--work 1M] [--json FILE] [--check]
      (a Commander pod: agent i sits in seat (i + game) mod N; one name plays every seat)
      (a deck is a TEST_DECKS key, fuzz:<seed>, forgetful-fish or shared-fuzz:<seed>;
      with no --deck, each game plays a test deck pairing by its seed)
      (an agent is a registered one or a long-think entrant, family@budget)
  vellum_cli ladder <challenger> [--vs NAME] [--work 3M] [--bar stronger|plausible|audit]
      [--cap N] [--seed N] [--positions DIR] [--out DIR]
  vellum_cli ladder-game --match DIR --game N
  vellum_cli campaign <plan.json> [--hours N] [--smoke] [--commit HASH] [--accept-commit]
  vellum_cli positions build [--games N] [--seed N] [--work 3M] [--deck KEY] [--out DIR]
  vellum_cli positions sample [--count N] DIR
  vellum_cli screen <challenger> <match-dir> [--vs NAME] [--recheck N] [--work 3M] [--games N]
  vellum_cli blunders [agent] [--work 3M,30M] [--seeds 5] [--only NAME,...] [--json FILE]
  vellum_cli why ENTRY --a LABEL --b LABEL [--rollouts 2000]
  vellum_cli gate <challenger> --claims NAME,...|none [--vs NAME]
  vellum_cli record-fixture <definitions.json> <out-dir> [name...]
  vellum_cli eval-fit [--games N] [--seed N]
  vellum_cli fit <match-dir>... [--seed N] [--out FILE]
  vellum_cli value-test <match-dir>... [--seed N] [--out DIR]
  vellum_cli specs-check [--digests] [card...]
  vellum_cli corpus-names <corpus.txt> <definitions.json>
  vellum_cli script-check <definitions.json> [--dump DIR] [check...]
  vellum_cli specs-describe [--views] <card> [moment]
  vellum_cli specs-script <card> [moment]
  vellum_cli blunder-hunt [--hours 6] [--out DIR] [--seed N] [--inspect CASE.json]
  vellum_cli review <replay.json> [--agent NAME] [--turn N] [--out FILE]
  vellum_cli freeze-saves <dir> [[--games N] [--seed N] | --replay FILE | --table FILE]
  vellum_cli anchor-replay <run-dir> <entrant> [--examples N] [--recheck N] [--guarded]
  vellum_cli agreement <run-dir> <entrant> [--positions N] [--budget B]";

/// Every implemented card and what is built from their files, which every command plays with.
/// This binary is the only part of `vellum_cli` that links the cards: the library takes them
/// from here, so an edit to a card file relinks this binary and recompiles no library code.
static CATALOG: Catalog = Catalog {
    cards: &vellum_cards::CARDS,
    scenarios: vellum_cards::scenarios,
    library_scenarios: || vellum_cards::library::by_card().collect(),
    derived_scenarios: |def| vellum_cards::derive::for_card(def).scenarios,
    fuzz_deck_from: vellum_cards::decks::fuzz_deck_from,
    keystone_family: vellum_cards::decks::keystone_family,
    combos: vellum_cards::COMBOS,
};

fn main() -> ExitCode {
    if let (Ok(crash), Ok(stage)) = (
        std::env::var("VELLUM_CRASH_AT"),
        std::env::var("VELLUM_CAMPAIGN_STAGE"),
    ) && (crash == stage || crash.strip_prefix("stage:") == Some(stage.as_str()))
    {
        eprintln!("vellum_cli: simulated crash in stage {stage}");
        std::process::abort();
    }
    let c = &CATALOG;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command, rest @ ..] = args.as_slice()
        && command == "gate"
    {
        return match gate::main(c, rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("vellum_cli: {error}");
                ExitCode::from(2)
            }
        };
    }
    // A ladder game's exit code tells its match how it ended.
    if let [command, rest @ ..] = args.as_slice()
        && command == "ladder-game"
    {
        return ladder::game::main(c, rest);
    }
    let result = match args.as_slice() {
        [command, definitions, out, names @ ..] if command == "record-fixture" => {
            fixture::record_all(c, Path::new(definitions), Path::new(out), names)
        }
        [command, rest @ ..] if command == "eval-fit" => evalfit::main(c, rest),
        [command, rest @ ..] if command == "fit" => fit::main(c, rest),
        [command, rest @ ..] if command == "value-test" => value::main(c, rest),
        [command, rest @ ..] if command == "review" => review::main(c, rest),
        [command, rest @ ..] if command == "freeze-saves" => freeze::main(c, rest),
        [command, rest @ ..] if command == "anchor-replay" => anchor_replay::main(c, rest),
        [command, rest @ ..] if command == "agreement" => agreement::main(c, rest),
        [command, rest @ ..] if command == "ladder" => ladder::main(c, rest),
        [command, rest @ ..] if command == "campaign" => campaign::main(rest),
        [command, rest @ ..] if command == "blunder-hunt" => hunt::main(c, rest),
        [command, rest @ ..] if command == "blunders" => blunders::main(c, rest),
        [command, rest @ ..] if command == "why" => why::main(c, rest),
        [command, rest @ ..] if command == "screen" => screen::main(c, rest),
        [command, rest @ ..] if command == "positions" => positions::main(c, rest),
        [command, cards @ ..] if command == "specs-check" => specs::check_all(c, cards),
        [command, corpus, definitions] if command == "corpus-names" => {
            corpus_names(c, Path::new(corpus), Path::new(definitions))
        }
        [command, definitions, checks @ ..] if command == "script-check" => {
            script_check::main(c, Path::new(definitions), checks)
        }
        [command, flag, card] if command == "specs-describe" && flag == "--views" => {
            specs::describe(c, std::slice::from_ref(card), None, true)
        }
        [command, flag, card, moment] if command == "specs-describe" && flag == "--views" => {
            specs::describe(c, std::slice::from_ref(card), Some(moment), true)
        }
        [command, card] if command == "specs-describe" => {
            specs::describe(c, std::slice::from_ref(card), None, false)
        }
        [command, card, moment] if command == "specs-describe" => {
            specs::describe(c, std::slice::from_ref(card), Some(moment), false)
        }
        [command, card] if command == "specs-script" => {
            specs::scripts(c, std::slice::from_ref(card), None)
        }
        [command, card, moment] if command == "specs-script" => {
            specs::scripts(c, std::slice::from_ref(card), Some(moment))
        }
        [command, rest @ ..] if command == "play" => Flags::parse(rest).and_then(|f| play(&f)),
        [command, rest @ ..] if command == "tournament" => {
            Flags::parse(rest).and_then(|f| tournament(&f))
        }
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vellum_cli: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The positional agent names and the flags of `play` and `tournament`.
#[derive(Debug, Default)]
struct Flags {
    agents: Vec<String>,
    seed: u64,
    games: Option<u32>,
    out: Option<String>,
    json: Option<String>,
    check: bool,
    paired: bool,
    family: Option<String>,
    /// The deck both seats play, by a fixture's deck name; none for a test deck pairing by
    /// each game's seed.
    deck: Option<String>,
    /// `--format`: `commander` for a game of 2 to 6 seats with `--decks`; none for the
    /// two-seat constructed game.
    format: Option<String>,
    /// `--decks`: one deck key a seat.
    decks: Vec<String>,
    /// `--seats`: a tournament of a pod this big.
    seats: Option<usize>,
    /// `--work`: the engine steps a decision of the champion, wherever it is named.
    work: Option<u64>,
    /// `--max-turns`: the last turn a game of `play` plays before it stops unfinished.
    max_turns: Option<u16>,
    /// `--decisions`: a file `play` writes each decision's seat, turn, wall time, work and
    /// number of legal actions to, one line a decision.
    decisions: Option<String>,
    budget: Budget,
}

impl Flags {
    /// The deck both seats play: `--deck`'s, or none, when each game plays the test deck
    /// pairing of its seed.
    fn deck(&self) -> Option<&str> {
        self.deck.as_deref()
    }

    fn parse(args: &[String]) -> Result<Flags, String> {
        let mut f = Flags::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))
            };
            match arg.as_str() {
                "--seed" => f.seed = number(arg, &value()?)?,
                "--games" => f.games = Some(number(arg, &value()?)?),
                "--out" => f.out = Some(value()?),
                "--json" => f.json = Some(value()?),
                "--check" => f.check = true,
                "--paired" => f.paired = true,
                "--family" => f.family = Some(value()?),
                "--deck" => f.deck = Some(value()?),
                "--format" => f.format = Some(value()?),
                "--decks" => f.decks = list(&value()?),
                "--agents" => f.agents.extend(list(&value()?)),
                "--seats" => f.seats = Some(number(arg, &value()?)?),
                "--max-turns" => f.max_turns = Some(number(arg, &value()?)?),
                "--decisions" => f.decisions = Some(value()?),
                "--work" => {
                    let work = value()?;
                    f.work = Some(
                        vellum_search::parse_work(&work)
                            .ok_or_else(|| format!("--work: no budget {work:?}"))?,
                    );
                }
                "--iterations" => f.budget.iterations = number(arg, &value()?)?,
                "--trees" => f.budget.trees = number(arg, &value()?)?,
                flag if flag.starts_with("--") => {
                    return Err(format!("unknown flag {flag}\n{USAGE}"));
                }
                name => f.agents.push(name.to_owned()),
            }
        }
        Ok(f)
    }

    /// The agent names, the app's opponents' ([`vellum_search::at_work`]) at `--work` steps a
    /// decision where they are named.
    fn agent_names(&self) -> Vec<String> {
        self.agents
            .iter()
            .map(|name| match self.work {
                Some(work) => vellum_search::at_work(name, work),
                None => name.clone(),
            })
            .collect()
    }

    /// One agent name for each of `seats`: the names given, or one name for every seat.
    fn seat_agents(&self, seats: usize) -> Result<Vec<String>, String> {
        let names = self.agent_names();
        match names.len() {
            1 => Ok(vec![names[0].clone(); seats]),
            n if n == seats => Ok(names),
            n => Err(format!(
                "the game has {seats} seats and {n} agents were named\n{USAGE}"
            )),
        }
    }

    /// Whether the flags ask for a Commander game.
    fn commander(&self) -> Result<bool, String> {
        match self.format.as_deref() {
            None | Some("constructed") => Ok(self.seats.is_some()),
            Some("commander") => Ok(true),
            Some(other) => Err(format!(
                "--format is constructed or commander, not {other:?}\n{USAGE}"
            )),
        }
    }
}

/// The names in a comma-separated flag value.
fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Lists the names that the recorder can generate for the cards in the corpus.
/// Fixture names also appear in the pack, including fixtures absent from the corpus.
fn corpus_names(
    catalog: &'static Catalog,
    corpus: &Path,
    definitions: &Path,
) -> Result<(), String> {
    let corpus_text = std::fs::read_to_string(corpus)
        .map_err(|error| format!("{}: {error}", corpus.display()))?;
    let cards: BTreeSet<&str> = corpus_text
        .lines()
        .filter_map(|name| name.split_once('/').map(|(card, _)| card))
        .collect();
    let fixtures = fixture::definitions(definitions)?;
    // The default recorder enumerates implemented specs. Use the same collection so a
    // reference to a card available only on demand still fails corpus validation.
    let chosen: Vec<_> = specs::cards(catalog)
        .iter()
        .filter(|spec| cards.contains(spec.slug.as_str()))
        .collect();
    specs::generate(&chosen);
    for spec in chosen {
        for moment in spec.moments() {
            println!("{}/{}", spec.slug, moment.name);
        }
    }
    for definition in fixtures {
        println!("{}", definition.name());
    }
    Ok(())
}

fn play(f: &Flags) -> Result<(), String> {
    if f.commander()? {
        return play_commander(f);
    }
    let names = f.agent_names();
    let [a, b] = names.as_slice() else {
        return Err(format!("play takes two agents\n{USAGE}"));
    };
    let names = [a.as_str(), b.as_str()];
    let ([first, second], t) = game::game_table(&CATALOG, f.deck(), f.seed)?;
    let mut transcript = Transcript::new(names);
    let played = game::play(&t, f.seed, &names, f.budget, true, Some(&mut transcript))?;
    match &f.out {
        Some(path) => {
            std::fs::write(path, transcript.text()).map_err(|e| format!("{path}: {e}"))?;
            println!(
                "{first} against {second}: {:?} on turn {} after {} decisions; transcript in \
                 {path}",
                played.outcome, played.turns, played.decisions
            );
        }
        None => print!("{}", transcript.text()),
    }
    Ok(())
}

/// A game of Commander, one deck and one agent a seat.
fn play_commander(f: &Flags) -> Result<(), String> {
    let t = game::commander_table(&CATALOG, &f.decks)?;
    let names = f.seat_agents(f.decks.len())?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut transcript = Transcript::new(&names);
    let decisions = match &f.decisions {
        Some(path) => {
            let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
            Some(Box::new(std::io::BufWriter::new(file)) as Box<dyn std::io::Write>)
        }
        None => None,
    };
    let mut watch = game::Watch {
        max_turns: f.max_turns,
        decisions,
        progress: true,
    };
    let started = std::time::Instant::now();
    let played = game::play_watched(
        &t,
        f.seed,
        &names,
        f.budget,
        true,
        Some(&mut transcript),
        &mut watch,
    )?;
    let summary = format!(
        "{} decks: {:?} on turn {} after {} decisions in {:.1}s",
        f.decks.join(", "),
        played.outcome,
        played.turns,
        played.decisions,
        started.elapsed().as_secs_f64()
    );

    match &f.out {
        Some(path) => {
            std::fs::write(path, transcript.text()).map_err(|e| format!("{path}: {e}"))?;
            println!("{summary}; transcript in {path}");
        }
        None => println!("{summary}"),
    }
    Ok(())
}

fn tournament(f: &Flags) -> Result<(), String> {
    if let Some(seats) = f.seats {
        let agents = f.seat_agents(seats)?;
        let decks = (!f.decks.is_empty()).then_some(f.decks.as_slice());
        let results = tournament::pod::run(
            &CATALOG,
            &agents,
            decks,
            f.games.unwrap_or(100),
            f.seed,
            f.budget,
            f.check,
        )?;
        print!("{}", tournament::pod::table(&results));
        if let Some(path) = &f.json {
            let json = serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?;
            std::fs::write(path, json + "\n").map_err(|e| format!("{path}: {e}"))?;
        }
        return Ok(());
    }
    if f.agents.is_empty() {
        return Err(format!("tournament takes at least one agent\n{USAGE}"));
    }
    let results = tournament::run(
        &CATALOG,
        &f.agent_names(),
        f.games.unwrap_or(100),
        f.seed,
        f.budget,
        f.check,
        f.paired,
        f.family.as_deref(),
        f.deck(),
    )?;
    print!("{}", tournament::table(&results));
    if let Some(path) = &f.json {
        let json = serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?;
        std::fs::write(path, json + "\n").map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Flags;

    /// `play` and `tournament` take the deck both seats play from `--deck`; without it, each
    /// game plays the test deck pairing of its seed.
    #[test]
    fn the_deck_flag_names_the_deck() {
        let args = |list: &[&str]| list.iter().map(|&a| a.to_owned()).collect::<Vec<_>>();
        let f = Flags::parse(&args(&["random", "random", "--deck", "forgetful-fish"])).unwrap();
        assert_eq!(f.deck(), Some("forgetful-fish"));
        assert_eq!(f.agents, ["random", "random"]);
        assert_eq!(Flags::parse(&args(&["random"])).unwrap().deck(), None);
        assert!(Flags::parse(&args(&["random", "--deck"])).is_err());
    }
}
