import json
from datetime import datetime, timezone

from beryl_tools.publish import manifest, minisign, retention
from beryl_tools.publish.manifest import FileEntry, Manifest
from beryl_tools.publish.state import ChannelState
from beryl_tools.publish.store import MemoryStore
from beryl_tools.publish.versions import Signer, publish_body, write_version

import pytest

MAC: str = "macos-arm64"
SECRET: minisign.SecretKey = minisign.generate()
SIGNER: Signer = Signer(SECRET)
NOW: datetime = datetime(2026, 12, 3, tzinfo=timezone.utc)


def publish(store: MemoryStore, state: ChannelState, channel: str, m: Manifest) -> None:
    """Publishes the stored body of `m` to `channel` as the nightly or a promotion would."""
    body = store.objects[f"versions/{m.platform}/{m.sha}.json"][0]
    publish_body(
        store, state, SIGNER, channel, m.platform, body, NOW, lambda s: None, m.built_at
    )


SHARED: str = "f" * 64


def sha(n: int) -> str:
    return f"{n:02x}" * 20


def own_file(n: int) -> str:
    return f"{n:064x}"


def version(n: int) -> Manifest:
    return manifest.build(
        serial=1,
        sha=sha(n),
        built_at=f"2026-11-{n:02}T10:00:00Z",
        platform=MAC,
        interface=(1, 3),
        save_format=16,
        files=[
            FileEntry("libberyl_game.dylib", own_file(n), 10),
            FileEntry("cards.store", SHARED, 10),
        ],
        bad=[],
    )


def upload(store: MemoryStore, m: Manifest) -> None:
    write_version(store, SIGNER, m, NOW)
    for f in m.files:
        store.put(f"files/{f.sha256}", b"x", "application/octet-stream", "")
    store.put(f"installers/{MAC}/{m.sha[:12]}/Beryl.dmg", b"x", "", "")


def fifteen() -> tuple[MemoryStore, ChannelState]:
    """Fifteen versions published to canary, oldest first, plus the page and its assets."""
    store = MemoryStore()
    state = ChannelState(store)
    for n in range(1, 16):
        upload(store, version(n))
        publish(store, state, "canary", version(n))
    store.put("index.html", b"<html>", "text/html", "")
    store.put("style.css", b"", "text/css", "")
    return store, state


def test_the_oldest_of_fifteen_versions_is_deleted() -> None:
    store, state = fifteen()
    deleted = retention.run(store, state.read(), out=lambda _: None)
    assert sorted(deleted) == sorted(
        [
            f"files/{own_file(1)}",
            f"versions/{MAC}/{sha(1)}.json",
            f"versions/{MAC}/{sha(1)}.json.sig",
            f"installers/{MAC}/{sha(1)[:12]}/Beryl.dmg",
        ]
    )
    assert store.exists(f"files/{own_file(2)}")
    assert store.exists(f"files/{SHARED}")
    for key in ("index.html", "style.css", "channel/state.json"):
        assert store.exists(key)


def test_public_and_latest_json_keep_their_versions() -> None:
    store, state = fifteen()
    publish(store, state, "public", version(1))
    store.put(f"installers/{MAC}/old/Beryl-0.dmg", b"x", "", "")
    store.put(
        f"installers/{MAC}/latest.json",
        json.dumps({"installer": f"installers/{MAC}/old/Beryl-0.dmg"}).encode(),
        "application/json",
        "",
    )
    assert retention.run(store, state.read(), out=lambda _: None) == []


def test_a_publish_in_progress_is_kept() -> None:
    store, state = fifteen()
    upload(store, version(20))
    deleted = retention.plan(store, state.read())
    assert f"versions/{MAC}/{sha(20)}.json" not in deleted
    assert f"files/{own_file(20)}" not in deleted


def test_dry_run_deletes_nothing() -> None:
    store, state = fifteen()
    before = dict(store.objects)
    lines: list[str] = []
    retention.run(store, state.read(), dry_run=True, out=lines.append)
    assert store.objects == before
    assert f"would delete files/{own_file(1)}" in lines


class FailingListing(MemoryStore):
    def list(self, prefix: str) -> list[str]:
        if prefix == "installers/":
            raise ConnectionError("page 2 timed out")
        return super().list(prefix)


def test_a_failed_listing_deletes_nothing() -> None:
    good, state = fifteen()
    store = FailingListing()
    store.objects = dict(good.objects)
    before = dict(store.objects)
    with pytest.raises(retention.RetentionError, match="installers/"):
        retention.run(store, ChannelState(store).read(), out=lambda _: None)
    assert store.objects == before


def test_an_unreadable_body_deletes_nothing() -> None:
    store, state = fifteen()
    store.put(f"versions/{MAC}/{sha(9)}.json", b"{", "application/json", "")
    before = dict(store.objects)
    with pytest.raises(retention.RetentionError, match="unreadable"):
        retention.run(store, state.read(), out=lambda _: None)
    assert store.objects == before
