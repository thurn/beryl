# Working in `engine/`

This adds to the root `AGENTS.md`, whose rules all apply here.

The native client is a separate workspace in `client/` with its own build and
checks; see `client/AGENTS.md`.

In a build tree, the `cargo` on `PATH` runs through Ignite, which gives the
command cores from the daemon and records it, so a build may wait a moment for
cores before it starts. `ignite run -- <command>` does the same for any other
heavy command.

## Crates and card files

- `crates/vellum_shell` resolves desktop data paths and named profiles.
  `crates/vellum_session` runs the engine session and supplies each seat's view
  and animation script. See `docs/engine-architecture.md` §16.
- `crates/vellum_kernel/src/lib.rs` describes the state and mutator contract.
  `crates/vellum_rules/src/lib.rs` maps rules to their modules, and
  `docs/engine-architecture.md` §16 says where a rule no module implements yet
  belongs. `just citations coverage` lists the rules no module declares.
- `crates/vellum_protocol` owns the shared views, scripts and IPC definitions,
  including the manual table commands in `src/ipc/table.rs`.
  `crates/vellum_card_records` supplies shared printing and art records.
- `crates/vellum_table` owns manual state, actions, permissions, assists and
  saves. `crates/vellum_table_session` projects each seat's view and script and
  runs solo, hosted and joined tables. Run their tests with
  `just test-rust -p vellum_table -p vellum_table_session`.
- `crates/vellum_messages` generates message IDs and typed `Msg` constructors
  from `data/words/en-US/`. The engine session, manual table and protocol send
  `Msg` values and arguments; they do not format player-facing text.
- `crates/vellum_words` is the formatter: it turns a `vellum_messages::Msg` into
  text from the Fluent files in `data/words/`, and does each locale's sorting,
  case, numbers, lists and possessives with ICU4X data for the six shipped
  locales, generated into its `data/icu` by the command in `src/locale.rs`. It
  is the only crate that depends on Fluent or ICU4X.
- `crates/vellum_link` supplies the handshake and in-memory and loopback TCP
  links. `crates/vellum_link_iroh` supplies the optional internet transport. The
  `iroh` check family runs its tests over loopback with the relay disabled.
- Each card is one file, `engine/cards/<crate>/<set>/<card>.rs`, placed by the
  set it was first printed in. `just card path <name>` prints the path. Card
  crates depend only on the shared vocabulary crate.
- Nobody maintains lists of card files by hand. Build scripts
  (`vellum_card_build`) generate each set crate's module list and tables,
  `vellum_cards`' registry from them, and `vellum_card_names`' `names` from the
  card store. A creature whose rules text is only keywords the engine has needs
  no file: its set crate's build writes it from the card store
  (`just card path <name>` says so), and `just card crates` writes the set
  crates.
- Nobody types a mana cost or type line either. Each card face starts from a
  `Printed::` constant generated from the card store, and each card file's
  header comment is generated too (`just card header`). Card files name cards as
  `Card::Counterspell` and import everything with `use crate::prelude::*;`; code
  outside the card files uses `vellum_card_names::names` (also re-exported as
  `vellum_cards::names`).
- The test decks are `decks::WU_CONTROL` and `decks::VINTAGE_WU_CONTROL`, and
  `decks::FORGETFUL_FISH`, the 80-card shared library of `Format::SHARED_DECK`
  (`GameTable::new(Format::SHARED_DECK, &CARDS, [FORGETFUL_FISH, &[]])`).

## Rules the checks hold

Each of these checks explains itself when it fails.

- `file-length`: no source file is over 800 lines, with exceptions in
  `data/file-length-allowlist.json`.
- `rule-ownership`: each kernel and rules module declares the rules it
  implements in an `Implements:` header (`//! Implements: CR 601, CR 602.2`, or
  `none.` with the reason), cites only those or its parent module's, and marks a
  citation of another module's rule with `see`. Two modules never declare the
  same rule. `CR 400.7 only` claims a rule without its subrules.
- `card-names`: no card names in generic code, with exceptions in its allowlist.
- `two-player`: rules code and card code never assume there is exactly one other
  player. They ask the game state for a player's opponents, the defending
  players or the next player in turn order ("Players" in `vellum_kernel`'s
  contract).
- `board-door`: rules code and card code never access the board directly through
  `.board()` or `board::Board`. They change the game state through mutator
  functions ("Mutators" in `vellum_kernel`'s contract).
- `discarded-push`: kernel, rules and card code never ignore a failed push onto
  a fixed-capacity list. If you can argue the list can't overflow, use
  `Queue::push_bounded`, which checks that claim in debug builds. Otherwise
  propagate the `Full` error, which makes the game switch to the slower `Large`
  state representation, which has room to grow.
- `clippy`'s `disallowed_methods` (`engine/clippy.toml`): `vellum_rules` and
  `vellum_search` read an object's characteristics through `State` queries, not
  through `CardDef::face`, `CardDef::front`, `Definition::face` or
  `Copiable::face`. A call that really means one printed face (the face being
  cast, the face a card enters with, a token's definition) carries
  `#[allow(clippy::disallowed_methods, reason = "...")]` on its function.

## Testing rules and cards

- `just test-rust` runs the workspace's tests.
- Every package lists `vellum_workspace_hack` among its dev-dependencies, so its
  tests can build alone with the whole workspace's dependency features. The
  script, scenario and CLI builds select the workspace's libraries in the test
  profile so they share those artifacts too. After changing a dependency or its
  features, run `just workspace-hack`. The tests in
  `tools/tests/test_workspace_hack.py` and `tools/tests/test_cli_build.py`
  compare the host and target features.
- A test that names a real card lives in the crate's `tests/` directory and uses
  only its public API; a unit test under `src/` uses only
  `vellum_card_shared::props`. Each crate's integration tests are one binary,
  `tests/all/main.rs` with one module per file, because every test binary links
  the crate and its dependencies again after an edit.
- Only leaf crates (the benchmark, the command line and the client, listed in
  `data/card-leaves-allowlist.json`) depend on `vellum_cards` or a set crate as
  a normal dependency, and no `src/` file of any other crate names them (the
  `card-leaves` check). Cargo rebuilds every dependent of a changed crate, so
  this keeps a card edit from rebuilding the kernel, rules, search and session
  crates. A test of another crate that needs real cards goes in its `tests/`
  directory with `vellum_cards` as a dev-dependency.
- `just oracle <card names>` plays a card's generated, rules-library and
  hand-written scenarios against XMage and Forge. It needs `just oracle-setup`
  once per machine. Cloud workers don't build the oracles:
  `tools/cloud/setup.sh` downloads the archive that `vl oracle-pack` builds in
  the Linux VM, and an oracle check on Linux that finds the oracles missing
  downloads it then, since setup's time budget can run out first. The archive is
  keyed by each oracle's pin and build arguments in `oracles.py`, not by the
  Java harnesses, which every oracle run compiles. A change to a pin or build
  argument needs `vl oracle-pack` run on a fleet machine (then
  `ignite artifact put` of the file it prints) for cloud workers to get the
  oracles. Until then they lack them and the two oracle families are incomplete
  there.
- Rules engine code cites the Comprehensive Rules by linking to
  https://yawgatog.com/resources/magic-rules/ and quoting the relevant text from
  the rules release pinned in `data/rules-version.json`. In a doc comment, cite
  as a reference, `[CR 118.12a]`, and define its link at the end of the comment.
  `just citations` checks every citation and quote in the code against the
  pinned release. `just citations migrate <date>` moves the code to a newer
  rules release: it renumbers the citations it can match and lists the ones that
  need a human decision. `just citations shorten <paths>` rewrites the inline
  links in doc comments as references, `[CR 118.12a]`, with the links defined at
  the end of each comment.
- `just fuzz` plays long random games (run it with
  `ignite run --class batch -- just fuzz` so multi-hour fuzzing does not starve
  interactive builds), and `just exhaust` tries every sequence of decisions near
  the end positions of the scenarios. Both also play the shared-deck format:
  `just fuzz` deals each keystone family's two decks into one shared library
  (`decks::shared_deck`) and plays session games of `FORGETFUL_FISH`, and
  `just exhaust` starts from the rules library's shared scenarios (those whose
  setup has `shared`). Every agent against `FORGETFUL_FISH` is
  `ignite test every_agent_plays_the_dandan_deck_against_random`, which is
  ignored by default and takes minutes on every core.
- Follow the [card-writing skill](../.agents/skills/card-writing/SKILL.md) to
  add a card. `just card brief <name>` shows its Oracle text, a Rust draft,
  rulings and references for unresolved clauses. `just card new <name>` writes
  the generated header and draft and reports how it renders.
- `just card check <name>` builds the card, checks its scenarios and compares
  the rendered text with Oracle text. Use `--no-oracles` for a fast pass. The
  `generated` line names any mutants that generated scenarios miss, and lists as
  "unconfirmed by oracles" the ones they kill only where the oracles cannot see
  (`ORACLE_BLIND` in `vellum_cards/src/mutation.rs`, which may only shrink). A
  card whose generated scenarios kill every other mutant, pass in at least one
  oracle and fail in none unexpectedly meets the generated bar: its file needs
  no `scenarios` module, and gets a hand-written scenario only for a surviving
  mutant or a card-specific ruling. The `card render` subcommand prints the text
  comparison for one card or the match rate over every card file with `--all`.
- Shared compositions of vocabulary are prelude functions in
  `crates/vellum_card/src/phrases.rs`, each a documented `const fn` that takes
  what varies by card as arguments (`when_enters(effect)`). The brief's
  vocabulary search reads their doc comments, and the `card-text` check holds
  the cards that use them. A card writer may add one that combines existing
  vocabulary; a clause that needs a new variant or interpreter arm is escalated.
- `just card rulings <name>` prints a card's Scryfall rulings beside their
  entries in `data/rulings-ledger.json`, and `--add` drafts the missing ones.
  Complete each with a scenario, existing coverage or a reason the ruling is
  untestable. The `rulings` check fails on a listed card with a ruling that has
  no entry, an entry naming a missing scenario, or an entry whose hash matches
  no ruling. A card not listed is not checked; every keystone card is listed.
- Every keystone card and partner is in a family of
  `vellum_card_names::KEYSTONE_FAMILIES`. The fuzzers deal decks from one family
  at a time and from the pool of all of them (`decks::keystone_pool`), and
  `just exhaust --pool` searches from positions cut from pool games. A new
  keystone joins a family in the same change.
- A family is one file, `engine/crates/vellum_card_names/families/<name>.toml`,
  and every list of families is generated from that directory: the families'
  cards (`cards`), their fuzz tests in `vellum_search`'s `families` module and
  the present-cost benchmarks (`[present-cost]`). The module comment of
  `vellum_card_build::families` lists a file's keys. To add a family, add its
  file and change nothing else.
- Two checks hold a definition to its card. The `card-text` step of the rust
  lane renders every card file and fails on any difference from its Oracle text
  that `data/card-text-allowlist.json` doesn't pin exactly. The mutation check
  `every_mutant_of_a_card_is_killed_by_its_scenarios` (in `vellum_cards`) builds
  each mutant of a card, its definition with one node changed to a neighbouring
  value, and fails on any mutant that none of the card's scenarios (its file's,
  the rules library's and its generated ones) tells from the card, unless
  `EQUIVALENT` lists it with why the two always do the same. Generated scenarios
  also start from witnesses (`derive/witness.rs`), position fragments under
  which a field of a vocabulary entry changes the outcome. The oracles only
  compare what a scenario reaches, so a part no scenario shows is untested. When
  a scenario needs a card nobody has implemented, implement one, even one in no
  deck (the `card-writing` skill, "Cards for scenarios").
- `just set list <code>` lists the cards first printed in a set and how each is
  implemented or escalated. `just set plan <code>` groups unwritten cards by
  what they need and writes `$VELLUM_CACHE/set-plan-<code>.json`. The `drafted`
  tier records complete drafts; each new definition still goes through render
  and card checks. The planner reuses the local renderer and census report when
  available. Add `--tickets` to print draft ticket commands for vocabulary
  groups and batches of drafted or composed cards.
- `just census` counts which mechanics Forge's card scripts use that
  `vellum_card` has no entry for, and how many cards each one blocks, from the
  mapping in `data/census-coverage.json`. It writes its report to
  `$VELLUM_CACHE/census.json`.
- `vellum_cli script-check` runs every card's spec moments from both seats and
  every UI fixture's recording, checking each animation script against its
  assertions (the `script` family in `ignite/checks/script.toml`).

## App checks

Use the [client workspace guide](../client/AGENTS.md) for native client tests
and packaging or launching the app. `ignite test native-app:` checks desktop
startup, while `native-ios:` and `native-android:` build the phone packages. Use
`just table-pair --headless` to reproduce a localhost session without opening
windows.

## Benchmarks

Benchmarks follow `docs/benchmarking.md`: `just bench-count` counts instructions
and `just bench` measures time under the machine's normal load.
`just count-gate` checks the rollout benchmark's instruction count against the
limit in `engine/crates/vellum_bench/count-gate.toml`. That file's comments say
when the limit may go up. A cloud worker's container counts exactly what cygnus
counts, so it judges against cygnus's limit. On a Linux host whose tools match
no calibration, `just count-gate` counts the commit the work started from and
this checkout on the host itself, and judges the change between them
(`--relative` in `docs/benchmarking.md`).

`just count-gate --family <name>` is the present-cost gate: it rolls out
positions with a family of cards in play and counts every step on that state and
on the same state with the family's cards replaced by stand-ins without their
abilities. The family's steps may cost at most 1.25 times the controls'. To add
a family to it, give the family's file a `[present-cost]` table with its swaps
and its `ratio` (`docs/benchmarking.md`, "The present-cost gate").

## Tournaments

Tournaments are expensive. One game with an MCTS agent at
`--iterations 300 --trees 4` takes about 180 CPU-seconds, so a 100-game match
between two agents uses the whole machine for about 20 minutes, and a full round
robin for over 2 hours.

- `just tournament`, `just play` and `just review --agent` run at utility
  priority (`taskpolicy -c utility`) so that other sessions' checks get the CPU
  first (`nice` doesn't do this on macOS). They slow down while the machine is
  busy.
- Reviewers (the sessions that evaluate AI changes) rerun only the matches that
  decide whether a change is accepted, never the ones that are only reported.
- Each game of a `just ladder` match is its own process, so a game that crashes
  twice at the same decision is recorded as crashed and its pair is skipped, and
  the rest of the match goes on.
- `just campaign <plan.json>` plays a plan's stages (`positions`, `gate`,
  `match`, `value-test`) in order as child processes under
  `$VELLUM_CACHE/campaign/<name>/` and writes `report.txt`. Running the same
  command again continues from the last unfinished stage and skips stages that
  already finished.
