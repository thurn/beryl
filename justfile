# Beryl's commands; `just` lists them. Most wrap `by` (tools/), and extra arguments pass
# straight through: `just smoke --seconds 30`.

set positional-arguments

# Recipes are POSIX shell; on Windows, Git for Windows' (PowerShell has no `sh` on its PATH).

set windows-shell := ["C:/Program Files/Git/bin/sh.exe", "-cu"]

# Python reads and writes text as UTF-8, as it does off Windows.

export PYTHONUTF8 := "1"
by := "uv run --quiet --project tools by"

# The CPU the `search` profile builds for: a Cargo profile cannot set it (architecture §18).
# Off Apple silicon, this machine's own.

search_cpu := if os() == "macos" { if arch() == "aarch64" { "-C target-cpu=apple-m4" } else { "-C target-cpu=native" } } else { "-C target-cpu=native" }
campaign_cpu := "-C target-cpu=" + env_var_or_default("BERYL_SEARCH_CPU", "native")

# Low priority for long compute: utility QoS, under which macOS gives interactive work and
# checks the CPU first. `nice` does not: beside nice'd work a check ran as slowly as beside
# work at full priority. Windows has neither: `by low` starts the work at idle priority.

by_anywhere := "uv run --quiet --project " + quote(justfile_directory() / "tools") + " by"

low := if os() == "windows" { by_anywhere + " low --" } else if os() == "macos" { "env BERYL_LOW_PRIORITY=1 taskpolicy -c utility" } else { "env BERYL_LOW_PRIORITY=1 nice -n 10" }

# Ignite already schedules these measurements. An idle-priority process can be starved
# even when Ignite has reserved cores for it.
measure_priority := if env_var_or_default("IGNITE_CORES", "") == "" { low } else { "" }

# Low priority, kept awake, for a blunder hunt that runs for hours.

awake := if os() == "windows" { by_anywhere + " low --awake --" } else if os() == "macos" { "caffeinate -i env BERYL_LOW_PRIORITY=1 taskpolicy -c utility nice -n 10" } else { "env BERYL_LOW_PRIORITY=1 nice -n 10" }
campaign_awake := if os() == "windows" { awake } else if os() == "macos" { "caffeinate -i" } else { "" }

default:
    @just --list --unsorted

# Launch the native desktop app (agents use `smoke`)
[group('app')]
dev *args:
    {{ by }} dev "$@"

# Start a host and guest at a shared local table (--headless for agents)
[group('app')]
table-pair *args:
    {{ by }} table-pair "$@"

# Build the native app and check its headless start screen (--no-build)
[group('app')]
smoke *args:
    {{ by }} smoke "$@"

# The client's commands (docs/beryl-3d.md): `just client` lists them, `just client <command> --help` explains one
[group('app')]
client *args:
    @{{ by }} client "$@"

# Install the native phone build toolchains
[group('app')]
mobile-setup *args:
    {{ by }} mobile-setup "$@"

# Install what cross-building the client for Windows needs: Rust target, cargo-xwin, LLVM, the SDK
[group('app')]
windows-setup:
    {{ by }} windows-setup

# Build the debug iOS app, boot the Beryl iPhone simulator and launch it there (--no-build)
[group('app')]
ios *args:
    {{ by }} ios "$@"

# Replay a recording headlessly in the native iOS Simulator app
[group('app')]
ios-smoke *args:
    {{ by }} ios-smoke "$@"

# Build the release iOS app and install it on the paired iPhone or iPad when asked (--iphone, --ipad)
[group('app')]
ios-device *args:
    {{ by }} ios-device "$@"

# Build the debug Android app, start the Beryl emulator and launch it there (--no-build)
[group('app')]
android *args:
    {{ by }} android "$@"

# Replay a recording headlessly in the native Android emulator app
[group('app')]
android-smoke *args:
    {{ by }} android-smoke "$@"

# Pull bug reports from a booted simulator and running emulator (--device for paired iPhone; or ZIP path)
[group('app')]
mobile-bugs *args:
    {{ by }} mobile-bugs "$@"

# Arena recordings indexed into ~/arena as a UI reference: list, index, find, film, cards or card
video *args:
    {{ by }} video "$@"

# The app's bug reports: list, import a ZIP, file tickets, or mark done
[group('app')]
bugs *args:
    {{ by }} bugs "$@"

# File what players send as tickets: reports (new bug reports), crashes (new Sentry issues), own (mark this install)
[group('app')]
intake *args:
    {{ by }} intake "$@"

# Deploy the intake Worker and its bucket to Cloudflare: deploy [--dry-run], status
[group('app')]
worker *args:
    {{ by }} worker "$@"

# Publish the app: nightly, promote, hold, unhold, rollback, public, status, check-secrets
[group('app')]
publish *args:
    {{ by }} publish "$@"

# Create or update the PostHog dashboard and insights: sync [--dry-run], check
[group('app')]
dashboards *args:
    {{ by }} dashboards "$@"

# Package the native release app for macOS or Windows (--target windows cross-builds on Linux or macOS)
[group('app')]
bundle *args:
    {{ by }} bundle "$@"

# Time benchmarks under the search profile (cargo bench flags; --force). Use --counts for instruction counts.
[group('bench')]
bench *args:
    {{ by }} bench "$@"

# The scale rehearsal: build cloned cards in the set crates and time the compiler (--assert)
[group('bench')]
scale *args:
    {{ by }} scale "$@"

# Ignite grants fleet metrics a batch slot. Keep its priority so the round can
# finish even when the machine has no idle cores.
efficiency_priority := if env_var_or_default("IGNITE_CORES", "") == "" { low } else { "" }

# Where agent time, CPU and tokens go, per ticket (ingest [--rebuild], sql '<query>', coverage; --json, --no-ingest; serve runs at normal priority)
[group('bench')]
efficiency *args:
    @{{ if args =~ '^serve( |$)' { "" } else { efficiency_priority } }} uv run --quiet --no-dev --project efficiency beryl-efficiency "$@"

# Model trials: compare two models on copies of real tickets (new, candidates, pair, grade, review, report; see the model-trial skill)
[group('bench')]
model-trial *args:
    {{ by }} model-trial "$@"

# Gungraun instruction counts in the Lima VM (cargo bench flags; default -p beryl_bench --bench '*_counts')
[group('bench')]
bench-count *args:
    {{ by }} bench-count "$@"

# Fail when the rollout benchmark's instruction count rises past its bar, or with --family <name> a family's present cost past its ratio (count-gate.toml)
[group('bench')]
count-gate *args:
    {{ by }} count-gate "$@"

# The tools a card is written with: brief <name> prints the packet it is written from, new <name> starts its
# file, check <name> [--no-oracles] builds it, plays its scenarios in Beryl, XMage and Forge and diffs its
# rendered text, render <name>...|--all diffs rendered text against Oracle text, path <name> its file,
# header <name>|--all rewrites its file's generated header from the card store, diverge <name> <scenario>
# <xmage|forge> --cr <rule> --reason <text> records an oracle's own fault when the other oracle agrees,
# rulings <name> [--add] shows rulings and their ledger entries and can add drafts
[group('data')]
card command *args:
    {{ by }} card "$@"

# List a set's first printings or plan its unwritten cards (plan <code> [--beads])
[group('data')]
set command code *args:
    {{ by }} set "$@"

# Build the card store from Scryfall's bulk data (--refresh)
[group('data')]
cards *args:
    {{ by }} cards "$@"

# Count the mechanics in Forge's scripts that the vocabulary lacks, by pool cards blocked (--top N)
[group('data')]
census *args:
    {{ by }} census "$@"

# Hold every Comprehensive Rules link and quotation in the tree to the rules page (network; --refresh)
[group('data')]
citations *args:
    {{ by }} citations "$@"

# Derive Arena's values and write docs/ui-conventions.md from data/ (--check)
[group('data')]
conventions *args:
    {{ by }} conventions "$@"

# Transcode the client's music and sounds from the staged CC0 packs into data/audio/assets (--check)
[group('data')]
audio *args:
    {{ by }} audio "$@"

# Download an optional script font group into $BERYL_CACHE/fonts and data/fonts/ (e.g. ja)
[group('data')]
fonts *args:
    {{ by }} fonts "$@"

# Install Maven and JDK 21, fetch XMage and Forge at their pins and build them, in the cache
[group('oracles')]
oracle-setup:
    {{ by }} oracle-setup

# Check every card scenario against the oracles, with a JSON summary (card names for just those)
[group('oracles')]
oracle *cards:
    {{ by }} oracle "$@"

# Run one XMage test class and one Forge sim game (xmage or forge for just one)
[group('oracles')]
oracle-smoke *args:
    {{ by }} oracle-smoke "$@"

# The Rust workspace's tests under cargo-nextest (-p beryl_app, a name filter, other nextest flags); `ignite test` runs them as the gate does
[group('test')]
test-rust *args:
    cd engine && cargo nextest run "$@"

# Write beryl_workspace_hack's manifest, so a build of any one Rust package gives its dependencies the whole workspace's features
[group('test')]
workspace-hack:
    {{ by }} workspace-hack

# Random-game fuzzing at length (run via `ignite run --class batch -- just fuzz` so it does not starve builds): N engine games (and N/4 per keystone family), per-player and with one shared deck, then N session games with every script checked, optimized but with debug assertions on (with the fuzz tests no check runs, which are ignored)
[group('test')]
fuzz games="10000":
    cd engine && export BERYL_FUZZ_GAMES="$1" CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true && \
    cargo test --release -p beryl_search --test all -- games:: shrink:: families:: --nocapture --include-ignored && \
    cargo test --release -p beryl_session --test session fuzz:: -- --nocapture --include-ignored

# Every decision sequence from the scenarios' end positions, deeper than the fast check: one card's or all (--depth N, --nodes N per scenario), or from positions of keystone pool games (--pool [FIRST+GAMES], 16 games from seed 0 by default)
[group('test')]
exhaust *args:
    card=""; depth=6; nodes=20000; pool=""; \
    while [ $# -gt 0 ]; do case "$1" in \
        --depth) depth="$2"; shift 2 ;; \
        --nodes) nodes="$2"; shift 2 ;; \
        --pool) case "${2:-}" in *+*) pool="$2"; shift 2 ;; *) pool="0+16"; shift ;; esac ;; \
        *) card="$1"; shift ;; \
    esac; done; \
    if [ -n "$pool" ]; then test="pool_positions -- --include-ignored"; else test="every_scenario --"; fi; \
    cd engine && BERYL_EXHAUST_CARD="$card" BERYL_EXHAUST_POOL="$pool" BERYL_EXHAUST_DEPTH="$depth" BERYL_EXHAUST_NODES="$nodes" CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release -p beryl_cards --test exhaust $test --nocapture

# Freeze seeded games (--games N, --seed N), one replay (--replay FILE), or one manual-table save (--table FILE)
[group('test')]
[no-cd]
freeze-saves *args:
    cargo run --quiet --release --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- freeze-saves {{ quote(justfile_directory() / "engine" / "crates" / "beryl_session" / "tests" / "saves") }} "$@"

# Freeze a whole data folder from this build: settings, decks, games, ledger and a table save (client/crates/beryl_client/tests/folders)
[group('test')]
[no-cd]
freeze-install *args:
    cd {{ quote(justfile_directory() / "client") }} && cargo run --quiet --profile test -p beryl_client --features tools --bin beryl -- --freeze-install {{ quote(justfile_directory() / "client" / "crates" / "beryl_client" / "tests" / "folders") }} "$@"

# A seeded WU Control mirror game between two agents at low priority, as a transcript (--seed N, --out FILE)
[group('agents')]
[no-cd]
play *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- play "$@"

# An app game's transcript from the shared test-profile build; `--agent recorded` (or NAME) adds its searches from a search build at low priority (REPLAY.json, --turn N, --out FILE)
[group('agents')]
[no-cd]
review *args:
    @manifest={{ quote(justfile_directory() / "engine" / "Cargo.toml") }}; \
    case " $* " in \
      *" --agent greedy "*) search=false ;; \
      *" --agent "*) search=true ;; \
      *) search=false ;; \
    esac; \
    if $search; then \
      RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path "$manifest" -p beryl_cli_main -- review "$@"; \
    else \
      target="${CARGO_TARGET_DIR:-${manifest%/*}/target}"; \
      cargo build --locked --quiet --manifest-path "$manifest" --target-dir "$target" --profile test --workspace --exclude beryl_link_iroh --lib --bin beryl_cli; \
      binary="$target/debug/beryl_cli"; \
      if [ -f "$binary.exe" ]; then binary="$binary.exe"; fi; \
      exec "$binary" review "$@"; \
    fi

# A round robin between agents, games in parallel at low priority (--games N, --seed N, --json FILE, --check)
[group('agents')]
[no-cd]
tournament *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- tournament "$@"

# A paired match against the champion (--vs NAME, --work 3M, --bar stronger|plausible|audit, --cap N, --seed N, --out DIR)
[group('agents')]
[no-cd]
ladder *args:
    RUSTFLAGS="{{ search_cpu }}" {{ measure_priority }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- ladder "$@"

# Play a campaign plan's stages unattended and write one report (<plan.json> [--hours N] [--smoke] [--accept-commit])
[group('agents')]
[no-cd]
campaign *args:
    commit=$(git -C {{ quote(justfile_directory()) }} rev-parse HEAD); \
    RUSTFLAGS="{{ campaign_cpu }}" {{ campaign_awake }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- campaign --commit "$commit" "$@"

# Fit rollout values to accepted paired overrides from ladder match directories
[group('agents')]
[no-cd]
fit *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- fit "$@"

# Score a small value model against the search's own estimate on ladder match directories
[group('agents')]
[no-cd]
value-test *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- value-test "$@"

# The ladder's start positions, cut from champion games at low priority: build [--games N] [--seed N] [--work 3M] [--out DIR], or sample [--count N] DIR
[group('agents')]
[no-cd]
positions *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- positions "$@"

# A challenger's differing moves over the champion's last match, re-searched (<challenger> <match-dir> --vs NAME, --recheck N, --work 3M, --games N)
[group('agents')]
[no-cd]
screen *args:
    RUSTFLAGS="{{ search_cpu }}" {{ measure_priority }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- screen "$@"

# The blunder suite against an agent, the champion by default, at low priority ([agent] --work 3M,30M, --seeds 5, --only NAME,..., --json FILE)
[group('agents')]
[no-cd]
blunders *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- blunders "$@"

# Compare paired rollouts and search branches at a blunder-suite position ([--family FAMILY] [--tree --work 3M --seed 0])
[group('agents')]
[no-cd]
why *args:
    RUSTFLAGS="{{ search_cpu }}" {{ low }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- why "$@"

# Report both blunder suites and their totals without a verdict (<challenger> --claims NAME,...|none [--vs NAME] [--out DIR] [--seeds 10] [--work 3M,30M])
[group('agents')]
[no-cd]
gate *args:
    RUSTFLAGS="{{ search_cpu }}" {{ measure_priority }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- gate "$@"

# Discover candidate blunders for later LLM review; six hours by default (--hours 6, --out DIR, --seed N, --inspect CASE.json)
[group('agents')]
[no-cd]
blunder-hunt *args:
    RUSTFLAGS="{{ search_cpu }}" {{ awake }} cargo run --quiet --profile search --manifest-path {{ quote(justfile_directory() / "engine" / "Cargo.toml") }} -p beryl_cli_main -- blunder-hunt "$@"

# Physical disk usage on macOS, counting APFS clones once (--details for individual paths)
[group('checks')]
disk-usage *args:
    @{{ by }} disk-usage "$@"

# The tools' tests
[group('test')]
test-py *args:
    cd tools && uv run --quiet pytest "$@"

# The file-event daemon's memory footprint, and whether the watchdog that restarts it is installed
[group('checks')]
fseventsd:
    {{ by }} fseventsd

# Edit one file in an Ignite build tree, run formatters, and land it (`just edit <path>`)
[group('checks')]
[no-cd]
edit *args:
    @{{ by_anywhere }} edit "$@"

# Format everything: black, rustfmt, mdformat (80 columns), the justfile
[group('checks')]
fmt:
    uv run --quiet --project tools black --quiet tools efficiency
    cd engine && uv run --quiet --project ../tools python -m beryl_tools.card_files rustfmt
    {{ by }} client fmt
    just --fmt --unstable
    git ls-files -co --exclude-standard '*.md' | grep -v -e '^.agents/' | xargs uv run --quiet --project tools mdformat
