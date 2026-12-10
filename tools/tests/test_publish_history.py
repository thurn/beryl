"""Tests for `releases.json`, the list of every published version that the releases page reads:
what a push and an installer add, and what `--rebuild` recovers from an older bucket."""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path
from typing import Any

from vellum_tools.publish import history, manifest, release
from vellum_tools.publish.store import MemoryStore, PreconditionFailed

from .test_publish_release import MAC, SHA, SHA_2, make_release, push


def releases(store: MemoryStore) -> list[dict[str, Any]]:
    return json.loads(store.objects[history.KEY][0])["releases"]


def test_each_push_and_installer_is_listed_newest_first(tmp_path: Path) -> None:
    store = MemoryStore()
    push(make_release(tmp_path), store, installer=True)
    second = push(make_release(tmp_path, head=SHA_2), store)

    listed = releases(store)
    assert [(r["serial"], r["kind"], r["commit"]) for r in listed] == [
        (2, "update", SHA_2),
        (1, "installer", SHA),
    ]
    update, installer = listed
    assert update["built_at"] == "2026-12-09T20:00:00Z"
    assert update["interface"] == [2, 5]
    assert update["save_format"] == 16
    # The host's files ride along in the manifest of a later push but are not the version's.
    version = [f for f in second.files if f.group != manifest.HOST_GROUP]
    assert (update["files"], update["size"]) == (
        len(version),
        sum(f.size for f in version),
    )
    assert update["installer"] is None
    image = installer["installer"]
    assert image == json.loads(store.objects[release.latest_key(MAC)][0])["installer"]
    assert installer["installer_size"] == len(store.objects[image][0])
    _, _, content_type, cache_control = store.objects[history.KEY]
    assert (content_type, cache_control) == ("application/json", "public, max-age=300")


def test_an_entry_another_publisher_wrote_meanwhile_is_kept(tmp_path: Path) -> None:
    store: MemoryStore = MemoryStore()
    push(make_release(tmp_path), store)
    original: Callable[..., str] = store.put
    raced = False

    def racing_put(key: str, *args: Any, **kwargs: Any) -> str:
        nonlocal raced
        if key == history.KEY and not raced:
            raced = True
            other = history.Entry(
                99,
                "linux-x64",
                "update",
                "e" * 40,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            entries, _ = history.read(store)
            original(
                key,
                history.to_bytes(entries + [other]),
                "application/json",
                history.CACHE_CONTROL,
            )
            raise PreconditionFailed(key)
        return original(key, *args, **kwargs)

    store.put = racing_put  # pyre-ignore[8]
    push(make_release(tmp_path, head=SHA_2), store)

    assert [(r["serial"], r["platform"]) for r in releases(store)] == [
        (99, "linux-x64"),
        (2, MAC),
        (1, MAC),
    ]


def test_rebuild_recovers_installer_folders_and_the_served_manifest(
    tmp_path: Path,
) -> None:
    store = MemoryStore()
    push(make_release(tmp_path), store, installer=True)
    push(make_release(tmp_path, head=SHA_2), store)
    # A bucket from before the history file: only the folders and the channel file remain.
    del store.objects[history.KEY]
    image = f"installers/{MAC}/{SHA[:12]}/1/Vellum-{SHA[:12]}.dmg"
    store.modified[image] = "Wed, 09 Dec 2026 20:05:00 GMT"

    found = history.recover(
        store, lambda prefix: SHA if SHA.startswith(prefix) else None
    )
    history.write(store, found, replace_existing=False)

    update, installer = releases(store)
    assert (update["serial"], update["kind"], update["commit"]) == (2, "update", SHA_2)
    assert update["built_at"] == "2026-12-09T20:00:00Z"
    assert installer == {
        "serial": 1,
        "platform": MAC,
        "kind": "installer",
        "commit": SHA,
        "built_at": "2026-12-09T20:05:00Z",
        "interface": None,
        "save_format": None,
        "files": None,
        "size": None,
        "installer": image,
        "installer_size": len(store.objects[image][0]),
    }


def test_rebuild_keeps_what_the_history_already_knew(tmp_path: Path) -> None:
    store = MemoryStore()
    push(make_release(tmp_path), store, installer=True)
    push(make_release(tmp_path, head=SHA_2), store)
    before = releases(store)

    # The local repository lacks the commit, so the folder names only its prefix.
    history.write(store, history.recover(store, lambda _: None), replace_existing=False)

    assert releases(store) == before


def test_a_served_installer_manifest_adds_its_disk_image(tmp_path: Path) -> None:
    store = MemoryStore()
    push(make_release(tmp_path), store, installer=True)
    del store.objects[history.KEY]

    found = history.recover(store, lambda _: None)

    assert len(found) == 1
    assert found[0].kind == "installer"
    assert found[0].commit == SHA
    assert found[0].save_format == 16
    assert found[0].installer == f"installers/{MAC}/{SHA[:12]}/1/Vellum-{SHA[:12]}.dmg"
