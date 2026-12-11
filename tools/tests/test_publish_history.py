"""Tests for `releases.json`, the list of every published version that the releases page reads:
what a push and an installer add, and what `--rebuild` recovers from an older bucket."""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path
from typing import Any

from vellum_tools.publish import history, manifest, patches, release
from vellum_tools.publish.store import MemoryStore, PreconditionFailed

from .test_publish_release import MAC, SHA, SHA_2, make_release, push


def releases(store: MemoryStore) -> list[dict[str, Any]]:
    return json.loads(store.objects[history.KEY][0])["releases"]


def archived(store: MemoryStore, serial: int) -> manifest.Manifest:
    return manifest.parse(store.objects[patches.archive_key(MAC, serial)][0])


def base_file(sha256: str, size: int, path: str = "lib") -> manifest.FileEntry:
    return manifest.FileEntry(path, sha256, size)


def version(serial: int, *files: manifest.FileEntry) -> manifest.Manifest:
    return manifest.Manifest(
        format=manifest.FORMAT,
        serial=serial,
        sha=SHA,
        built_at="2026-12-09T20:00:00Z",
        platform=MAC,
        interface=(2, 5),
        save_format=16,
        files=files,
    )


def test_an_update_counts_the_patch_then_the_copy_then_the_file() -> None:
    store = MemoryStore()
    old_lib, kept = base_file("a" * 64, 900), base_file("b" * 64, 50, "kept")
    new_lib, copied = base_file("c" * 64, 1000), base_file("d" * 64, 400, "new")
    raw = base_file("e" * 64, 300, "raw")
    optional = manifest.FileEntry("ja", "f" * 64, 7000, "cards-ja")
    store.put(f"files/{new_lib.sha256}.from-{old_lib.sha256}", b"p" * 30, "", "")
    store.put(f"files/{new_lib.sha256}.zst", b"z" * 200, "", "")
    store.put(f"files/{copied.sha256}.zst", b"z" * 120, "", "")
    store.put(f"files/{raw.sha256}", b"r" * 300, "", "")

    size = history.download_size(
        store,
        version(2, new_lib, kept, copied, raw, optional),
        version(1, old_lib, kept),
    )

    # The unchanged file and the optional group cost nothing.
    assert size == 30 + 120 + 300
    assert history.download_size(store, version(2, new_lib), None) is None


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
    # Nothing was published before the installer, so it has no update to measure.
    assert installer["download"] is None
    assert update["download"] is not None
    assert update["download"] == history.download_size(
        store, second, archived(store, 1)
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
        "download": None,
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
