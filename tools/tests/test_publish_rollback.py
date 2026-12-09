import json
from datetime import datetime, timezone
from vellum_tools.publish import manifest, minisign
from vellum_tools.publish.manifest import FileEntry, Manifest
from vellum_tools.publish.rollback import Refused, rollback
from vellum_tools.publish.state import ChannelState
from vellum_tools.publish.store import MemoryStore
from vellum_tools.publish.versions import (
    Signer,
    latest_key,
    publish_body,
    write_version,
)

import pytest

MAC: str = "macos-arm64"
OLD: str = "a" * 40
NEW: str = "b" * 40
SECRET: minisign.SecretKey = minisign.generate()
SIGNER: Signer = Signer(SECRET)
NOW: datetime = datetime(2026, 12, 3, tzinfo=timezone.utc)


def publish(
    store: MemoryStore,
    state: ChannelState,
    channel: str,
    m: Manifest,
    published_at: str | None = None,
) -> None:
    """Publishes the stored body of `m` to `channel` as the nightly or a promotion would."""
    body = store.objects[f"versions/{m.platform}/{m.sha}.json"][0]
    store.put(f"installers/{MAC}/{m.sha[:12]}/Vellum.dmg", b"dmg", "", "")
    publish_body(
        store,
        state,
        SIGNER,
        channel,
        m.platform,
        body,
        NOW,
        lambda s: None,
        published_at or m.built_at,
    )


def body(sha: str, day: int, save_format: int) -> Manifest:
    return manifest.build(
        serial=1,
        sha=sha,
        built_at=f"2026-12-{day:02}T10:00:00Z",
        platform=MAC,
        interface=(1, 3),
        save_format=save_format,
        files=[FileEntry("libvellum_game.dylib", sha[0] * 64, 10)],
        bad=[],
    )


def published(new_save_format: int) -> tuple[MemoryStore, ChannelState]:
    """OLD then NEW published to canary and public."""
    store = MemoryStore()
    state = ChannelState(store)
    for b in (body(OLD, 1, 16), body(NEW, 2, new_save_format)):
        write_version(store, SIGNER, b, NOW)
        for channel in ("canary", "public"):
            publish(store, state, channel, b)
    return store, state


def test_a_rollback_across_a_save_format_is_refused_and_writes_nothing() -> None:
    store, state = published(new_save_format=17)
    before = dict(store.objects)
    with pytest.raises(Refused, match="save format"):
        rollback(store, state, SIGNER, OLD, NOW)
    assert store.objects == before


def test_a_rollback_publishes_a_higher_serial_and_marks_the_commit_left_bad() -> None:
    store, state = published(new_save_format=16)
    written = rollback(store, state, SIGNER, OLD, NOW)
    assert sorted(m.serial for m in written) == [3, 3]
    for channel in ("canary", "public"):
        key = manifest.channel_key(channel, MAC)
        data = store.objects[key][0]
        m = manifest.parse(data)
        assert (m.sha, m.serial, m.bad) == (OLD, 3, (NEW,))
        assert m.files == body(OLD, 1, 16).files
        minisign.verify(SECRET.public(), data, store.objects[key + ".sig"][0])
    assert state.read()["bad"] == [NEW]
    latest = json.loads(store.objects[latest_key(MAC)][0])
    assert (latest["sha"], latest["serial"]) == (OLD, 3)


def test_an_unpublished_commit_is_refused() -> None:
    store, state = published(new_save_format=16)
    before = dict(store.objects)
    with pytest.raises(Refused, match="never published"):
        rollback(store, state, SIGNER, "c" * 40, NOW)
    assert store.objects == before


def test_a_channel_already_on_the_older_commit_is_left_alone() -> None:
    store = MemoryStore()
    state = ChannelState(store)
    old, new = body(OLD, 1, 16), body(NEW, 2, 16)
    for b in (old, new):
        write_version(store, SIGNER, b, NOW)
    publish(store, state, "public", old)
    publish(store, state, "canary", old)
    publish(store, state, "canary", new)
    written = rollback(store, state, SIGNER, OLD, NOW)
    assert len(written) == 1
    assert state.read()["serials"] == {"canary": {MAC: 3}, "public": {MAC: 1}}


def test_a_promoted_channel_is_rolled_back_although_its_history_holds_publish_times() -> (
    None
):
    # A promotion records when it published, which is later than both versions were built.
    store = MemoryStore()
    state = ChannelState(store)
    old, new = body(OLD, 1, 16), body(NEW, 2, 16)
    for b in (old, new):
        write_version(store, SIGNER, b, NOW)
        publish(store, state, "canary", b)
    publish(store, state, "public", old, "2026-12-05T10:00:00Z")
    publish(store, state, "public", new, "2026-12-06T10:00:00Z")
    written = rollback(store, state, SIGNER, OLD, NOW)
    assert sorted(m.serial for m in written) == [3, 3]
    public = manifest.parse(store.objects[manifest.channel_key("public", MAC)][0])
    assert (public.sha, public.bad) == (OLD, (NEW,))
