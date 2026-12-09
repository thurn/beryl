import argparse
import json
import os
from collections.abc import Callable
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

import pytest

from vellum_tools import secrets
from vellum_tools.publish import cli, manifest, minisign, promote, sentry
from vellum_tools.publish.state import ChannelState
from vellum_tools.publish.store import MemoryStore

MAC: str = manifest.PLATFORMS[0]
WIN: str = manifest.PLATFORMS[1]
START: datetime = datetime(2026, 12, 2, 1, 30, tzinfo=timezone.utc)
SHA_A: str = "a" * 40
SHA_B: str = "b" * 40
KEY: minisign.SecretKey = minisign.SecretKey(b"\x01" * 8, b"\x02" * 32)


class Clock:
    def __init__(self, now: datetime) -> None:
        self.now: datetime = now

    def __call__(self) -> datetime:
        return self.now


class Sentry:
    """Answers `crash_reported` from a fixed set of crashed commits, and counts the questions."""

    def __init__(self, crashed: set[str] | None = None, broken: bool = False) -> None:
        self.crashed: set[str] = crashed or set()
        self.broken: bool = broken
        self.asked: list[str] = []

    def __call__(self, sha: str) -> tuple[bool | None, str]:
        self.asked.append(sha)
        if self.broken:
            return None, "Sentry answered HTTP 500"
        if sha in self.crashed:
            return True, "Sentry has 1 or more issues"
        return False, "no issue"


class InterruptedStore(MemoryStore):
    def __init__(self) -> None:
        super().__init__()
        self.before_put: dict[str, Callable[[], None]] = {}

    def put(self, key: str, data: bytes, content_type: str, cache_control: str, if_match: str | None = None) -> str:  # fmt: skip
        action = self.before_put.pop(key, None)
        if action is not None:
            action()
        return super().put(key, data, content_type, cache_control, if_match)


class World:
    def __init__(self) -> None:
        self.store = InterruptedStore()
        self.state: ChannelState = ChannelState(self.store)
        self.signer: promote.Signer = promote.Signer(KEY)
        self.clock: Clock = Clock(START)
        self.sentry: Sentry = Sentry()
        self.out: list[str] = []

    def canary(self, platform: str, sha: str, save_format: int = 16) -> None:
        """Publishes `sha` to canary at the clock's time, as the nightly does."""
        serial = self.state.next_serial(promote.CANARY, platform)
        m = manifest.build(
            serial=serial,
            sha=sha,
            built_at=promote.format_time(self.clock.now),
            platform=platform,
            interface=(1, 3),
            save_format=save_format,
            files=[manifest.FileEntry("lib", "c" * 64, 10)],
            bad=[],
        )
        data = manifest.to_bytes(m)
        sig = self.signer.sign(data, "m", self.clock.now)
        key = promote.versions_key(platform, sha)
        self.store.put(key, data, "application/json", "x")
        self.store.put(key + ".sig", sig, "text/plain", "x")
        self.store.put(
            self.installer(platform, sha), b"installer", "application/octet-stream", "x"
        )
        manifest.publish_to_channel(
            self.store, self.state, promote.CANARY, platform, data, sig
        )

    def installer(self, platform: str, sha: str) -> str:
        return f"installers/{platform}/{sha[:12]}/Vellum.dmg"

    def due(self) -> None:
        promote.due(
            self.store,
            self.state,
            self.signer,
            self.clock,
            self.sentry,
            self.out.append,
        )

    def public(self, platform: str) -> manifest.Manifest | None:
        found = self.store.get(manifest.channel_key(promote.PUBLIC, platform))
        return None if found is None else manifest.parse(found[0])

    def later(self, hours: float) -> None:
        self.clock.now += timedelta(hours=hours)


@pytest.fixture
def world() -> World:
    w = World()
    w.state.set_public(True)
    return w


def test_promoted_at_twelve_hours_with_a_rising_serial(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(12)
    world.due()
    first = world.public(MAC)
    assert first is not None and (first.sha, first.serial) == (SHA_A, 1)
    sig = world.store.get(manifest.channel_key(promote.PUBLIC, MAC, ".json.sig"))
    assert sig is not None
    data = manifest.to_bytes(first)
    minisign.verify(KEY.public(), data, sig[0])
    world.canary(MAC, SHA_B)
    world.later(12)
    world.due()
    second = world.public(MAC)
    assert second is not None and (second.sha, second.serial) == (SHA_B, 2)


def test_skipped_under_twelve_hours(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(11.9)
    world.due()
    assert world.public(MAC) is None
    assert any("under twelve hours" in line for line in world.out)


def test_skipped_while_a_hold_is_set(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.state.set_hold(True, "save bug")
    world.later(13)
    world.due()
    assert world.public(MAC) is None
    assert world.out == ["skipped: hold is set: save bug"]


def test_skipped_while_public_is_off(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.state.set_public(False)
    world.later(13)
    world.due()
    assert world.public(MAC) is None
    assert "public is off" in world.out[0]


def test_skipped_after_a_crash_report_and_never_retried(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.sentry.crashed.add(SHA_A)
    world.later(13)
    world.due()
    assert world.public(MAC) is None
    world.sentry.crashed.clear()
    world.due()
    assert world.public(MAC) is None
    assert world.sentry.asked == [SHA_A]
    # The next night's version is judged on its own.
    world.canary(MAC, SHA_B)
    world.later(12)
    world.due()
    m = world.public(MAC)
    assert m is not None and m.sha == SHA_B


def test_sentry_unknown_skips_this_time_only(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(13)
    world.sentry.broken = True
    world.due()
    assert world.public(MAC) is None
    assert any("HTTP 500" in line for line in world.out)
    world.sentry.broken = False
    world.due()
    assert world.public(MAC) is not None


def test_each_platform_is_independent(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(6)
    world.canary(WIN, SHA_A)
    world.later(6)
    world.due()
    assert world.public(MAC) is not None
    assert world.public(WIN) is None
    world.later(6)
    world.due()
    win = world.public(WIN)
    assert win is not None and win.serial == 1


def test_two_runs_publish_once(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(13)
    world.due()
    world.due()
    assert world.state.read()["serials"]["public"][MAC] == 1
    assert len(world.state.read()["history"]["public"][MAC]) == 1


def test_a_racing_run_loses_the_claim(world: World) -> None:
    """The second run decided to publish before the first wrote its claim."""
    world.canary(MAC, SHA_A)
    world.later(13)
    entry: dict[str, Any] = world.state.read()["history"]["canary"][MAC][0]
    body = promote.stored_body(world.store, world.signer, MAC, SHA_A)

    def check(s: dict[str, Any]) -> None:
        if promote.promoted_serial(s, MAC) >= entry["serial"]:
            raise promote.Refused("taken")

    args = (world.store, world.state, world.signer, MAC, entry, body, START, check)
    promote.publish_public(*args, world.out.append)
    with pytest.raises(promote.Refused):
        promote.publish_public(*args, world.out.append)
    assert world.state.read()["serials"]["public"][MAC] == 1


def test_bad_commit_is_never_promoted(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.state.mark_bad(SHA_A)
    world.later(13)
    world.due()
    assert world.public(MAC) is None
    with pytest.raises(promote.Refused):
        promote.promote_now(world.store, world.state, world.signer, SHA_A, world.clock)


def test_public_manifest_carries_the_bad_list(world: World) -> None:
    world.canary(MAC, SHA_B)
    world.state.mark_bad("d" * 40)
    world.later(13)
    world.due()
    m = world.public(MAC)
    assert m is not None and m.bad == ("d" * 40,)


def test_age_counts_from_first_canary_publication(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(13)
    world.due()
    world.canary(MAC, SHA_B)
    world.later(1)
    # A rollback publishes A to canary again: it is not new, but public already holds it.
    world.canary(MAC, SHA_A)
    world.due()
    assert world.state.read()["serials"]["public"][MAC] == 1
    assert any("already holds" in line for line in world.out)


def test_promote_sha_now_ignores_age_and_public_switch() -> None:
    world = World()
    world.canary(WIN, SHA_A)
    serials = promote.promote_now(
        world.store, world.state, world.signer, SHA_A[:12], world.clock
    )
    assert serials == [1]
    assert world.public(WIN) is not None and world.public(MAC) is None


def test_promote_unknown_sha_is_refused(world: World) -> None:
    world.canary(MAC, SHA_A)
    with pytest.raises(promote.Refused, match="not on canary"):
        promote.promote_now(world.store, world.state, world.signer, SHA_B, world.clock)


def test_promote_sha_needs_force_under_a_hold(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.state.set_hold(True, "wait")
    with pytest.raises(promote.Refused, match="hold"):
        promote.promote_now(world.store, world.state, world.signer, SHA_A, world.clock)
    assert world.public(MAC) is None
    promote.promote_now(
        world.store, world.state, world.signer, SHA_A, world.clock, force=True
    )
    assert world.public(MAC) is not None


def test_an_unsigned_stored_manifest_is_refused(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.store.delete(promote.versions_key(MAC, SHA_A) + ".sig")
    with pytest.raises(promote.Refused, match="no signature"):
        promote.stored_body(world.store, world.signer, MAC, SHA_A)
    other = promote.Signer(minisign.SecretKey(b"\x03" * 8, b"\x04" * 32))
    world.store.delete(promote.versions_key(MAC, SHA_A))
    # Falls back to the canary manifest, which a different key does not verify.
    with pytest.raises(promote.Refused, match="does not verify"):
        promote.stored_body(world.store, other, MAC, SHA_A)


def test_latest_json_names_the_installer(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.later(13)
    world.due()
    found = world.store.get(promote.latest_key(MAC))
    assert found is not None and world.installer(MAC, SHA_A).encode() in found[0]


@pytest.mark.parametrize("failure", ["signature", "pointer"])
def test_due_recovers_a_partial_public_update(world: World, failure: str) -> None:
    world.canary(MAC, SHA_A)
    world.later(13)
    world.due()
    world.canary(MAC, SHA_B)
    world.later(13)
    channel = manifest.channel_key(promote.PUBLIC, MAC)
    latest = promote.latest_key(MAC)

    def fail() -> None:
        raise OSError("connection reset")

    world.store.before_put[channel + ".sig" if failure == "signature" else latest] = (
        fail
    )
    with pytest.raises(OSError, match="connection reset"):
        world.due()
    assert manifest.parse(world.store.objects[channel][0]).sha == SHA_B
    assert json.loads(world.store.objects[latest][0])["sha"] == SHA_A
    assert world.state.read()["promoted"][MAC] == 1
    assert [e["sha"] for e in world.state.read()["history"]["public"][MAC]] == [SHA_A]

    world.state.set_hold(True, "wait")
    world.due()
    world.state.set_hold(False)
    world.state.set_public(False)
    world.due()
    assert json.loads(world.store.objects[latest][0])["sha"] == SHA_A
    world.state.set_public(True)
    world.due()
    data = world.store.objects[channel][0]
    m = manifest.parse(data)
    minisign.verify(KEY.public(), data, world.store.objects[channel + ".sig"][0])
    assert (m.sha, m.serial) == (SHA_B, 3)
    assert json.loads(world.store.objects[latest][0]) == {
        "platform": MAC,
        "sha": SHA_B,
        "serial": 3,
        "installer": world.installer(MAC, SHA_B),
    }
    assert world.state.read()["promoted"][MAC] == 2
    assert [e["serial"] for e in world.state.read()["history"]["public"][MAC]] == [1, 3]


def test_an_expired_public_publisher_cannot_replace_a_newer_pointer(
    world: World,
) -> None:
    world.canary(MAC, SHA_A)
    world.later(1)
    world.canary(MAC, SHA_B)
    latest = promote.latest_key(MAC)

    def replace_expired_publisher() -> None:
        world.later(1)
        promote.promote_now(world.store, world.state, world.signer, SHA_B, world.clock)

    world.store.before_put[latest] = replace_expired_publisher
    with pytest.raises(promote.Refused, match="lease was replaced"):
        promote.promote_now(world.store, world.state, world.signer, SHA_A, world.clock)

    channel = manifest.channel_key(promote.PUBLIC, MAC)
    data = world.store.objects[channel][0]
    minisign.verify(KEY.public(), data, world.store.objects[channel + ".sig"][0])
    assert (manifest.parse(data).sha, manifest.parse(data).serial) == (SHA_B, 2)
    assert json.loads(world.store.objects[latest][0])["sha"] == SHA_B
    assert world.state.read()["promoted"][MAC] == 2
    assert [e["sha"] for e in world.state.read()["history"]["public"][MAC]] == [SHA_B]


def test_status_lists_hold_and_eligibility(world: World) -> None:
    world.canary(MAC, SHA_A)
    world.state.set_hold(True, "save bug")
    world.later(3)
    lines = promote.status_lines(world.state.read(), world.clock())
    assert "hold: on: save bug" in lines
    assert "public channel: on" in lines
    assert f"canary {MAC}: aaaaaaaaaaaa serial 1, 3.0 h old" in lines
    assert f"canary {MAC} serial 1 aaaaaaaaaaaa: eligible in 9.0 h" in lines
    assert f"public {WIN}: nothing published" in lines


class Response:
    def __init__(self, body: bytes) -> None:
        self.body: bytes = body

    def __enter__(self) -> "Response":
        return self

    def __exit__(self, *args: object) -> None:
        pass

    def read(self) -> bytes:
        return self.body


def test_sentry_asks_for_the_release_and_never_leaks_the_token() -> None:
    have = secrets.fake(
        {"sentry_org": "o", "sentry_project": "vellum", "sentry_token": "tok-secret"}
    )
    seen: list[Any] = []

    def opener(request, timeout):  # type: ignore
        seen.append(request)
        return Response(b'[{"id": "1"}]')

    crashed, why = sentry.crash_reported(SHA_A, have, opener)
    assert crashed is True and "tok-secret" not in why
    assert f"query=release%3A{SHA_A}" in seen[0].full_url
    assert seen[0].get_header("Authorization") == "Bearer tok-secret"
    assert sentry.crash_reported(SHA_A, have, lambda r, t: Response(b"[]"))[0] is False

    def failing(request, timeout):  # type: ignore
        raise OSError("down")

    assert sentry.crash_reported(SHA_A, have, failing)[0] is None


def test_commands_without_secrets_print_not_configured(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    file = tmp_path / "secrets.toml"
    file.write_text("")
    os.chmod(file, 0o600)
    monkeypatch.setenv("VELLUM_SECRETS", str(file))
    args = argparse.Namespace(due=True, sha=None, force=False)
    assert cli.promote_command(args) == 0
    assert "not configured: r2_account_id" in capsys.readouterr().out
