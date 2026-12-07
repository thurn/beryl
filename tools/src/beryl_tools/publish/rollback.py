"""`by publish rollback <sha>`: publish an older commit again and mark the commit being left bad.

For each platform whose channel history holds `<sha>`, every channel that currently names a newer
commit gets a new manifest under its next serial: the older version's files and facts, with the
commit it replaces added to `bad` so no install runs it again. Newer means a later `built_at` in
the versions' manifests; a history entry's `published_at` cannot say it, because a promotion
records when it published, not when the version was built.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from typing import Any, Callable

from . import manifest, retention
from .manifest import PLATFORMS, Manifest, ManifestError
from .promote import format_time
from .state import ChannelState
from .store import Store
from .versions import Refused, Signer, publish_body, stored_body


@dataclass(frozen=True)
class Step:
    channel: str
    platform: str
    body: bytes
    leaving: str
    leaving_serial: int


def _entries(
    state: dict[str, Any], channel: str, platform: str
) -> list[dict[str, Any]]:
    return state["history"].get(channel, {}).get(platform, [])


def _built_at(store: Store, signer: Signer, platform: str, sha: str) -> str | None:
    """When the version being left was built, or None when its body cannot be read. Such a
    commit counts as newer: rolling back away from it is what the owner asked for."""
    try:
        return manifest.parse(stored_body(store, signer, platform, sha)).built_at
    except (Refused, ManifestError):
        return None


def plan(store: Store, signer: Signer, state: dict[str, Any], sha: str) -> list[Step]:
    """The channels to publish `sha` to, or `Refused`. Reads only."""
    if sha in state["bad"]:
        raise Refused(f"{sha} is on the bad list")
    held = [
        platform
        for platform in PLATFORMS
        if any(
            e["sha"] == sha
            for channel in state["history"]
            for e in _entries(state, channel, platform)
        )
    ]
    if not held:
        raise Refused(f"{sha} was never published")
    steps: list[Step] = []
    for platform in held:
        body = stored_body(store, signer, platform, sha)
        target = manifest.parse(body)
        for channel in sorted(state["history"]):
            entries = _entries(state, channel, platform)
            if not entries or entries[-1]["sha"] == sha:
                continue
            current = entries[-1]
            built = _built_at(store, signer, platform, current["sha"])
            if built is not None and built <= target.built_at:
                continue
            # Saves written by the version being left use its format; an older reader with a
            # lower format could not open them, so the fix for such a release is a new release.
            if target.save_format < current["save_format"]:
                raise Refused(
                    f"{channel}/{platform} runs {current['sha']} with save format "
                    f"{current['save_format']}; {sha} has save format {target.save_format} "
                    "and could not read its saves"
                )
            steps.append(
                Step(channel, platform, body, current["sha"], current["serial"])
            )
    return steps


def rollback(
    store: Store, state: ChannelState, signer: Signer, sha: str, now: datetime
) -> list[Manifest]:
    """Plans, then publishes each step. The first publish's state write also adds every commit
    being left to `bad`, so each manifest written carries the whole list."""
    steps = plan(store, signer, state.read(), sha)
    leaving: list[str] = sorted({s.leaving for s in steps})

    def change_for(step: Step) -> Callable[[dict[str, Any]], None]:
        def change(s: dict[str, Any]) -> None:
            if sha in s["bad"]:
                raise Refused(f"{sha} is on the bad list")
            entries = _entries(s, step.channel, step.platform)
            if not entries or entries[-1]["serial"] != step.leaving_serial:
                raise Refused(
                    f"{step.channel}/{step.platform} was published to during the rollback;"
                    " run it again"
                )
            s["bad"].extend(x for x in leaving if x not in s["bad"])

        return change

    published: list[Manifest] = []
    try:
        for step in steps:
            published.append(
                publish_body(
                    store,
                    state,
                    signer,
                    step.channel,
                    step.platform,
                    step.body,
                    now,
                    change_for(step),
                    published_at=format_time(now),
                )
            )
    finally:
        if published:
            retention.after_publish(store, state)
    return published
