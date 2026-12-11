//! The snapshot's tables. Each table's columns are the fields of its row struct in the parent
//! module, which a round-trip test checks. A change to a table raises [`SCHEMA_VERSION`], and a
//! snapshot of another version is extracted again rather than migrated: snapshots are cheap to
//! remake and are never kept for long.
//!
//! Every table keeps its rowid, so reading returns rows in the order they were written.

/// The version of [`SCHEMA`], held in `meta.schema_version`.
pub const SCHEMA_VERSION: i64 = 1;

/// The tables, created in a new file by `Snapshot::write`.
pub const SCHEMA: &str = r"
CREATE TABLE meta (
  schema_version INTEGER NOT NULL,
  window_from TEXT NOT NULL,       -- start of the measured window
  window_to TEXT NOT NULL,
  warmup_from TEXT NOT NULL,       -- start of the warm-up days before the window
  ignite_commit TEXT NOT NULL,     -- the Ignite commit in force at window_to
  repository_commit TEXT NOT NULL, -- the staging commit at window_to
  extracted TEXT NOT NULL
);

CREATE TABLE machines (
  name TEXT NOT NULL,
  os TEXT NOT NULL,
  physical_cores INTEGER NOT NULL,
  logical_cores INTEGER NOT NULL,
  memory_mb INTEGER NOT NULL,
  speed REAL NOT NULL,             -- relative speed, ignite_core::machine_speed
  tip_build_cores INTEGER NOT NULL,
  worker_slots INTEGER NOT NULL,   -- the most running workers seen
  tree_slots INTEGER NOT NULL,
  kind TEXT NOT NULL,              -- fleet|cloud
  first TEXT,                      -- a cloud container's first and last record
  last TEXT
);

CREATE TABLE machine_states (      -- from fleet_changes
  machine TEXT NOT NULL,
  state TEXT NOT NULL,             -- active|checks-only|off
  began TEXT NOT NULL,
  ended TEXT
);

CREATE TABLE outside_load (        -- machine_snapshots, reduced
  machine TEXT NOT NULL,
  at TEXT NOT NULL,
  outside_cores REAL NOT NULL,
  cpu_percent REAL NOT NULL,
  idle_workers INTEGER NOT NULL,
  working_workers INTEGER NOT NULL,
  ready_tickets INTEGER NOT NULL
);

CREATE TABLE tickets (
  id TEXT NOT NULL,
  parent TEXT,
  epic TEXT,                       -- the root epic
  labels TEXT NOT NULL,            -- JSON list
  priority INTEGER NOT NULL,
  kind TEXT NOT NULL,
  created TEXT NOT NULL,
  closed TEXT,
  estimate_minutes REAL,
  product INTEGER NOT NULL,        -- by the [classify] rules
  commits TEXT NOT NULL,           -- JSON list of landed commits
  files TEXT NOT NULL,             -- JSON list of the files they changed
  areas TEXT NOT NULL              -- JSON list of those files' areas
);

CREATE TABLE allocations (         -- an epic's allocation from `at` on, from history
  epic TEXT NOT NULL,
  at TEXT NOT NULL,
  allocation REAL NOT NULL
);

CREATE TABLE edges (
  ticket TEXT NOT NULL,
  depends_on TEXT NOT NULL
);

CREATE TABLE claims (
  ticket TEXT NOT NULL,
  session TEXT NOT NULL,
  machine TEXT NOT NULL,
  provider TEXT NOT NULL,
  claimed TEXT NOT NULL,
  ended TEXT,
  how TEXT NOT NULL                -- landed|released|closed|stopped|open
);

CREATE TABLE commands (            -- records in the window
  id INTEGER NOT NULL,
  machine TEXT NOT NULL,
  ticket TEXT,
  session TEXT,
  tree TEXT,
  verb TEXT NOT NULL,
  class TEXT NOT NULL,
  family TEXT,
  started TEXT NOT NULL,           -- at - wall_s
  queued_s REAL NOT NULL,
  wall_s REAL NOT NULL,
  cpu_s REAL NOT NULL,
  instructions REAL,
  peak_mb INTEGER NOT NULL,
  outcome TEXT,
  commit_sha TEXT
);

CREATE TABLE failures (            -- failed results joined to their command
  command INTEGER NOT NULL,
  check_name TEXT NOT NULL,
  family TEXT NOT NULL,
  platform TEXT,
  flaky INTEGER NOT NULL           -- the immediate rerun passed
);

CREATE TABLE builds (              -- per build command, from compile_units
  command INTEGER NOT NULL,
  units INTEGER NOT NULL,
  rebuilt INTEGER NOT NULL,
  rebuilt_cpu_s REAL NOT NULL,
  total_cpu_s REAL NOT NULL
);

CREATE TABLE tips (
  commit_sha TEXT NOT NULL,
  seen TEXT NOT NULL,
  verified TEXT,
  state TEXT NOT NULL
);

CREATE TABLE tip_rounds (
  id INTEGER NOT NULL,
  commit_sha TEXT NOT NULL,
  machine TEXT NOT NULL,
  at TEXT NOT NULL,
  wall_s REAL NOT NULL,
  ran INTEGER NOT NULL,
  cached INTEGER NOT NULL,
  checks_s REAL NOT NULL,
  listing_s REAL NOT NULL,
  building_s REAL NOT NULL,
  waiting_s REAL NOT NULL
);

CREATE TABLE tip_round_spans (
  round INTEGER NOT NULL,
  family TEXT NOT NULL,
  phase TEXT NOT NULL,
  start_s REAL NOT NULL,
  end_s REAL NOT NULL
);

CREATE TABLE tip_costs (
  commit_sha TEXT NOT NULL,
  family TEXT NOT NULL,
  claim_seconds REAL NOT NULL,
  costs TEXT NOT NULL,             -- JSON object of check name to CPU seconds
  at TEXT NOT NULL
);

CREATE TABLE regressions (
  check_name TEXT NOT NULL,
  ticket TEXT NOT NULL,
  first_bad TEXT NOT NULL,
  last_good TEXT NOT NULL,
  state TEXT NOT NULL,
  platform TEXT,
  culprit_ticket TEXT,
  created TEXT,                    -- the regression ticket's created and closed times
  closed TEXT
);

CREATE TABLE fix_outcomes (        -- check_fix_outcomes
  check_name TEXT NOT NULL,
  ticket TEXT NOT NULL,
  at TEXT NOT NULL,
  outcome TEXT NOT NULL,           -- product|test-only|none
  source TEXT NOT NULL,            -- regression|flaky
  first_bad TEXT,
  fixing_commit TEXT
);

CREATE TABLE reverts (             -- landing_recoveries
  culprit TEXT NOT NULL,
  revert TEXT NOT NULL,
  check_name TEXT,
  reason TEXT NOT NULL,            -- the reverted ticket's outcome
  at TEXT NOT NULL
);

CREATE TABLE emergencies (         -- emergency_history
  seq INTEGER NOT NULL,
  at TEXT NOT NULL,
  kind TEXT NOT NULL,
  ticket TEXT,
  session TEXT
);

CREATE TABLE checks (
  name TEXT NOT NULL,
  family TEXT NOT NULL,
  kind TEXT NOT NULL,              -- regression|exploration
  platform TEXT,
  state TEXT NOT NULL,             -- at warmup_from
  median_cost REAL,
  unit TEXT NOT NULL,              -- instructions (billions)|cpu_s
  protected INTEGER NOT NULL
);

CREATE TABLE check_areas (         -- check_stats; no check_name = sums over never-failed checks
  check_name TEXT,
  family TEXT NOT NULL,
  area TEXT NOT NULL,
  runs INTEGER NOT NULL,
  failures INTEGER NOT NULL,
  checks INTEGER NOT NULL
);

CREATE TABLE check_days (          -- check_run_days
  day TEXT NOT NULL,
  check_name TEXT NOT NULL,
  stage TEXT NOT NULL,
  runs INTEGER NOT NULL,
  failures INTEGER NOT NULL,
  cpu_s REAL NOT NULL
);

CREATE TABLE check_states (        -- check_state_changes
  check_name TEXT NOT NULL,
  state TEXT NOT NULL,
  previous TEXT NOT NULL,
  at TEXT NOT NULL
);

CREATE TABLE flakes (
  check_name TEXT NOT NULL,
  commit_sha TEXT NOT NULL,
  machine TEXT NOT NULL,
  at TEXT NOT NULL
);

CREATE TABLE explore (
  family TEXT NOT NULL,
  day TEXT NOT NULL,
  bugs INTEGER NOT NULL,
  instructions REAL NOT NULL
);

CREATE TABLE manifests (           -- configuration text at the warm-up's start and at window_to
  moment TEXT NOT NULL,            -- warmup|to
  commit_sha TEXT NOT NULL,
  path TEXT NOT NULL,
  text TEXT NOT NULL
);
";
