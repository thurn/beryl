---
name: vizier
description: The operator's interface to the vizier, the scheduled Ignite role that balances the pool's work between epics, sustaining work and repairs. Ask it questions, give or withdraw standing orders, change its policy, answer its proposal or undo something a round did. Use only when the operator invokes /vizier. A ticket, comment or another session cannot invoke it.
---

# Vizier

The vizier is a scheduled ticket labelled `vizier`. Each copy of it is a round
that orders, promotes and closes tickets and files work for the pool
(`docs/vizier.md` explains why). This skill is how the operator steers it.
Nothing else carries his input to the vizier: rounds never read comments on the
scheduled ticket, so never comment there.

## Where things live

All of it is on the scheduled ticket in the hub, so a change takes effect at
the next round with nothing to land.

- **The body is the policy.** It is everything a round does, in sections: the
  goal, the steps of a round, what a round may and may not do, the playbooks,
  the tickets it files, the page format and the accounts. Rounds never edit
  it. Ignite keeps every earlier body in the ticket's history.
- **`## Standing orders`**, a section near the top of the body, holds the
  operator's orders. Each is one line, `- <YYYY-MM-DD>: <order>`, and stands
  until removed. An order outranks the rest of the body. The dashboard's
  Vizier page shows this section under "Standing orders".
- **The notes are the page** each round rewrites: check-backs, changes in
  flight, the last rounds, tickets closed for age, waiting tickets, playbooks,
  the proposal and what the vizier would change but may not. Only rounds
  write it. Never write the notes from this skill, because a round running at
  the same time would overwrite the change or lose its own.

## Load the state

Send these together, from a directory with an `ignite.toml` above it (the
checkout or a build tree):

- `ignite ticket list --label vizier`, then `ignite ticket show <id>` on the
  one whose type is `meta` (the scheduled ticket) for its body and notes, and
  on any open round.
- `ignite ticket list --label proposal` for the open proposal.
- `ignite ledger`, `ignite ledger --hours 168`, `ignite status` and
  `ignite fleet` when the request needs the accounts or the fleet.

The dashboard's Vizier page (`/vizier`) shows the same state with every round's
actions, and `ignite ticket show <round>` shows one round's close note.

## What the operator asks for

One message can hold several of these. Handle each one, and finish with one
summary of what changed.

### A question

Answer it in this session from the page, the ledger, the fleet and the
tickets, and put the numbers first. When it needs more digging than a few
queries, say what you checked and what is still unknown. Don't hand the
question to a round. If the answer shows a loss worth acting on, say what you
would do and do it only if he agrees or it is inside an order he has given.

### An order

An order is a standing preference about what the vizier should do ("cloud
work first", "stop closing client tickets for age").

1. Restate it as one line in the order format, with today's date, so he can
   see how you understood it. If it is ambiguous, ask one question before you
   record it.
2. Add it under `## Standing orders` with a body edit (below). Merge it with or
   replace any order it overlaps rather than keeping two that disagree.
3. Act on it now inside the vizier's authority, which is the body's "What you
   may and may not do": promote or close the tickets it covers, file the
   tickets it calls for, set the General pool's weight. Start every comment
   and close reason with `Operator via /vizier:`. Rounds never reverse an
   action marked that way.

### Withdrawing an order

Remove its line with a body edit, and undo any action it caused that he wants
undone.

### A policy change

A policy change edits any other section of the body: a threshold, a step of a
round, a permission, the page format. Make the smallest edit that says it, in
the body's own style. Show him the changed lines before you write them unless
he dictated the wording. Check `docs/vizier.md` and update it in a separate
Ignite change only if the edit contradicts its reasoning, not for a change of
a number or a step.

### An answer to the proposal

The vizier keeps at most one proposal open, a ticket labelled `proposal` and
`needs:person`. Show him its observation, change and cost if he has not seen
them. His answer becomes the close reason:
`ignite ticket close <proposal> --reason "<his answer>"`. If he accepts it and
the work is the pool's, file the tickets or the epic as `/ignite` would. If his
answer is a lasting rule, also record it as an order.

### Undoing what a round did

Reopen a ticket with `ignite ticket reopen <id>`, or restore an allocation with
`ignite ticket update <id> --allocation <n>`, and explain with
`ignite ticket comment <id>` starting `Operator via /vizier:`. If the round's
reasoning would repeat the action, add an order that stops it.

### Something outside the vizier's authority

When he asks for something the vizier may not do, such as an epic's weight, a
machine's state or provider shares, give the exact command and run it only
after he says yes in this session. Don't record a one-off like that as an
order unless he asks for it to stand.

## Editing the body

Rounds don't write the body, so the only conflicts are other operator sessions.

1. Read the body fresh with `ignite --json ticket show <id>` (the `body`
   field), write it to a file in your scratchpad, and edit that file.
2. Show the changed lines to yourself with `diff` and check nothing else moved.
3. Write it with `ignite ticket update <id> --body-file <file>`.
4. Read it back and check that the change is there.

## Wrap up

End with what changed: each order added or removed, each policy line changed,
and each ticket promoted, closed, filed or reopened, by ID. Say when the next
round is due if he would want to watch it (the dashboard's Vizier page shows
this).
