from __future__ import annotations

import re

from vellum_tools.paths import REPO
from vellum_tools.publish.page import CACHE_CONTROL, SITE_DIR, publish_page
from vellum_tools.publish.store import MemoryStore

NOTICE: str = (
    "Vellum operates independently, is not affiliated with or endorsed by "
    "Wizards of the Coast, and does not distribute card images or artwork."
)
REPO_URL: str = "https://github.com/thurn/vellum"
URL_RE: re.Pattern[str] = re.compile(r"https?://[^\s\"'<>]+")


def _site_texts() -> dict[str, str]:
    return {
        path.relative_to(SITE_DIR).as_posix(): path.read_text(encoding="utf-8")
        for path in sorted(SITE_DIR.rglob("*"))
        if path.is_file()
    }


def test_notice_and_readme() -> None:
    texts = _site_texts()
    assert NOTICE in texts["index.html"]
    assert NOTICE in texts["licenses.html"]
    readme_head = " ".join(
        (REPO / "README.md").read_text(encoding="utf-8").splitlines()[:10]
    )
    assert NOTICE in readme_head


def _list_items(html: str) -> list[str]:
    items = re.findall(r"<li>(.*?)</li>", html, re.S)
    return [" ".join(re.sub(r"<[^>]+>", "", item).split()) for item in items]


def test_licenses_and_credits_present() -> None:
    licenses = (SITE_DIR / "licenses.html").read_text(encoding="utf-8")
    items = _list_items(licenses)
    ofl = "Licensed under the SIL Open Font License 1.1."
    # Each shipped font needs its own entry with an attribution and the license,
    # not just its name somewhere on the page.
    for name, attribution in (
        ("Cinzel", "Copyright 2020 The Cinzel Project Authors"),
        ("Crimson Pro", "Copyright 2018 The Crimson Pro Project Authors"),
        ("Open Sans", "Copyright 2020 The Open Sans Project Authors"),
        ("symbols", "By Andrew Gioia"),
        ("Tinos", "Copyright 2026 The Tinos Project Authors"),
        ("LocaleNames", "Language-name font"),
        ("LocaleNames Latin", "Copyright 2022 The Noto Project Authors"),
        ("Noto Sans JP", "The Noto Project Authors"),
    ):
        entry = [i for i in items if i.split(" — ")[0].split(" (")[0] == name]
        assert len(entry) == 1, f"no single credit entry for {name}"
        assert attribution in entry[0], f"{name} lacks attribution"
        assert ofl in entry[0], f"{name} lacks its license"
    for audio in (
        "Not Jam Music Pack — NotJam — CC0.",
        "Not Jam Music Pack 2 — NotJam — CC0.",
        "Casino Audio — Kenney — CC0.",
        "Interface Sounds — Kenney — CC0.",
        "Impact Sounds — Kenney — CC0.",
        "RPG Audio — Kenney — CC0.",
        "UI Audio — Kenney — CC0.",
    ):
        assert audio in items
    assert any(i.startswith("Phosphor Icons") and "MIT License" in i for i in items)


def test_no_external_urls_or_disallowed_names() -> None:
    for name, text in _site_texts().items():
        urls = URL_RE.findall(text)
        assert all(u == REPO_URL for u in urls), f"unexpected URL in {name}: {urls}"
        lowered = text.replace(REPO_URL, "").lower()
        assert "fan content" not in lowered, f"found 'Fan Content' in {name}"
        assert "derek" not in lowered, f"found 'Derek' in {name}"
        assert "thurn" not in lowered, f"found 'Thurn' in {name}"


def test_publish_page_uploads_expected_headers() -> None:
    store = MemoryStore()
    lines: list[str] = []
    uploaded = publish_page(store, dry_run=False, out=lines.append)

    assert sorted(key for key, _, _ in uploaded) == [
        "index.html",
        "licenses.html",
        "page.js",
        "releases.html",
        "releases.js",
        "style.css",
    ]
    expected_types = {
        "index.html": "text/html; charset=utf-8",
        "licenses.html": "text/html; charset=utf-8",
        "page.js": "application/javascript; charset=utf-8",
        "releases.html": "text/html; charset=utf-8",
        "releases.js": "application/javascript; charset=utf-8",
        "style.css": "text/css; charset=utf-8",
    }
    for key, expected_type in expected_types.items():
        data, _, content_type, cache_control = store.objects[key]
        assert data == (SITE_DIR / key).read_bytes()
        assert content_type == expected_type
        assert cache_control == CACHE_CONTROL


def test_publish_page_dry_run_does_not_write() -> None:
    store = MemoryStore()
    lines: list[str] = []
    listed = publish_page(store, dry_run=True, out=lines.append)
    assert len(listed) == 6
    assert store.objects == {}
    assert len(lines) == 6
    assert any(line.startswith("index.html (") for line in lines)
