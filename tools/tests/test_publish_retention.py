import json
from dataclasses import replace
from datetime import datetime, timezone

from vellum_tools.publish import manifest, minisign, promote, retention, rollback
from vellum_tools.publish.manifest import FileEntry, Manifest
from vellum_tools.publish.state import ChannelState, Refused
from vellum_tools.publish.store import MemoryStore
from vellum_tools.publish.versions import Signer, publish_body, write_version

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
            FileEntry("libvellum_game.dylib", own_file(n), 10),
            FileEntry("cards.store", SHARED, 10),
        ],
        bad=[],
    )


def upload(store: MemoryStore, m: Manifest) -> None:
    write_version(store, SIGNER, m, NOW)
    for f in m.files:
        store.put(f"files/{f.sha256}", b"x", "application/octet-stream", "")
    store.put(f"installers/{MAC}/{m.sha[:12]}/Vellum.dmg", b"x", "", "")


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
    deleted = retention.run(store, state, out=lambda _: None)
    assert sorted(deleted) == sorted(
        [
            f"files/{own_file(1)}",
            f"versions/{MAC}/{sha(1)}.json",
            f"versions/{MAC}/{sha(1)}.json.sig",
            f"installers/{MAC}/{sha(1)[:12]}/Vellum.dmg",
        ]
    )
    assert store.exists(f"files/{own_file(2)}")
    assert store.exists(f"files/{SHARED}")
    for key in ("index.html", "style.css", "channel/state.json"):
        assert store.exists(key)


@pytest.mark.parametrize("operation", ["promote", "rollback"])
def test_a_successful_publish_sweeps_old_versions(operation: str) -> None:
    store, state = fifteen()
    if operation == "promote":
        assert promote.promote_now(store, state, SIGNER, sha(15), lambda: NOW) == [1]
    else:
        assert rollback.rollback(store, state, SIGNER, sha(13), NOW)[0].sha == sha(13)
    assert not store.exists(f"versions/{MAC}/{sha(1)}.json")
    assert not store.exists(f"files/{own_file(1)}")
    assert store.exists(f"files/{SHARED}")


def test_publish_sweeps_while_another_platform_is_uploading() -> None:
    store, state = fifteen()
    linux = "linux-x64"
    staged_sha = sha(20)
    staged_file = f"files/{own_file(20)}"
    reused_file = f"files/{own_file(1)}"
    installer = f"installers/{linux}/{staged_sha[:12]}/1/Vellum.sh"

    with ChannelState(store).protect(linux, staged_sha, [own_file(20), own_file(1)]):
        store.put(staged_file, b"staged bytes", "application/octet-stream", "")
        store.put(installer, b"staged installer", "application/octet-stream", "")
        assert not store.exists(f"versions/{linux}/{staged_sha}.json")

        assert promote.promote_now(store, state, SIGNER, sha(15), lambda: NOW) == [1]

        assert not store.exists(f"versions/{MAC}/{sha(1)}.json")
        assert not store.exists(f"installers/{MAC}/{sha(1)[:12]}/Vellum.dmg")
        assert store.exists(staged_file)
        assert store.exists(reused_file)
        assert store.exists(installer)
    assert state.read()["staged"] == {}


def test_new_upload_cannot_claim_a_file_after_retention_lists_it() -> None:
    class InterleavedStore(MemoryStore):
        def delete(self, key: str) -> None:
            other_state = ChannelState(self)
            with pytest.raises(Refused, match="retention is sweeping"):
                with other_state.protect("linux-x64", sha(20), [own_file(1)]):
                    pytest.fail("staging began before the sweep finished")
            super().delete(key)

    old, _ = fifteen()
    store = InterleavedStore()
    store.objects = dict(old.objects)
    state = ChannelState(store)

    assert f"files/{own_file(1)}" in retention.run(store, state)
    with ChannelState(store).protect("linux-x64", sha(20), [own_file(1)]):
        assert not store.exists(f"files/{own_file(1)}")


def test_public_and_latest_json_keep_their_versions() -> None:
    store, state = fifteen()
    publish(store, state, "public", version(1))
    store.put(f"installers/{MAC}/old/Vellum-0.dmg", b"x", "", "")
    store.put(
        f"installers/{MAC}/latest.json",
        json.dumps({"installer": f"installers/{MAC}/old/Vellum-0.dmg"}).encode(),
        "application/json",
        "",
    )
    assert retention.run(store, state, out=lambda _: None) == []


def test_a_publish_in_progress_is_kept() -> None:
    store, state = fifteen()
    upload(store, version(20))
    deleted = retention.plan(store, state.read())
    assert f"versions/{MAC}/{sha(20)}.json" not in deleted
    assert f"files/{own_file(20)}" not in deleted


def test_an_interrupted_nightly_keeps_its_seed_after_a_later_promotion() -> None:
    store, state = fifteen()
    serial = state.next_serial("canary", MAC)
    staged = replace(version(20), serial=serial)
    upload(store, staged)

    assert promote.promote_now(store, state, SIGNER, sha(15), lambda: NOW) == [1]

    assert store.exists(f"versions/{MAC}/{staged.sha}.json")
    assert store.exists(f"files/{own_file(20)}")


def test_an_unrecorded_live_manifest_keeps_its_files() -> None:
    store, state = fifteen()
    live = manifest.channel_key("public", MAC)
    store.put(live, manifest.to_bytes(version(1)), "application/json", "")
    assert retention.run(store, state, out=lambda _: None) == []


def test_dry_run_deletes_nothing() -> None:
    store, state = fifteen()
    before = dict(store.objects)
    lines: list[str] = []
    retention.run(store, state, dry_run=True, out=lines.append)
    assert store.objects == before
    assert f"would delete files/{own_file(1)}" in lines


class FailingListing(MemoryStore):
    def list(self, prefix: str) -> list[str]:
        if prefix == "installers/":
            raise ConnectionError("page 2 timed out")
        return super().list(prefix)


def test_a_failed_listing_deletes_nothing() -> None:
    good, _ = fifteen()
    store = FailingListing()
    store.objects = dict(good.objects)
    before = dict(store.objects)
    with pytest.raises(retention.RetentionError, match="installers/"):
        retention.run(store, ChannelState(store), out=lambda _: None)
    assert store.objects == before


def test_an_unreadable_body_deletes_nothing() -> None:
    store, state = fifteen()
    store.put(f"versions/{MAC}/{sha(9)}.json", b"{", "application/json", "")
    before = dict(store.objects)
    with pytest.raises(retention.RetentionError, match="unreadable"):
        retention.run(store, state, out=lambda _: None)
    assert store.objects == before
