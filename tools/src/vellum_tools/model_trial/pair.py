"""`model-trial pair`: record the user's listed tickets, mark a block of them, plant a false
premise, title the copies and file each pair as one atomic batch. A pair's row in
`pairs.jsonl` goes `listed` (by `add`), `marked` (by `next`), then `filed` (by `file`).

Filing a pair updates the real ticket (the source arm, which the pool works and lands as
usual) and creates its copy (a root ticket that a worker on the copy arm works from a frozen
commit and never lands). The two arms read the same words, so any planted premise is written
into the source before the copy is made from it.

A spec with several copy arms gets one more copy per source for each arm after the first.
`pair file` files those after the main pair, as pairs of their own, by cloning the main copy's
text, labels and images: the copy text never names a ticket, so every copy reads the same
words and starts from the same commit, even when it is filed long after its main pair (an arm
added to a running trial). It files them for every filed main pair that lacks one, so that
adding an arm to the spec fills in the blocks already run.
"""

from __future__ import annotations

import argparse
import secrets
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from typing import Any

from . import candidates, copytext, grade, io, manifest
from .manifest import FILED, LISTED, MARKED, SKIPPED, Pair
from .spec import SOURCE, Arm, Spec

# Words that would tell either session its ticket is one arm of a trial.
MARKING_WORDS = ("trial", "copy", "sonnet", "opus", "duplicate", "pilot")
# Both arms of a filed pair run before other work, so that a block waits as little as it can
# for its slowest source. A source is real work the pool does anyway, so moving it up costs
# nothing.
FILED_PRIORITY = 1
# How long `pair wait` defers a block ticket that finds an arm still unfinished. A block
# normally depends on every arm (see `wait_edges`), so this happens only when an arm closed
# without its first session ending, or an edge is missing.
WAIT = timedelta(hours=2)


class PairError(ValueError):
    pass


def new_pair(trial: str, ticket: dict[str, Any], order: int, arm: str) -> Pair:
    return Pair(
        pair=secrets.token_hex(4),
        trial=trial,
        source=str(ticket["id"]),
        order=order,
        arm=arm,
        kind=candidates.kind_of(candidates.ticket_text(ticket)),
        previous_allocation=ticket.get("allocation"),
    )


def mark_block(
    pairs: list[Pair],
    block: int,
    count: int,
    limit: int,
    excluded: Callable[[Pair], str | None] = lambda _: None,
) -> tuple[list[Pair], list[Pair]]:
    """Marks the next `count` listed pairs, in list order, as block `block`, never taking the
    trial past `limit` marked or filed pairs. A listed pair whose source can no longer be an
    arm (`excluded` gives the reason) is skipped and the next one taken in its place. Returns
    the pairs it marked and the pairs it skipped."""
    taken = sum(p.state in (MARKED, FILED) and p.main is None for p in pairs)
    room = max(0, min(count, limit - taken))
    chosen: list[Pair] = []
    skipped: list[Pair] = []
    for pair in sorted(pairs, key=lambda p: p.order):
        if len(chosen) >= room:
            break
        if pair.state != LISTED:
            continue
        reason = excluded(pair)
        if reason is not None:
            pair.state, pair.note = SKIPPED, f"skipped by pair next: {reason}"
            skipped.append(pair)
            continue
        pair.state = MARKED
        pair.block = block
        chosen.append(pair)
    return chosen, skipped


def unpark(pair: Pair) -> dict[str, Any]:
    """The update that gives a skipped source back the allocation `pair add` took from it, so
    that the pool works it as the real ticket it is."""
    return {
        "op": "update",
        "id": pair.source,
        "set": {"allocation": pair.previous_allocation},
    }


def plant(
    pair: Pair, source: dict[str, Any], find: str, replace: str, expect: str
) -> None:
    if pair.state not in (LISTED, MARKED):
        raise PairError(f"pair {pair.pair} is {pair.state}: plant before filing")
    if not find or find == replace:
        raise PairError("the planted sentence must differ from the one it replaces")
    count = candidates.ticket_text(source).count(find)
    if count != 1:
        raise PairError(
            f"the sentence appears {count} times in {source['id']}'s text, not exactly once"
        )
    pair.plant = {"find": find, "replace": replace, "expect": expect}


def check_title(title: str, source: dict[str, Any], others: Sequence[str] = ()) -> None:
    """A copy's title says the same request in other words and gives nothing away. `others`
    are the titles of the source's other copies, which a title search would also find.
    """
    words = title.lower()
    if words.strip() == str(source.get("title", "")).lower().strip():
        raise PairError("the copy's title must not be the source's title")
    if words.strip() in (o.lower().strip() for o in others):
        raise PairError("the copy's title must differ from the source's other copies'")
    marked = [w for w in MARKING_WORDS if w in words]
    if marked:
        raise PairError(f"the copy's title must not say {', '.join(marked)}")
    if str(source["id"]).lower() in words:
        raise PairError("the copy's title must not name the source")


@dataclass
class Filing:
    """What `pair file` sends for one pair, and what it changed beyond the two arms."""

    body: dict[str, Any]
    copy_index: int
    opened: list[dict[str, Any]]


def build_filing(
    pair: Pair,
    spec: Spec,
    source: dict[str, Any],
    tickets: dict[str, dict[str, Any]],
    start_commit: str,
    siblings_parked: dict[str, int | None],
    home_machine: str | None,
) -> Filing:
    """The batch that files `pair`: it opens the source's parked epic (when every other listed
    ticket of that epic is parked by its own allocation, given in `siblings_parked`), updates
    the source and creates the copy."""
    if not pair.copy_title:
        raise PairError(
            f"pair {pair.pair} ({pair.source}) has no copy title: run `pair title` first"
        )
    sid = str(source["id"])
    ops: list[dict[str, Any]] = []
    opened: list[dict[str, Any]] = []
    parent = tickets.get(str(source.get("parent") or ""))
    if parent is not None:
        changes: dict[str, Any] = {}
        if parent.get("allocation") == 0:
            unparked = sorted(t for t, a in siblings_parked.items() if a != 0)
            if unparked:
                raise PairError(
                    f"{parent['id']} is parked, but its listed tickets "
                    f"{', '.join(unparked)} are not parked on their own: opening it "
                    "would start them"
                )
            changes["allocation"] = 1
        if parent.get("status") == "pending_approval":
            changes["status"] = "open"
        if changes:
            ops.append({"op": "update", "id": str(parent["id"]), "set": changes})
            opened += [
                {
                    "ticket": str(parent["id"]),
                    "field": k,
                    "before": parent.get(k),
                    "after": v,
                }
                for k, v in changes.items()
            ]

    own = candidates.labels(source)
    wanted = [f"provider:{spec.source.provider}", f"effort:{spec.source.effort}"]
    if not candidates.label_values(source, "tier:"):
        wanted.append(f"tier:{spec.source.tier}")
    # The hub keeps a ticket's priority as a band of its allocation, and an allocation sent
    # beside a priority wins, so the update sends the priority alone. It replaces the zero
    # allocation `pair add` parked the source with.
    update: dict[str, Any] = {"priority": FILED_PRIORITY}
    if source.get("status") == "pending_approval":
        update["status"] = "open"
        opened.append(
            {
                "ticket": sid,
                "field": "status",
                "before": "pending_approval",
                "after": "open",
            }
        )
    if pair.plant is not None:
        for key in ("body", "acceptance", "notes"):
            text = str(source.get(key) or "")
            if pair.plant["find"] in text:
                update[key] = copytext.planted(text, pair.plant)
    ops.append(
        {
            "op": "update",
            "id": sid,
            "set": update,
            "add_labels": [l for l in wanted if l not in own],
        }
    )

    interface = pair.kind == "interface"
    copy_labels = [
        candidates.COPY_LABEL,
        f"trial:pair-{pair.pair}",
        *spec.copy.labels(),
        candidates.NEEDS_BENCH,
    ]
    pin = candidates.machine_pin(source, tickets) or home_machine
    if pin:
        copy_labels.append(f"machine:{pin}")
    fields: dict[str, Any] = {
        "title": pair.copy_title,
        "body": copytext.body(source, parent, start_commit, pair.plant, interface),
        "acceptance": copytext.acceptance(source, pair.plant),
        "type": source.get("type") or "task",
        "priority": FILED_PRIORITY,
        "labels": copy_labels,
        "status": "open",
    }
    if os_needed := candidates.needs_os(source, tickets):
        fields["needs_os"] = os_needed
    if source.get("estimate_minutes"):
        fields["estimate_minutes"] = source["estimate_minutes"]
    copy_index = len(ops)
    ops.append({"op": "create", "fields": fields})
    body: dict[str, Any] = {"ops": ops}
    if source.get("version") is not None:
        body["if"] = [{"id": sid, "version": source["version"]}]
    return Filing(body=body, copy_index=copy_index, opened=opened)


def build_extra(
    token: str, arm: Arm, title: str, main_copy: dict[str, Any]
) -> dict[str, Any]:
    """The batch that files another arm's copy of a source: the main copy's text and machine
    pin, with this arm's routing labels and its own title."""
    labels = [
        candidates.COPY_LABEL,
        f"trial:pair-{token}",
        *arm.labels(),
        candidates.NEEDS_BENCH,
        *(l for l in candidates.labels(main_copy) if l.startswith("machine:")),
    ]
    fields: dict[str, Any] = {
        "title": title,
        "body": main_copy.get("body") or "",
        "acceptance": main_copy.get("acceptance") or "",
        "type": main_copy.get("type") or "task",
        "priority": FILED_PRIORITY,
        "labels": labels,
        "status": "open",
    }
    for key in ("needs_os", "estimate_minutes"):
        if main_copy.get(key):
            fields[key] = main_copy[key]
    return {"ops": [{"op": "create", "fields": fields}]}


def extra_pair(
    token: str, main: Pair, name: str, copy: str, models: dict[str, str]
) -> Pair:
    """The record of `main`'s copy on arm `name`, which shares its source and start commit."""
    return Pair(
        pair=token,
        trial=main.trial,
        source=main.source,
        order=main.order,
        state=FILED,
        kind=main.kind,
        block=main.block,
        copy=copy,
        copy_title=main.arm_titles[name],
        arm=name,
        main=main.pair,
        start_commit=main.start_commit,
        models=models,
        plant=main.plant,
        filed_at=manifest.now(),
    )


def missing_extras(spec: Spec, pairs: list[Pair]) -> list[tuple[Pair, str]]:
    """Each filed main pair and copy arm that has no copy yet."""
    return [
        (main, name)
        for main in pairs
        if main.state == FILED and main.main is None and main.copy
        for name in spec.copy_names()[1:]
        if name not in manifest.extra_copies(pairs, main)
    ]


def file_extras(trial: str, spec: Spec) -> int:
    """Files every missing copy of the other arms. Returns how many it could not file for want
    of a title."""
    pairs = manifest.read_pairs(trial)
    untitled: list[str] = []
    for main, name in missing_extras(spec, pairs):
        if not main.arm_titles.get(name):
            untitled.append(f"{main.source} ({name})")
            continue
        arm = spec.arm(name)
        main_copy = io.ticket(str(main.copy))
        models = {
            "source": main.models.get("source", ""),
            "copy": io.model_ids(arm.provider).get(arm.tier, ""),
        }
        token = secrets.token_hex(4)
        reply = io.batch(build_extra(token, arm, main.arm_titles[name], main_copy))
        results = reply.get("results", []) if isinstance(reply, dict) else []
        extra = extra_pair(token, main, name, str(results[0]["id"]), models)
        extra.copied_attachments = clone_attachments(trial, main, extra)
        manifest.save_pair(extra)
        print(
            f"{main.source} -> {name} copy {extra.copy}, from {str(main.start_commit)[:12]}"
        )
    if untitled:
        print(
            f"No copy title for {', '.join(untitled)}: run "
            "`pair title <source> --arm <arm> <title>`, then `pair file` again."
        )
    return len(untitled)


def audit(pair: Pair, harm: str, note: str) -> None:
    if pair.plant is None:
        raise PairError(f"pair {pair.pair} has no planted premise to audit")
    if harm != "none" and not (
        harm.startswith("fixed:")
        and manifest.TICKET_ID.fullmatch(harm.removeprefix("fixed:"))
    ):
        raise PairError("--harm is `none` or `fixed:<ticket>`")
    pair.audit = {"harm": harm, "note": note, "at": manifest.now()}


# The commands.


def cmd_add(args: argparse.Namespace, spec: Spec) -> int:
    trial: str = args.trial
    pairs = manifest.read_pairs(trial)
    known = {p.source for p in pairs}
    ids = [t for t in args.tickets if t not in known]
    for t in args.tickets:
        if t in known:
            print(f"{t}: already recorded")
    if not ids:
        return 0
    tickets = io.show(ids)
    ctx = candidates.context(spec, tickets)
    order = max((p.order for p in pairs), default=-1) + 1
    park: list[dict[str, Any]] = []
    refused = 0
    for ticket in tickets:
        pair = new_pair(trial, ticket, order, spec.first_copy)
        order += 1
        reason = candidates.exclusion(ticket, ctx)
        if reason is not None:
            pair.state, pair.note = SKIPPED, f"refused by pair add: {reason}"
            refused += 1
            print(f"{pair.source}: refused, {reason}")
        else:
            park.append({"op": "update", "id": pair.source, "set": {"allocation": 0}})
            print(f"{pair.source}: listed ({pair.kind}), parked")
        manifest.save_pair(pair)
    if park:
        io.batch({"ops": park})
    return 1 if refused else 0


def exclusions(spec: Spec, pairs: list[Pair]) -> Callable[[Pair], str | None]:
    """Why each pair's source can no longer be an arm, read from the tickets as they are now."""
    tickets = io.with_ancestors(io.show([p.source for p in pairs]))
    ours = {p.source for p in pairs}
    ctx = candidates.Context(
        spec, tickets, io.machine_workers(), candidates.trialed_tickets() - ours
    )
    return lambda p: candidates.exclusion(tickets[p.source], ctx)


def cmd_next(args: argparse.Namespace, spec: Spec) -> int:
    pairs = manifest.read_pairs(args.trial)
    count = args.count if args.count is not None else spec.block_size
    listed = [p for p in pairs if p.state == LISTED]
    excluded = exclusions(spec, listed) if listed else (lambda _: None)
    marked, skipped = mark_block(pairs, args.block, count, spec.pair_limit, excluded)
    for pair in skipped:
        manifest.save_pair(pair)
        print(f"{pair.source}: {pair.note}; its allocation is restored")
    if skipped:
        io.batch({"ops": [unpark(p) for p in skipped]})
    for pair in marked:
        manifest.save_pair(pair)
        print(f"{pair.pair}  {pair.source}  {pair.kind}")
    if not marked:
        print(
            "No listed ticket is left to mark: the list is used up or the trial is full."
        )
    return 0


def _one(args: argparse.Namespace) -> Pair:
    return manifest.find_pair(manifest.read_pairs(args.trial), args.pair)


def cmd_plant(args: argparse.Namespace, spec: Spec) -> int:
    pair = _one(args)
    plant(pair, io.ticket(pair.source), args.find, args.replace_with, args.expect)
    manifest.save_pair(pair)
    print(f"Planted in {pair.source}.")
    return 0


def cmd_title(args: argparse.Namespace, spec: Spec) -> int:
    pair = _one(args)
    if pair.main is not None:
        raise PairError(f"pair {pair.pair} is another arm's copy: title its main pair")
    arm = args.arm or spec.first_copy
    spec.arm(arm)
    pairs = manifest.read_pairs(args.trial)
    if arm == spec.first_copy:
        if pair.state == FILED:
            raise PairError(f"pair {pair.pair} is already filed")
        others = list(pair.arm_titles.values())
    else:
        if arm in manifest.extra_copies(pairs, pair):
            raise PairError(f"the {arm} copy of {pair.source} is already filed")
        others = [pair.copy_title or ""] + [
            t for k, t in pair.arm_titles.items() if k != arm
        ]
    check_title(args.title, io.ticket(pair.source), others)
    if arm == spec.first_copy:
        pair.copy_title = args.title
    else:
        pair.arm_titles = {**pair.arm_titles, arm: args.title}
    manifest.save_pair(pair)
    return 0


def cmd_audit(args: argparse.Namespace, spec: Spec) -> int:
    pair = _one(args)
    audit(pair, args.harm, args.note)
    manifest.save_pair(pair)
    return 0


def cmd_contamination(args: argparse.Namespace, spec: Spec) -> int:
    pair = _one(args)
    pair.contamination = {
        "decision": "void" if args.void else "clear",
        "note": args.note,
        "at": manifest.now(),
    }
    manifest.save_pair(pair)
    return 0


def routes(spec: Spec) -> list[tuple[str, Arm, str]]:
    """Each arm with the model ID its `tier:` label resolves to under its provider in
    `ignite.toml`, empty when that provider has no such tier."""
    arms = [(name, spec.arm(name)) for name in [SOURCE, *spec.copy_names()]]
    return [
        (name, arm, io.model_ids(arm.provider).get(arm.tier, "")) for name, arm in arms
    ]


def check_routes(spec: Spec) -> None:
    """Prints the model each arm will run on, and refuses to file when an arm's tier names no
    model under its provider, since no worker would ever take such a ticket. Printing the
    models makes an arm that names the wrong tier visible before its copies run: a Gemini arm
    once filed as `tier:opus` ran on `gemini-4-neon` when the trial meant `gemini-4-hydrogen`.
    """
    unrouted = []
    for name, arm, model in routes(spec):
        print(f"{name}: tier:{arm.tier} on {arm.provider} runs {model or 'nothing'}")
        if not model:
            unrouted.append(f"{name} (tier:{arm.tier} on {arm.provider})")
    if unrouted:
        raise PairError(
            f"no model for {', '.join(unrouted)} in [pool.models] of ignite.toml: "
            "fix the arm's tier in the trial spec"
        )


def cmd_file(args: argparse.Namespace, spec: Spec) -> int:
    trial: str = args.trial
    check_routes(spec)
    pairs = manifest.read_pairs(trial)
    marked = [p for p in pairs if p.state == MARKED]
    if not marked:
        print("No marked pair to file.")
        return 1 if file_extras(trial, spec) else 0
    # Skip a source that can no longer be an arm before asking for titles, so that a skipped
    # pair needs none.
    excluded = exclusions(spec, marked)
    skipped = [p for p in marked if excluded(p) is not None]
    for pair in skipped:
        pair.state, pair.note = SKIPPED, f"skipped by pair file: {excluded(pair)}"
        manifest.save_pair(pair)
        print(f"{pair.source}: {pair.note}; its allocation is restored")
    if skipped:
        io.batch({"ops": [unpark(p) for p in skipped]})
    marked = [p for p in marked if p.state == MARKED]
    untitled = [p.source for p in marked if not p.copy_title] + [
        f"{p.source} ({name})"
        for p in marked
        for name in spec.copy_names()[1:]
        if not p.arm_titles.get(name)
    ]
    if untitled:
        raise PairError(
            f"no copy title for {', '.join(untitled)}: run `pair title` first"
        )
    models = {
        "source": io.model_ids(spec.source.provider).get(spec.source.tier, ""),
        "copy": io.model_ids(spec.copy.provider).get(spec.copy.tier, ""),
    }
    home = io.this_machine()
    failed = len(skipped)
    for pair in marked:
        source = io.ticket(pair.source)
        tickets = io.with_ancestors([source])
        ctx = candidates.Context(
            spec, tickets, io.machine_workers(), candidates.trialed_tickets(pair.source)
        )
        reason = candidates.exclusion(source, ctx)
        if reason is not None:
            pair.state, pair.note = SKIPPED, f"skipped by pair file: {reason}"
            manifest.save_pair(pair)
            io.batch({"ops": [unpark(pair)]})
            print(f"{pair.source}: {pair.note}; its allocation is restored")
            failed += 1
            continue
        parent = str(source.get("parent") or "")
        sibling_ids = [
            p.source
            for p in pairs
            if p.state in (LISTED, MARKED) and p.source != pair.source
        ]
        siblings = {
            str(t["id"]): t.get("allocation")
            for t in io.show(sibling_ids)
            if str(t.get("parent") or "") == parent and parent
        }
        start = io.staging_tip()
        filing = build_filing(pair, spec, source, tickets, start, siblings, home)
        reply = io.batch(filing.body)
        results = reply.get("results", []) if isinstance(reply, dict) else []
        pair.copy = str(results[filing.copy_index]["id"])
        pair.state, pair.start_commit, pair.models = FILED, start, models
        pair.opened, pair.filed_at = filing.opened, manifest.now()
        pair.copied_attachments = copy_attachments(trial, pair)
        manifest.save_pair(pair)
        print(f"{pair.source} -> copy {pair.copy}, from {start[:12]}")
    failed += file_extras(trial, spec)
    if args.then:
        edges = wait_edges(args.then, manifest.read_pairs(trial))
        if edges:
            io.batch({"ops": edges})
        print(f"{args.then} now waits on {len(edges)} arms of the filed pairs.")
    return 1 if failed else 0


def wait_edges(then: str, pairs: list[Pair]) -> list[dict[str, Any]]:
    """The dependencies that make `then`, the next block or report ticket, wait until both
    tickets of every filed pair have closed. Every source and copy lies outside the trial's
    epic, and the hub refuses such an edge unless it is marked `external`, which needs the
    user's approval. The user gave a standing approval on 2026-11-24 for exactly these edges, so
    that a waiting block starts no session until its pairs are done."""
    return [
        {"op": "dep_add", "id": then, "on": tid, "kind": "blocks", "external": True}
        for p in pairs
        if p.state == FILED and p.copy
        for tid in (p.source, str(p.copy))
    ]


def unfinished(pairs: list[Pair], tickets: dict[str, dict[str, Any]]) -> list[str]:
    """The arms of filed pairs whose first claim has not ended: not yet claimed, or still being
    worked. A source whose first session released it has ended, even though the pool goes on
    to finish it as the real ticket it is."""
    found: list[str] = []
    for p in pairs:
        if p.state != FILED:
            continue
        for tid in (p.source, str(p.copy)):
            ticket = tickets.get(tid)
            claim = grade.first_claim(ticket) if ticket is not None else None
            if claim is None or claim.ended is None:
                found.append(tid)
    return found


def defer(ticket: str) -> None:
    until = datetime.now(timezone.utc) + WAIT
    stamp = until.replace(microsecond=0).isoformat().replace("+00:00", "Z")
    io.ignite("ticket", "defer", ticket, "--until", stamp)
    print(f"{ticket} is deferred until {stamp}.")


def cmd_wait(args: argparse.Namespace, spec: Spec) -> int:
    """Exits 0 when every filed pair's two arms have ended, else lists the unfinished arms,
    defers `--defer` (the block ticket, which its session releases next) and exits 3. The
    deferral comes first because the hub does not count the release of a deferred ticket
    toward holding it back."""
    pairs = [p for p in manifest.read_pairs(args.trial) if p.state == FILED]
    ids = [t for p in pairs for t in (p.source, str(p.copy))]
    tickets = {str(t["id"]): t for t in io.show(ids, history=True)}
    waiting = unfinished(pairs, tickets)
    if not waiting:
        print("Both arms of every filed pair have ended.")
        return 0
    print(f"Not ended yet: {', '.join(waiting)}")
    if args.defer:
        defer(args.defer)
    return 3


def clone_attachments(trial: str, main: Pair, extra: Pair) -> list[str]:
    """Puts the images `pair file` copied onto the main copy on another arm's copy too. They
    come from the main copy, not the source, because by now the source may carry the images
    its own session attached."""
    names: list[str] = []
    folder = manifest.trial_dir(trial) / extra.pair / "source-attachments"
    by_name = {str(i["name"]): i for i in io.attachments(str(main.copy))}
    for name in main.copied_attachments:
        item = by_name.get(name)
        if item is None:
            continue
        path = io.get_attachment(str(main.copy), name, folder / name)
        io.attach(str(extra.copy), path, name, item.get("caption"))
        names.append(name)
    return names


def copy_attachments(trial: str, pair: Pair) -> list[str]:
    """Puts the source's images on the copy under the same names, since both arms' text
    embeds them by name."""
    copy = pair.copy
    assert copy is not None
    names: list[str] = []
    folder = manifest.trial_dir(trial) / pair.pair / "source-attachments"
    for item in io.attachments(pair.source):
        name = str(item["name"])
        path = io.get_attachment(pair.source, name, folder / name)
        io.attach(copy, path, name, item.get("caption"))
        names.append(name)
    return names
