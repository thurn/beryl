from datetime import datetime, timedelta, timezone

from vellum_tools import secrets
from vellum_tools.publish import cli as publish_cli
from vellum_tools.publish.pack_windows import SECRETS_KEYS as WINDOWS_SIGNING_KEYS
from vellum_tools.publish.state import STATE_KEY, ChannelState, Conflict
from vellum_tools.publish.store import MemoryStore, PreconditionFailed, MUST_NOT_EXIST

import pytest


def test_serial_rises_on_every_publish() -> None:
    state = ChannelState(MemoryStore())
    assert [state.next_serial("canary", "mac") for _ in range(3)] == [1, 2, 3]
    assert state.next_serial("canary", "win") == 1
    assert state.read()["serials"]["canary"] == {"mac": 3, "win": 1}


def test_lowering_a_serial_is_refused() -> None:
    state = ChannelState(MemoryStore())
    state.next_serial("canary", "mac")
    with pytest.raises(ValueError):
        state.update(lambda s: s["serials"]["canary"].update(mac=0))


class RacingStore(MemoryStore):
    """Lets another publisher write just before this one's first `put`."""

    def __init__(self, races: int) -> None:
        super().__init__()
        self.races = races

    def put(self, key, data, content_type, cache_control, if_match=None):  # type: ignore
        if self.races and if_match is not None:
            self.races -= 1
            rival = ChannelState(MemoryStore())
            rival.store = self  # same store, bypassing the race
            self.races, saved = 0, self.races
            rival.next_serial("canary", "mac")
            self.races = saved
        return super().put(key, data, content_type, cache_control, if_match)


def test_lost_write_is_retried() -> None:
    store = RacingStore(races=2)
    state = ChannelState(store)
    # Two rivals get in first; this publisher reads again and still gets a new number.
    assert state.next_serial("canary", "mac") == 3
    assert state.read()["serials"]["canary"]["mac"] == 3


def test_gives_up_after_repeated_conflicts() -> None:
    store = RacingStore(races=100)
    with pytest.raises(Conflict):
        ChannelState(store).next_serial("canary", "mac")


def test_conditional_put() -> None:
    store = MemoryStore()
    etag = store.put("k", b"1", "t", "c", if_match=MUST_NOT_EXIST)
    with pytest.raises(PreconditionFailed):
        store.put("k", b"2", "t", "c", if_match=MUST_NOT_EXIST)
    with pytest.raises(PreconditionFailed):
        store.put("k", b"2", "t", "c", if_match="stale")
    store.put("k", b"2", "t", "c", if_match=etag)
    assert store.get("k") is not None and store.get("k")[0] == b"2"  # type: ignore


def test_hold_public_bad_and_history() -> None:
    store = MemoryStore()
    state = ChannelState(store)
    assert state.read()["public_on"] is False
    state.set_hold(True, "crash")
    state.set_public(True)
    state.mark_bad("abc")
    state.mark_bad("abc")
    for i in range(35):
        state.record_publish("canary", "mac", i, f"sha{i}", "2026-12-03T00:00:00Z", 1)
    read = state.read()
    assert read["hold"] == {"on": True, "reason": "crash"}
    assert read["public_on"] is True and read["bad"] == ["abc"]
    history = read["history"]["canary"]["mac"]
    assert len(history) == 30 and history[0]["sha"] == "sha5"
    assert set(history[0]) == {"serial", "sha", "published_at", "save_format"}
    state.set_hold(False)
    assert state.read()["hold"] == {"on": False, "reason": ""}
    assert store.exists(STATE_KEY)


def test_expired_publisher_is_replaced_and_cannot_clear_the_new_lease() -> None:
    store = MemoryStore()
    state = ChannelState(store)
    now = datetime(2026, 12, 1, tzinfo=timezone.utc)
    first = state.publishing("canary", "mac", now)
    first.__enter__()
    original = state.read()["publishing"]["canary/mac"]
    expiry = now + timedelta(minutes=10)
    assert datetime.fromisoformat(original["expires_at"]) == expiry

    with ChannelState(store).publishing("canary", "mac", expiry):
        replacement = state.read()["publishing"]["canary/mac"]
        assert replacement["token"] != original["token"]
        first.__exit__(None, None, None)
        assert state.read()["publishing"]["canary/mac"] == replacement

    assert state.read()["publishing"] == {}


def test_store_basics() -> None:
    store = MemoryStore()
    store.put("a/1", b"x", "t", "c")
    store.put("b/1", b"y", "t", "c")
    assert store.list("a/") == ["a/1"] and store.exists("b/1")
    store.delete("a/1")
    assert store.get("a/1") is None


def test_check_secrets_runs_unconfigured(monkeypatch, tmp_path, capsys) -> None:  # type: ignore
    monkeypatch.setenv("VELLUM_SECRETS", str(tmp_path / "none.toml"))
    assert publish_cli.check_secrets(None) == 0  # type: ignore
    assert "not configured" in capsys.readouterr().out


def test_check_secrets_reports_release_key_names(monkeypatch, capsys) -> None:  # type: ignore
    monkeypatch.setattr(
        secrets,
        "load",
        lambda: secrets.fake(
            dict.fromkeys((*WINDOWS_SIGNING_KEYS, "manifest_public_key"), "fake-value")
        ),
    )
    assert publish_cli.check_secrets(None) == 0  # type: ignore
    lines = capsys.readouterr().out.splitlines()
    missing = next(line for line in lines if line.startswith("not configured:"))
    for key in (*WINDOWS_SIGNING_KEYS, "manifest_public_key"):
        assert f"present: {key}" in lines
    for key in ("sentry_dsn", "posthog_project_key", "public_host"):
        assert f"missing: {key}" in lines
        assert key not in missing
    assert all(
        "fake-value" not in line and "azure_metadata_path" not in line for line in lines
    )
