# The vizier: one role that balances the pool's work

Ignite's worker pool does three kinds of work: feature work under epics,
sustaining work (tooling, refactoring, workflow improvements and one-off
tickets), and repairs. Today the operator balances them by hand, by editing
allocation numbers. This document designs the **vizier**, a scheduled ticket
whose rounds do that balancing: they read what the fleet spent and on what,
decide what deserves workers next, and record the decisions where the operator
can read and correct them.

The vizier needs no new code in Ignite. It is one scheduled ticket whose body
holds its instructions, and it uses what [`docs/ignite.md`](ignite.md) already
describes: scheduled tickets, ticket allocation, improvement tickets and fleet
settings. [Tools the vizier may ask for](#tools-the-vizier-may-ask-for) lists
what was considered and left unbuilt.

## The problem

The numbers are from the hub's records for the week ending 2026-12-03.

- **Standalone tickets go stale.** A ticket under no epic shares the General
  pool, and nothing asks whether a ticket that has waited there for days is
  still worth doing. Four standalone tickets were older than 12 hours, the
  oldest 185 hours.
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
delegates: it orders and closes tickets, files work for the pool, and rewrites
one page of notes. It lands no code, so a round takes minutes and the next
survey is never stuck behind a long change.

The vizier serves one goal: product features delivered with high-quality code,
at a pace the system can sustain. It spends on tooling, refactoring and workflow
only where that spending buys delivered features later, and it says so in
numbers.

A round does these steps in order:

1. **Read.** The page the last round left (the scheduled ticket's notes), the
   operator's standing orders, and the fleet's accounts.
2. **Follow the standing orders.** They outrank the vizier's own judgement.
3. **Run the check-backs that are due.** Each earlier decision that predicted a
   result names a date and a measure. The round reads the measure from the
   accounts and keeps, reverts or extends the decision.
4. **Judge the standalone tickets** by [the 12-hour rule](#the-12-hour-rule).
5. **Find the largest losses** in the accounts and act on those worth acting on:
   file a ticket, file a round of a playbook, change a build-slot setting, or
   record what it would change but may not.
6. **Rewrite the page.**

Rounds run on different models, so a round does not reverse the previous round's
decision unless it has evidence the previous round lacked, and it records that
evidence beside the reversal.

The scheduled ticket's body is the vizier's whole instruction, its policy. The
operator changes it with the `/vizier` skill, and a change applies from the next
round with nothing to land. Where this document and the body disagree, the body
wins: this document says why the role exists and why it is shaped this way, and
the body says what a round does.

## Authority

| The vizier may                                                         | The vizier may not                                                         |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| File tickets for the pool, and rounds of playbooks                     | Write or land code                                                         |
| Order standalone tickets with their ticket allocation                  | Change an epic's weight, worker cap or parked state                        |
| Close a standalone ticket under the 12-hour rule, and close duplicates | Move a ticket under a parked epic, or create an epic to hold tickets       |
| File a measured workflow ticket as an improvement ticket               | Change the General pool's weight                                           |
| Change a machine's tree space and tree ceiling (its build slots)       | Change provider shares, usage stops, the cloud policy or a machine's state |
| File one ticket that moves one quality dial one step                   | Switch off or delete a check, or add or remove a stage of the workflow     |
| Keep one proposal open for the operator                                | Do anything the root `AGENTS.md` reserves for the operator                 |

Where the vizier thinks a setting in the right-hand column is wrong, it writes
the change it would make, with the numbers, under "Outside my authority" on its
page, or makes it the subject of its proposal.

Every setting the vizier changes is recorded on the page with the value before
and after, the measurement it was based on, and a check-back.

## The 12-hour rule

No ticket under no epic should stay open for 12 hours. If nothing made it worth
a worker in that time, the question is whether it is worth doing at all.

- From 8 hours old, every round gives each ready standalone ticket one of two
  verdicts. **Promote**: raise its ticket allocation so that it is next in the
  General pool's queue. **Close**: close it with the reason. "Keep waiting" is
  not a verdict.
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
- An epic's children are outside the rule. The vizier reports an epic that is
  starved or stalled under "Outside my authority".

## Worker share

The General pool's weight stays the operator's setting on the Pool page, beside
the epics' weights. The vizier has two levers inside that:

- **Order.** A ticket's own allocation orders it within the General pool, so the
  vizier decides which standalone ticket the pool's next worker takes.
- **Improvement tickets.** A ticket filed with `--saving` is an improvement
  ticket, which Ignite offers ahead of the epics for 15% to 30% of hand-offs.
  The vizier files a workflow ticket that way when it has measured the saving,
  which is how a fix that would speed up every feature landing goes ahead of
  feature work.

When the weight itself looks wrong, because promoted tickets wait for hours or
sustaining workers idle, the vizier writes the weight it would set and why under
"Outside my authority".

## Playbooks

The maintenance round and the delivery patrol hold methods worth keeping: a
rotation of four refactoring themes with a list of candidates, and a way of
tracing one loss of delivered work to the decision in Ignite that allowed it.
They become **playbooks**: their scheduled tickets are deferred, which pauses
their clocks and keeps their bodies and notes.

The vizier files one round of a playbook as an ordinary ticket when the accounts
say that work is the best use of a worker: a maintenance round when repairs
cluster in one area of the code or sustaining workers would otherwise idle, a
delivery round when landing latency or promotion is the largest loss. The
ticket's body tells its worker to follow the playbook's body and to read and
rewrite the playbook's notes. The round still lands one change and files no
tickets. At most one round of each playbook is open at a time.

## The accounts

`ignite ledger [--hours <n>]` asks the hub for the fleet's accounts over the
last `n` hours (24 by default) and prints them, so a round can run on any
machine and the scheduled ticket is not pinned to one.

| Part       | What it shows                                                                                                                  |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Mix        | Worker-hours, dollars, tickets landed and tickets closed with nothing landed, by class of work                                 |
| Standalone | Every open standalone ticket nobody holds: its age, whether it is ready, blocked or waits on a person, its allocation and pins |
| Filers     | For each kind of automatic ticket: how many were filed and how many closed with nothing landed                                 |
| Costly     | The ten tickets that cost the most, with how often each was released                                                           |
| Quality    | Landings, repairs per 100 landings, reverts, and what repairs cost                                                             |

A class is decided by the ticket alone. A copy of a scheduled ticket is a round.
A ticket labelled `justiciar`, `incident` or `hub` is a fault. One labelled
`regression`, `flaky`, `test-only-regression` or `count-creep` is a repair. Any
other ticket is epic work when it has a parent and sustaining when it has none.

A round writes further queries when a question needs them, and uses
`ignite status`, `ignite fleet` and `just efficiency` for machines, providers
and the cost of gates.

## Prevention and repair

The gate has dials that only a commit changes: the share of recent real catches
the landing gate must still run (95%), the gate's and the tip's budgets in
seconds, and which check families block a landing. The vizier compares what
gates and tip verification cost with what repairs and reverts cost, and may move
one dial one step, in either direction.

- One step is at most 2.5 points of the catch target, a quarter of a budget, or
  one check family's place.
- The vizier files the change as a pool ticket that states both costs. Only one
  such change is in flight at a time.
- The check-back comes after 200 landings. If repairs cost more than the gate
  saved, or the gate cost more without repairs falling, the round files the
  revert.
- Adding or removing a stage, such as landing without tip verification or a
  review of every ticket, is never a pool ticket. It is a proposal.

## The page, the operator's orders and proposals

The scheduled ticket's notes are the vizier's **page**, rewritten every round
and kept under 80 lines: check-backs, changes in flight, the last rounds,
tickets closed for age, tickets waiting outside the 12-hour rule, playbooks, the
proposal, and "Outside my authority". Only rounds write it.

The operator steers through the `/vizier` skill, an interactive session in which
he asks questions, gives and withdraws orders, edits the policy and answers the
proposal. Comments on the scheduled ticket are not read.

- An order is one line, with its date, in the `## Standing orders` section of
  the scheduled ticket's body. It stands until he removes it, and it outranks
  the vizier's judgement. Orders live in the body rather than on the page so
  that a round rewriting its page never races the operator writing an order.
- The `/vizier` session acts on an order at once, inside the vizier's
  authority, instead of leaving it for a round up to two hours later. It marks
  each such action `Operator via /vizier:`, and rounds never reverse one.
- The session answers questions itself from the same accounts a round reads.
- The vizier keeps at most one **proposal** open: a ticket labelled
  `needs:person` and `proposal` that describes one larger restructuring, with
  the observation in numbers, the change, its cost, and what the vizier does
  meanwhile. Nothing waits on it. The vizier files the next proposal only after
  the operator closes this one, and the close reason is the answer.
- Anything the root `AGENTS.md` reserves for the operator goes in a proposal:
  the count gate, a UI exception, and work that is more than 30 minutes of
  something other than writing code.

Nothing else is sent to the operator.

The dashboard's Vizier page (`/vizier`, linked from every page's navigation)
shows all of this in one place. At the top it shows the standing orders and the open
proposal. Below that it shows whether a round is running and when the next
is due, one row per round with its model, length, cost and close note, every
ticket a round filed, re-weighted or closed with what that ticket became, and
the page itself. A round's actions are the changelog entries its session wrote
between claiming and closing the round, so the vizier reports nothing extra.

## Failure modes this design guards against

- **The vizier is down or out of quota.** Nothing depends on a round. Tickets
  keep their order and the pools keep their weights.
- **A ticket that mattered is closed.** The page lists every close for age, and
  the operator reopens it from `/vizier`, with an order if the reason would
  recur.
- **Stale tickets are hidden instead of judged.** Parking is not a verdict.
- **The vizier becomes a filer of noise.** Its tickets are standalone, so its
  own 12-hour rule applies to them, and the accounts show what they cost.
- **Rounds argue with each other.** A reversal needs new evidence.
- **A decision is never checked.** Every predicted result has a check-back that
  a later round measures from the accounts, not from the vizier's own report.

## Tools the vizier may ask for

Each of these was designed with the operator on 2026-12-03 and left unbuilt,
because the vizier can start without it. A tool is a ticket like any other: the
vizier files one when its absence has cost three rounds real time or a wrong
decision, and says so in the ticket.

- **A sustaining share.** A percentage of workers for the General pool, in place
  of its weight, which the vizier moves inside a band the operator sets (10% to
  35%, starting at 20%). A percentage is not diluted when another epic is
  activated. Worth building when the operator finds himself re-editing the
  General pool's weight on the vizier's advice.
- **Investments.** A mark that puts a named ticket ahead of all epic work for at
  most a day, two at once, with a stated payback and a check-back. Worth
  building when the improvement share is too slow for a fix every landing is
  waiting on.
- **Copies on demand.** A scheduled ticket with no interval, and a command that
  files one copy of it now. Worth building when rounds filed as ordinary tickets
  go wrong because their workers misread which ticket's notes to rewrite.
- **More ledger parts.** Parts of `ignite ledger` for epics' projected finishes,
  machine and provider capacity, and gate cost against repair cost. Worth
  building when rounds spend their time writing queries for them.

## Left out

- The vizier does not change epic weights. It reports on them.
- Provider shares and the cloud policy stay with the operator.
- No new rule for repeated automatic tickets. The filing rule, the filing-loop
  detector and the filing limit exist, and the vizier monitors what they miss.
