//! One row struct per table of the hub's database, with the columns as they are stored: text
//! for IDs, times (RFC 3339) and JSON, integers and reals for numbers. Converting to the
//! protocol's types is the job of each table's module.

crate::tables! {
    Ticket = "tickets" {
        id: String,
        parent: Option<String>,
        next_child: i64,
        title: String,
        body: String,
        acceptance: String,
        design: String,
        notes: String,
        r#type: String,
        status: String,
        priority: i64,
        assignee: Option<String>,
        last: i64,
        /// JSON array of strings.
        labels: String,
        /// JSON object.
        metadata: String,
        defer_until: Option<String>,
        close_reason: Option<String>,
        created_at: String,
        created_by: String,
        updated_at: String,
        closed_at: Option<String>,
        version: i64,
        workers: Option<i64>,
        max_workers: Option<i64>,
        cores: Option<f64>,
        machine: Option<String>,
        session: Option<String>,
        tree: Option<String>,
        claimed_at: Option<String>,
        landed_at: Option<String>,
        /// JSON: commits, files, note.
        landed: Option<String>,
        /// JSON: rule, subject, unit, amount.
        saving: Option<String>,
        /// Retired column kept for the schema and migrated to pins.
        owner: Option<String>,
        needs_os: Option<String>,
        fallback: bool,
        every_hours: Option<i64>,
        /// The provider chosen for the ticket's current claim.
        provider: Option<String>,
        estimate_minutes: Option<i64>,
        unfiled_minutes: Option<i64>,
        allocation: Option<i64>,
    }

    FleetChange = "fleet_changes" {
        seq: i64,
        at: String,
        actor: String,
        summary: String,
        /// JSON: the fleet settings after the change.
        settings: String,
    }

    ProviderUsage = "provider_usage" {
        provider: String,
        at: String,
        machine: String,
        status: String,
        label: Option<String>,
        percent_used: Option<f64>,
        resets_at: Option<String>,
        note: Option<String>,
    }

    MachineSnapshot = "machine_snapshots" {
        machine: String,
        at: String,
        free_disk_gib: Option<i64>,
        reclaimable_bytes: Option<i64>,
        reclaimable_measured_at: Option<String>,
        next_ticket: Option<String>,
        next_ticket_disk_gib: Option<i64>,
        start_block: Option<String>,
        start_reason: Option<String>,
        cpu_percent: Option<i64>,
        queued_cores: i64,
        swap_used_mb: Option<i64>,
        idle_workers: i64,
        working_workers: i64,
        stalled_workers: i64,
        down_workers: i64,
        ready_tickets: i64,
        capacity: Option<String>,
        last_disk_cleanup_at: Option<String>,
        active_memory_pressure: Option<i64>,
        fseventsd_rss_mib: Option<i64>,
        state_free_bytes: Option<i64>,
    }

    MachineTreeVolumes = "machine_tree_volumes" {
        machine: String,
        observed_at: String,
        volumes: String,
    }

    PlacementDeferral = "placement_deferrals" { ticket: String, first_at: String }

    Edge = "edges" { src: String, dst: String, kind: String, external: i64 }

    Comment = "comments" {
        ticket: String,
        n: i64,
        author: String,
        at: String,
        text: String,
        legacy_id: Option<String>,
    }

    History = "history" { ticket: String, seq: i64, actor: String, at: String, change: String }

    Lease = "leases" {
        name: String,
        holder: String,
        machine: String,
        expires_at: String,
        payload: String,
        waiters: String,
    }

    Alias = "aliases" { alias: String, id: String }

    Machine = "machines" {
        id: String,
        name: String,
        os: String,
        cores: i64,
        memory_mb: i64,
        families: String,
        version: String,
        last_seen: String,
        cli_apps: String,
        replaced_by: Option<String>,
    }

    Worker = "workers" {
        machine: String,
        session: String,
        app: String,
        role: String,
        state: String,
        ticket: Option<String>,
        files: String,
        command: Option<String>,
        command_since: Option<String>,
        command_running: bool,
        state_since: Option<String>,
        last_running_at: Option<String>,
    }

    Reservation = "reservations" {
        ticket: String,
        machine: String,
        session: String,
        expires_at: String,
        code: String,
        after_landing: Option<String>,
        provider: Option<String>,
        master_blocker: bool,
        manual: bool,
        launched_at: Option<String>,
        waited_for_cap: bool,
    }

    /// A machine's latest `POST /next`: the `MachineFree` it sent as JSON, and the answer.
    MachineAsk = "machine_asks" { machine: String, at: String, free: String, answer: String, no_ticket_reason: Option<String> }

    Handoff = "handoffs" { seq: i64, machine: String, ticket: String, kind: String, at: String }

    /// A machine's ID, or `*` for every machine.
    Pause = "pauses" { machine: String, at: String }

    CachedResult = "results" {
        check_name: String,
        hash: String,
        /// Empty for a portable check.
        platform: String,
        outcome: String,
        machine: String,
        record: i64,
        at: String,
        last_lookup: String,
        output: Option<String>,
    }

    Check = "checks" {
        name: String,
        family: String,
        kind: String,
        state: String,
        check_group: String,
    }

    CheckStat = "check_stats" {
        check_name: String,
        area: String,
        runs: i64,
        failures: i64,
        /// The day of the last write, in days since the Unix epoch (UTC).
        day: i64,
        /// `runs` and `failures` at the start of `day`.
        day_runs: i64,
        day_failures: i64,
    }

    CheckCost = "check_costs" {
        check_name: String,
        /// JSON: the last 20 costs.
        costs: String,
        median: Option<f64>,
        unit: String,
        /// The day of the last write, and `median` and `unit` at its start.
        day: i64,
        day_median: Option<f64>,
        day_unit: Option<String>,
    }

    Flaky = "flaky" {
        check_name: String,
        hash: String,
        commit_sha: String,
        machine: String,
        at: String,
        always: i64,
        command: String,
        output: String,
        /// The ticket filed for this record; a filed record no longer counts.
        filed: Option<String>,
        /// 1 when the failed try was ended by a signal or a cancellation; such a record counts
        /// toward nothing.
        interrupted: i64,
        /// How many checks failed on the first try of the command.
        failed_in_command: i64,
    }

    Regression = "regressions" {
        check_name: String,
        ticket: String,
        first_bad: String,
        last_good: String,
        state: String,
        /// Empty for portable checks and null for a historical regression.
        platform: Option<String>,
        culprit_ticket: Option<String>,
        failure_output: Option<String>,
        /// The reporting machine and baseline report awaiting historical attribution, as JSON.
        landing_attribution: Option<String>,
    }

    Tip = "tips" {
        commit_sha: String,
        seen: String,
        verified: Option<String>,
        state: String,
        /// JSON: the result keys that passed for open regressions.
        regression_passes: Option<String>,
        /// JSON: the check keys and commits of a failed tip.
        failure: Option<String>,
        /// JSON: the failed result keys reported by required batches during verification.
        observed_failures: Option<String>,
        /// JSON: open regression checks confirmed absent by a successful authoritative listing.
        regression_absences: Option<String>,
    }

    TipClaim = "tip_claims" {
        commit_sha: String,
        family: String,
        batch: i64,
        machine: String,
        expires_at: String,
    }

    Record = "records" {
        id: i64,
        machine: String,
        ticket: Option<String>,
        session: Option<String>,
        tree: Option<String>,
        verb: String,
        class: String,
        family: Option<String>,
        queued_s: f64,
        wall_s: f64,
        cpu_s: f64,
        instructions: Option<f64>,
        peak_mb: i64,
        outcome: Option<String>,
        commit_sha: Option<String>,
        ignite: String,
        at: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        bytes_freed: Option<i64>,
        /// JSON text in SQLite, decoded for the exported record.
        #[serde(skip_serializing_if = "Option::is_none")]
        disk: Option<ignite_core::protocol::hub::DiskObservation>,
    }

    CompileUnit = "compile_units" {
        record: i64,
        crate_name: String,
        mode: String,
        instructions: Option<f64>,
        cpu_s: f64,
        rebuilt: i64,
        hash_changed: Option<i64>,
    }

    Finding = "findings" {
        rule: String,
        subject: String,
        unit: String,
        cost: f64,
        saving: f64,
        ticket: Option<String>,
        closed_at: Option<String>,
    }

    Explore = "explore" { family: String, day: String, bugs: i64, instructions: f64 }

    Rebuild = "rebuilds" {
        name: String,
        commit_sha: String,
        instructions: f64,
        /// JSON: instructions by crate.
        crates: String,
    }

    RejectedCommand = "rejected_commands" {
        id: i64,
        machine: String,
        session: Option<String>,
        ticket: Option<String>,
        verb: String,
        /// JSON array of strings.
        args: String,
        kind: String,
        suggestion: Option<String>,
        at: String,
    }

    /// A check switched on or off by hand.
    CheckStateChange = "check_state_changes" {
        id: i64,
        check_name: String,
        state: String,
        previous: String,
        actor: String,
        machine: String,
        note: String,
        ticket: Option<String>,
        at: String,
    }

    /// A check family's listing, by family and listing hash, as one machine made it.
    Listing = "listings" {
        family: String,
        hash: String,
        /// The text of a listing stored before `digest` existed; empty when `digest` is set.
        listing: String,
        machine: String,
        at: String,
        /// The SHA-256 of the text in `listing_texts`.
        digest: Option<String>,
    }

    /// A listing's text, stored once under its SHA-256.
    ListingText = "listing_texts" {
        digest: String,
        listing: String,
    }

    /// A verdict, by tree, base and gate settings, as the machine that passed the gate sent it.
    Verdict = "verdicts" {
        tree: String,
        base: String,
        settings: String,
        verdict: String,
        passed_at: String,
    }

    /// The check costs a tip round cuts one family's batches by, frozen at the first request.
    TipCostRow = "tip_costs" {
        commit_sha: String,
        family: String,
        claim_seconds: f64,
        /// JSON object of check name to CPU seconds.
        costs: String,
        at: String,
    }

    /// One finished tip verification round and where its time went, in seconds.
    TipRoundRow = "tip_rounds" {
        id: i64,
        commit_sha: String,
        machine: String,
        at: String,
        wall_s: f64,
        ran: i64,
        cached: i64,
        checks_s: f64,
        listing_s: f64,
        building_s: f64,
        waiting_s: f64,
        /// JSON `RoundBudget`, NULL from a daemon built before the tip budget.
        budget: Option<String>,
        /// Listing with nothing else running, NULL from a daemon built before it was measured.
        listing_alone_s: Option<f64>,
        /// Time the machine spent suspended, NULL when the daemon did not measure it.
        sleep_s: Option<f64>,
        /// A bounded JSON array of exact initial decisions from the daemon.
        decisions: Option<String>,
    }

    /// One interval of one family's phase in a tip round, in seconds from the round's start.
    TipRoundSpanRow = "tip_round_spans" {
        /// The `tip_rounds` row.
        round: i64,
        family: String,
        /// `waiting`, `listing`, `building`, `checksbefore` or `checksafter`.
        phase: String,
        start_s: f64,
        end_s: f64,
    }

    /// A check a landing found failing at a tip, which tip verification had missed.
    TipMiss = "tip_misses" {
        check_name: String,
        family: String,
        tip: String,
        /// The diagnosis recorded on the regression ticket.
        kind: String,
        reason: String,
        ticket: String,
        at: String,
    }

    /// A release candidate run's verdict for one commit on one platform, from the retired
    /// `ignite candidate` verb. Nothing reads or writes the table any more. It is kept because
    /// dropping it would be a breaking migration, and an older hub that a rollback restores
    /// would then refuse the database.
    Candidate = "candidates" {
        commit_sha: String,
        /// `macos`, `windows` or `linux`.
        platform: String,
        /// `pass`, `fail` or `incomplete`.
        outcome: String,
        /// JSON array of the failing checks.
        failing: String,
        /// JSON array of the checks skipped as switched off for flakiness.
        skipped: String,
        /// JSON array of the families and checks left without a result.
        missing: String,
        machine: String,
        /// NULL from a daemon built before it sent the start.
        started: Option<String>,
        finished: String,
        /// JSON `CandidateSizeReport`, NULL until a release build posts one.
        size_report: Option<String>,
    }

    /// A check's outcome at one ticket close, keyed by the close's history position.
    CheckFixOutcome = "check_fix_outcomes" {
        close_seq: i64,
        check_name: String,
        ticket: String,
        at: String,
        outcome: String,
        source: String,
        first_bad: Option<String>,
        fixing_commit: Option<String>,
        failure_output: Option<String>,
        remedy_ticket: Option<String>,
    }

    /// Each class's rate of check commands for one day, in billions of instructions per second.
    ClassRate = "class_rates" { day: String, class: String, rate: Option<f64> }

    /// `kind` is the export table the row came from, NULL for a header or a findings report.
    Metric = "metrics" {
        machine: String, source: String, data: String, at: String, kind: Option<String>,
        ingest_id: Option<i64>,
    }

    /// One ticket window's time and dollar segments, as a machine posted them.
    TicketSpend = "ticket_spend" { machine: String, window: String, ticket: String, start: String, end: String, data: String, at: String }

    /// The latest title a Claude desktop session reported.
    SessionTitle = "session_titles" { session: String, title: String, updated_at: String }

    /// One counted release of a ticket (see `releases`).
    TicketRelease = "ticket_releases" { ticket: String, n: i64, session: String, cause: String, note: String, at: String }

    /// One change in the feed's journal, which keeps only the most recent positions.
    FeedChange = "feed" { id: i64, seq: i64, kind: String, ticket: Option<String>, name: Option<String> }

    /// One line of a CLI worker's transcript digest.
    TranscriptLine = "transcript_lines" {
        seq: i64,
        machine: String,
        session: String,
        ticket: Option<String>,
        turn: i64,
        line_index: i64,
        kind: String,
        text: String,
        at: Option<String>,
        stored_at: String,
        call_index: Option<i64>,
    }

    /// The model and reasoning effort of a CLI session with a transcript.
    TranscriptSession = "transcript_sessions" {
        session: String,
        model: Option<String>,
        effort: Option<String>,
        updated_at: String,
    }

    /// One image attached to a ticket; the file is on disk under `sha256`.
    Attachment = "attachments" {
        ticket: String,
        name: String,
        sha256: String,
        media_type: String,
        bytes: i64,
        width: i64,
        height: i64,
        caption: Option<String>,
        created_at: String,
        created_by: String,
        removed_at: Option<String>,
    }

    /// One run of a dashboard action button.
    ActionRun = "action_runs" {
        id: i64,
        action: String,
        machine: String,
        requested_by: String,
        requested_at: String,
        state: String,
        delivered_at: Option<String>,
        updated_at: String,
        commit_sha: Option<String>,
        steps: String,
        finished_at: Option<String>,
        message: Option<String>,
        log: Option<String>,
        reported: i64,
    }

    /// One audited retirement of a deleted regression check.
    CheckRetirement = "check_retirements" {
        id: i64,
        check_name: String,
        ticket: String,
        commit_sha: String,
        actor: String,
        machine: String,
        note: String,
        evidence: String,
        at: String,
    }

    /// A cloud session's one-time exchange code, or a token traded for one.
    CloudToken = "cloud_tokens" {
        hash: String,
        scope: String,
        ticket: String,
        session: Option<String>,
        code: Option<String>,
        created_at: String,
        expires_at: String,
        used_at: Option<String>,
        revoked_at: Option<String>,
        digest_bytes: i64,
        bundle_bytes: i64,
        progress_at: Option<String>,
        progress_verb: Option<String>,
    }

    /// One model request's token use, reported by a cloud session.
    CloudUsage = "cloud_usage" {
        session: String,
        request: String,
        ticket: String,
        model: String,
        at: String,
        input_tokens: i64,
        output_tokens: i64,
        cache_creation_input_tokens: i64,
        cache_read_input_tokens: i64,
        stored_at: String,
    }

    /// One change to the emergency pause (see `emergency::history`).
    EmergencyHistory = "emergency_history" {
        seq: i64,
        at: String,
        kind: String,
        ticket: Option<String>,
        session: Option<String>,
        detail: String,
    }

    /// One check's stored runs on one UTC day in one stage (see `check_run_days`).
    CheckRunDay = "check_run_days" {
        day: String,
        check_name: String,
        stage: String,
        runs: i64,
        failures: i64,
        cpu_s: f64,
    }
}
