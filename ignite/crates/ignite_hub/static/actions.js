// The action buttons in the header's settings menu (see ignite_core::actions).
// The hub's api/actions lists the buttons, each with its newest run and how
// long each step took in its last run that succeeded. This script draws them
// into every [data-actions] section, presses a button with a POST to
// api/actions/runs, and while a run is queued or running reads the list again
// every few seconds, so the step and the progress bar follow the run in every
// open tab and on every device. The hub holds the state, so a reload or
// another device shows the same run. On the public listener api/actions
// answers 404 and the section stays hidden.
(() => {
    "use strict";

    // How often the list is read while a run is in progress.
    const POLL_MS = 3000;
    // A finished run stays in the menu for this long.
    const RECENT_MS = 6 * 60 * 60 * 1000;

    let view = null;
    // The hub's clock minus this browser's, from the last read.
    let offset = 0;
    let note = "";
    let pollTimer = 0;
    let tickTimer = 0;
    let pressing = false;

    function root() {
        return document.querySelector('meta[name="cirrus-root"]')?.content || "/";
    }

    function now() {
        return Date.now() + offset;
    }

    function esc(text) {
        return String(text).replace(
            /[&<>"']/g,
            (c) => `&#${c.charCodeAt(0)};`,
        );
    }

    function active(run) {
        return run && (run.state === "queued" || run.state === "running");
    }

    function clock(seconds) {
        const s = Math.max(0, Math.round(seconds));
        const m = Math.floor(s / 60);
        return `${m}:${String(s % 60).padStart(2, "0")}`;
    }

    function minutes(seconds) {
        const m = Math.max(1, Math.round(seconds / 60));
        return `${m} min`;
    }

    // How far along a run is, from 0 to 1, against the step lengths of the
    // last run that succeeded, and the seconds that run suggests are left.
    // Null when no run has succeeded yet.
    function estimate(button, run, at) {
        const lengths = new Map(button.estimate);
        let total = 0;
        for (const seconds of lengths.values()) total += seconds;
        if (!total) return null;
        let done = 0;
        for (const step of run.steps) {
            const expected = lengths.get(step.name) || 0;
            if (step.ended_at) {
                done += expected;
            } else {
                const took = (at - Date.parse(step.started_at)) / 1000;
                done += Math.min(took, expected);
            }
        }
        return {
            fraction: Math.min(done / total, 0.99),
            left: total - done,
        };
    }

    // The run the menu shows: one in progress, else the newest finished one
    // from the last few hours.
    function shown() {
        if (!view) return null;
        let best = null;
        for (const button of view.buttons) {
            const run = button.latest;
            if (!run) continue;
            if (active(run)) return { button, run };
            const ended = Date.parse(run.finished_at || run.requested_at);
            if (now() - ended > RECENT_MS) continue;
            if (!best || run.id > best.run.id) best = { button, run };
        }
        return best;
    }

    function status() {
        const current = shown();
        if (!current) return note ? `<p class="c-actions-note">${esc(note)}</p>` : "";
        const { button, run } = current;
        const at = now();
        const started = run.steps[0] ? Date.parse(run.steps[0].started_at) : null;
        const commit = run.commit ? ` · ${esc(run.commit.slice(0, 7))}` : "";
        let title;
        let meta;
        let bar;
        if (run.state === "queued") {
            title = `${esc(button.label)} · Waiting for ${esc(button.machine)}`;
            meta = clock((at - Date.parse(run.requested_at)) / 1000);
            bar = `<div class="c-actions-bar c-actions-bar-waiting"><span></span></div>`;
        } else if (run.state === "running") {
            const step = run.steps.at(-1)?.name || "Running";
            title = `${esc(button.label)} · ${esc(step)}`;
            const elapsed = started === null ? 0 : (at - started) / 1000;
            const guess = estimate(button, run, at);
            if (guess) {
                const left = guess.left > 30
                    ? `about ${minutes(guess.left)} left`
                    : "almost done";
                meta = `${clock(elapsed)} · ${left}${commit}`;
                bar = `<div class="c-actions-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(guess.fraction * 100)}"><span style="width:${(guess.fraction * 100).toFixed(1)}%"></span></div>`;
            } else {
                meta = `${clock(elapsed)}${commit}`;
                bar = `<div class="c-actions-bar c-actions-bar-waiting"><span></span></div>`;
            }
        } else {
            const ok = run.state === "succeeded";
            const took = started !== null && run.finished_at
                ? clock((Date.parse(run.finished_at) - started) / 1000)
                : "";
            const ago = run.finished_at
                ? `${minutes((at - Date.parse(run.finished_at)) / 1000)} ago`
                : "";
            const skipped = run.state === "skipped";
            title = `${esc(button.label)} · ${ok ? "Done" : skipped ? "Skipped" : "Failed"}`;
            const log = `<a href="${esc(root())}api/actions/runs/${run.id}/log" target="_blank" rel="noopener">Log</a>`;
            meta = [took, ago].filter(Boolean).map(esc).join(" · ") + commit + ` · ${log}`;
            const tone = ok ? "c-actions-bar-done" : skipped ? "c-actions-bar-skipped" : "c-actions-bar-failed";
            bar = `<div class="c-actions-bar ${tone}"><span style="width:100%"></span></div>`;
            if (!ok && run.message) {
                meta = `<span class="c-actions-error">${esc(run.message)}</span><br>${meta}`;
            }
        }
        return `<div class="c-actions-status"><p class="c-actions-title">${title}</p>${bar}<p class="c-actions-meta">${meta}</p>${note ? `<p class="c-actions-note">${esc(note)}</p>` : ""}</div>`;
    }

    function render() {
        const sections = document.querySelectorAll("[data-actions]");
        const badges = document.querySelectorAll("[data-actions-badge]");
        if (!view || !view.buttons.length) {
            for (const section of sections) section.hidden = true;
            for (const badge of badges) badge.hidden = true;
            return;
        }
        const busy = new Set(
            view.buttons.filter((b) => active(b.latest)).map((b) => b.machine),
        );
        const buttons = view.buttons
            .map((b) => {
                const disabled = pressing || busy.has(b.machine) ? " disabled" : "";
                return `<button type="button" class="c-settings-choice" data-action-run="${esc(b.id)}"${disabled}>${esc(b.label)}</button>`;
            })
            .join("");
        const html = `<h2 class="c-settings-label">${esc(view.heading)}</h2><div class="c-actions-buttons" style="--c-actions-count:${Math.min(view.buttons.length, 3)}">${buttons}</div>${status()}`;
        for (const section of sections) {
            section.hidden = false;
            if (section.innerHTML !== html) section.innerHTML = html;
        }
        const running = view.buttons.some((b) => active(b.latest));
        for (const badge of badges) badge.hidden = !running;
        clearInterval(tickTimer);
        tickTimer = running ? setInterval(render, 1000) : 0;
    }

    async function load() {
        clearTimeout(pollTimer);
        try {
            const response = await fetch(`${root()}api/actions`, {
                headers: { Accept: "application/json" },
                cache: "no-store",
            });
            if (!response.ok) {
                view = null;
                render();
                return;
            }
            const before = Date.now();
            view = await response.json();
            offset = Date.parse(view.now) - before;
        } catch {
            // Offline: keep what is shown and try again later.
        }
        render();
        if (view?.buttons.some((b) => active(b.latest))) {
            pollTimer = setTimeout(load, POLL_MS);
        }
    }

    async function press(id) {
        pressing = true;
        note = "";
        render();
        try {
            const response = await fetch(`${root()}api/actions/runs`, {
                method: "POST",
                headers: {
                    "Content-Type": "application/json",
                    "X-Ignite-Dashboard": "1",
                },
                body: JSON.stringify({ action: id }),
            });
            if (response.status === 401) {
                note = "Open the dashboard through Tailscale to start this.";
            } else if (!response.ok && response.status !== 409) {
                const reply = await response.json().catch(() => ({}));
                note = reply.error || `The hub answered ${response.status}.`;
            }
        } catch {
            note = "The hub could not be reached.";
        }
        pressing = false;
        await load();
    }

    document.addEventListener("click", (e) => {
        const button = e.target.closest?.("[data-action-run]");
        if (button && !button.disabled) press(button.dataset.actionRun);
    });

    // Opening the menu reads the list again, so a run started elsewhere shows.
    document.addEventListener(
        "toggle",
        (e) => {
            if (e.target.matches?.("details.c-settings") && e.target.open) load();
        },
        true,
    );

    // The header is replaced on every navigation, so the section is drawn
    // again whenever the page changes.
    new MutationObserver(() => {
        if (document.querySelector("[data-actions]:empty")) render();
    }).observe(document.body, { childList: true, subtree: true });

    load();
})();
