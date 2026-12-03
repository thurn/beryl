# The vizier: one role that balances the pool's work

Ignite's worker pool does three kinds of work: feature work under epics,
sustaining work (tooling, refactoring, workflow improvements and one-off
tickets), and repairs. Today the operator balances them by hand, by editing
allocation numbers. This document designs the **vizier**, a scheduled ticket
whose rounds do that balancing: they read what the fleet spent and on what,
decide what deserves workers next, and record the decisions where the operator
can read and correct them.

[`docs/ignite.md`](ignite.md) describes the machinery the vizier uses: scheduled
tickets, allocation, dispatch, the justiciar and fleet settings.

## The problem

The numbers are from the hub's records for the week ending 2026-12-03.

- **Standalone tickets starve.** Epic allocations are relative weights, and a
  ticket under no epic shares the General pool. Whatever weight that pool has,
  each newly activated epic dilutes it, so the operator re-edits numbers to get
  a standalone ticket worked. Four standalone tickets were older than 12 hours,
  the oldest 185 hours.
- **Refactoring and workflow study run on a clock.** The maintenance round and
  the delivery patrol are scheduled tickets that each land one change every four
  hours, about 74 rounds a week at the high tier, whether or not that is the
  best use of a worker at that moment. Neither may file a ticket, so neither can
  hand a second finding to the pool.
- **Nobody asks what a kind of work cost.** The pool filed 2,422 tickets in the
  week. 956 were regression tickets, 811 of them filed in error by one upkeep
  step. 175 were justiciar tickets. "Machine cygnus has not reported for an
  hour" was filed 36 times in two weeks, and each copy cost a high-tier session
  to conclude that the machine was off. The filing rule and the filing-loop
  detector now stop those two cases, but each was found by the operator reading
  the dashboard.
- **Nobody weighs prevention against repair.** The landing gate and tip
  verification spend worker time and cores to stop defects. Regressions and
  reverts spend them to repair the defects that got through. No part of the
  system compares the two costs, so no part can say that the gate is too heavy
  or too light.

Ignite's escalations do not cover this. A justiciar repairs one fault, and an
incident commander handles one emergency. The losses above are not faults: every
part works as designed, and the whole spends badly.

## What the vizier is

The vizier is a scheduled ticket with the label `vizier`, filed every two hours
at `tier:high` on any provider. Each copy is one **round**. A round decides and
delegates: it changes shares, orders and closes tickets, files work for the
pool, and rewrites one page of notes. It lands no code, so a round takes minutes
and the next survey is never stuck behind a long change.

The vizier serves one goal: product features delivered with high-quality code,
at a pace the system can sustain. It spends on tooling, refactoring and workflow
only where that spending buys delivered features later, and it says so in
numbers.

A round does these steps in order:

1. **Read.** The page the last round left (the scheduled ticket's notes), the
   operator's comments on the scheduled ticket since then, and `ignite ledger`.
2. **Take orders.** Fold each new comment into the page's standing orders, act
   on any comment that reverses an earlier action, and reply to it with what
   changed.
3. **Run the check-backs that are due.** Each earlier decision that predicted a
   result names a date and a measure. The round reads the measure from the
   ledger and keeps, reverts or extends the decision.
4. **Judge the standalone tickets** by [the 12-hour rule](#the-12-hour-rule).
5. **Set the sustaining share** for the next two hours.
6. **Find the largest losses** in the ledger and act on those worth acting on:
   file a ticket, file a copy of a playbook, declare an investment, change a
   build-slot setting, or record what it would change but may not.
7. **Rewrite the page.**

Rounds run on different models, so a round does not reverse the previous round's
decision unless it has evidence the previous round lacked, and it records that
evidence beside the reversal.

## Authority

| The vizier may                                                         | The vizier may not                                                   |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------- |
| File tickets for the pool, and copies of playbooks                     | Write or land code                                                   |
| Order standalone tickets with their ticket allocation                  | Change an epic's weight, worker cap or parked state                  |
| Close a standalone ticket under the 12-hour rule, and close duplicates | Move a ticket under a parked epic, or create an epic to hold tickets |
| Set the sustaining share inside the operator's band                    | Change the band                                                      |
| Declare an investment, at most two at once                             | Change provider shares, usage stops or the cloud policy              |
| Change a machine's tree space and tree ceiling (its build slots)       | Change a machine's state, or switch off or delete a check            |
| File one ticket that moves one quality dial one step                   | Add or remove a stage of the workflow                                |
| Keep one proposal open for the operator                                | Do anything the root `AGENTS.md` reserves for the operator           |

Where the vizier thinks a setting in the right-hand column is wrong, it writes
the change it would make, with the numbers, under "Outside my authority" on its
page, or makes it the subject of its proposal.

Every setting the vizier changes is recorded on the page with the value before
and after, the measurement it was based on, and a check-back. The worker ceiling
is derived from a machine's cores and is not a setting, so a ceiling that binds
is a finding for a ticket.

## The sustaining share

The **sustaining share** is the percentage of workers given to the General pool:
every ticket under no epic, including improvement tickets, the vizier's tickets
and the operator's own one-off tickets. It replaces two things: the General
pool's weight, and the fixed 15% to 30% of hand-offs that improvement tickets
were guaranteed. Epic weights divide the remaining workers exactly as before.

- The share is a percentage, not a weight, so activating another epic no longer
  dilutes standalone work.
- The operator sets a band on the Pool page. It starts at 10% to 35%, with the
  share at 20%. The vizier moves the share inside the band with
  `ignite fleet sustaining --percent <n>`. The hub refuses a value outside the
  band, and accepts a new band only from the dashboard.
- Dispatch counts, across the fleet, the workers `W` that hold work chosen by
  allocation, and the workers `S` among them that hold General pool tickets. The
  General pool is tried before every epic when one more worker would keep it at
  or under its share, `(S + 1) × 100 ≤ percent × (W + 1)`, and after every epic
  otherwise. So an empty or unusable sustaining queue gives its slots to epics,
  and an epic queue that cannot use a slot gives it to sustaining work.
- Justiciar tickets, regressions, saved finished work and investments go ahead
  of both, as they do now, and are not counted in `W` or `S`.
- A source of automatic tickets that the operator gave its own weight, or parked
  with a zero, keeps that setting.

The floor of the band is what keeps standalone work moving when the vizier is
quiet or cannot run.

## Investments

Sometimes the pool would deliver features sooner by first fixing something in
the workflow. An **investment** is how the vizier puts such a ticket ahead of
feature work, on its own judgement and without asking.

- `ignite ticket invest <ticket> --hours <n> --payback "<text>"` marks a ticket.
  The payback states the saving the vizier expects, in product ticket-hours or
  dollars a week, and how it will be measured.
- An invested ticket is offered after regressions and before all other work, for
  at most 24 hours (12 by default). When the time ends, the hub removes the mark
  with a comment and the ticket returns to its place in its pool.
- At most two investments are live at once. The hub refuses a third.
- Only a session holding a `vizier` ticket, or the operator on the dashboard,
  can declare one. `ignite ticket invest <ticket> --end` ends one early.
- Each investment gets a check-back on the page. A later round measures the
  payback from the ledger and records whether it arrived.
- The vizier's own rounds are offered at the same place in the order, so a round
  never waits behind feature work.

## Playbooks

The maintenance round and the delivery patrol hold methods worth keeping: a
rotation of four refactoring themes with a list of candidates, and a way of
tracing one loss of delivered work to the decision in Ignite that allowed it.
They become **playbooks**: scheduled tickets with no interval.

- `ignite ticket update <meta-ticket> --every none` removes the interval. The
  ticket keeps its body and notes and is never copied by the clock.
- `ignite ticket copy <meta-ticket> [-m "<focus>"]` files one copy now, as the
  schedule would have, with the focus as its first comment. It refuses while a
  copy is live.
- The vizier files a copy when the ledger says that work is the best use of a
  worker: a maintenance copy when repairs cluster in one area of the code or
  sustaining workers would otherwise idle, a delivery copy when landing latency
  or promotion is the largest loss. The copy still lands one change, updates its
  playbook's notes and files no tickets.

Guides cannot hold a playbook: a guide is at most 49 lines and names nothing of
this project. `ignite guide vizier` holds the role's generic rules, and the
vizier ticket's body holds what is particular to this project.

## The ledger

`ignite ledger [--hours <n>] [--json]` prints the fleet's accounts for the last
`n` hours (24 by default) beside the last seven days. The hub computes it from
its own tables, so a round starts from one page instead of writing queries. It
has eight sections, each a few lines.

| Section      | What it shows                                                                                                                                                                      |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `mix`        | Worker-hours, dollars, tickets landed and tickets closed with nothing landed, by class: epic work, sustaining, repair, fault, and rounds of scheduled tickets                      |
| `share`      | The sustaining share and its band, the share actually held, and the live investments with their hours left                                                                         |
| `standalone` | Every open standalone ticket nobody holds: its age, whether it is ready, blocked or waits on a person, and whether its pinned machine or provider can take it now                  |
| `epics`      | Every active epic: weight, workers held, tickets ready and blocked, landings, estimated minutes left and the finish that pace projects                                             |
| `filers`     | For each kind of automatic ticket: how many were filed, how many closed with no result, and what they cost; and the open filing-loop and filing-limit tickets                      |
| `costly`     | The ten tickets that cost the most dollars, and the ten released most often                                                                                                        |
| `quality`    | Prevention cost (time in landing gates, cores in tip verification), escape cost (regressions per 100 landings, the repair cost of each, reverts, hours `master` lagged), and waste |
| `capacity`   | Per machine: workers working and idle, build slots, and the commonest reasons no ticket could be offered; per provider: how full each plan window is and when it resets            |

A class is decided by the ticket alone. A copy of a scheduled ticket is a round.
A ticket labelled `justiciar` or `incident`, or filed by the hub, is a fault.
One labelled `regression`, `flaky`, `test-only-regression` or `count-creep` is a
repair. Any other ticket is epic work when it has an epic above it and
sustaining when it has none.

The ledger also counts the vizier itself: what its rounds cost, how many of its
closes for age were reopened by someone else, and the outcome of the tickets it
filed.

## The 12-hour rule

No ticket under no epic should stay open for 12 hours. If nothing made it worth
a worker in that time, the question is whether it is worth doing at all.

- From 8 hours old, every round gives each ready standalone ticket one of two
  verdicts. **Promote**: raise its ticket allocation so that it is next in the
  sustaining queue. **Close**: close it with the reason. "Keep waiting" is not a
  verdict.
- Close is the default. A ticket the vizier cannot argue for promoting is
  closed. A closed ticket keeps its text and anyone can reopen it.
- The vizier may move a standalone ticket under an epic only when the ticket is
  that epic's own work and the epic is active, so the move puts it in front of
  workers. It never moves a ticket under a parked epic and never creates an epic
  to hold tickets, because either would hide a stale ticket from this rule
  without anyone deciding that it matters.
- A ticket is outside the rule while it is blocked by another ticket, marked
  `needs:person`, or pinned to a machine that is off or a provider whose usage
  is held. The page lists those tickets with what each waits for.
- An epic's children are outside the rule. The ledger's `epics` section shows
  each active epic's projected finish, and the vizier reports an epic that is
  starved or stalled under "Outside my authority".

## Prevention and repair

The gate has dials that only a commit changes: the share of recent real catches
the landing gate must still run (95%), the gate's and the tip's budgets in
seconds, and which check families block a landing. The vizier compares the
ledger's prevention cost with its escape cost and may move one dial one step, in
either direction.

- One step is at most 2.5 points of the catch target, a quarter of a budget, or
  one check family's place.
- The vizier files the change as a pool ticket that states both costs. Only one
  such change is in flight at a time.
- The check-back comes after 200 landings. If escape cost rose by more than
  prevention cost fell, or prevention cost rose without escape cost falling, the
  round files the revert.
- Adding or removing a stage, such as landing without tip verification or a
  review of every ticket, is never a pool ticket. It is a proposal.

## The page, the operator's orders and proposals

The scheduled ticket's notes are the vizier's **page**, rewritten every round
and kept under 80 lines. It has fixed sections: standing orders, the share and
why, investments and check-backs, changes in flight, the last eight rounds in a
line each, tickets closed for age in the last day, playbooks, the proposal, and
"Outside my authority".

- The operator steers by commenting on the scheduled ticket. A comment is an
  order that stands until a later comment withdraws it, and it outranks the
  vizier's judgement. The next round restates it under standing orders, so the
  operator can see how it was understood.
- A comment that reverses an action, such as reopening a closed ticket, is
  carried out first.
- The vizier keeps at most one **proposal** open: a ticket labelled
  `needs:person` and `proposal` that describes one larger restructuring, with
  the observation in numbers, the change, its cost, and what the vizier does
  meanwhile. Nothing waits on it. The vizier files the next proposal only after
  the operator closes this one, and the close reason is the answer.
- Anything the root `AGENTS.md` reserves for the operator goes in a proposal:
  the count gate, a UI exception, and work that is more than 30 minutes of
  something other than writing code.

Nothing else is sent to the operator.

## What changes at the start

The vizier acts from its first round, with the authority above and no further
limit. At the same moment:

- The maintenance round and the delivery patrol lose their intervals and become
  playbooks.
- The sustaining share takes over from the General pool's weight at 20%, and the
  improvement tickets' share of hand-offs is removed.

## Failure modes this design guards against

- **The vizier is down or out of quota.** Nothing depends on a round. The share
  stays where the last round left it, never under the band's floor, and
  investments end by themselves.
- **Features are starved.** Outside a declared investment, epics keep at least
  65% of workers, and an investment is two tickets for a day at most.
- **A ticket that mattered is closed.** The page lists every close for age, a
  comment reopens it, and the ledger counts such reopenings against the vizier.
- **Stale tickets are hidden instead of judged.** Parking is not a verdict.
- **The vizier becomes a filer of noise.** Its tickets are standalone, so its
  own 12-hour rule and the sustaining share bound them, and the ledger shows
  what they cost and how they ended.
- **Rounds argue with each other.** A reversal needs new evidence.
- **A decision is never checked.** Every predicted result has a check-back that
  a later round measures from the ledger, not from the vizier's own account.

## Left out

- The vizier does not change epic weights. It reports on them.
- Provider shares and the cloud policy stay with the operator.
- There is no dashboard page for the vizier. The Pool page gains the share and
  its band, and the scheduled ticket's page shows the notes.
- No new rule for repeated automatic tickets. The filing rule, the filing-loop
  detector and the filing limit exist, and the vizier monitors what they miss.
