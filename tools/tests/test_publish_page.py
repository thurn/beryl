from __future__ import annotations

import re

from beryl_tools.paths import REPO
from beryl_tools.publish.page import CACHE_CONTROL, SITE_DIR, publish_page
from beryl_tools.publish.store import MemoryStore

NOTICE: str = (
    "Beryl operates independently, is not affiliated with or endorsed by "
    "Wizards of the Coast, and does not distribute card images or artwork."
)
REPO_URL: str = "https://github.com/thurn/beryl"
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


def test_licenses_and_credits_present() -> None:
    licenses = (SITE_DIR / "licenses.html").read_text(encoding="utf-8")
    for expected in (
        "Cinzel",
        "Crimson Pro",
        "Open Sans",
        "Tinos",
        "symbols",
        "SIL Open Font License 1.1",
        "Not Jam Music Pack",
        "Not Jam Music Pack 2",
        "Casino Audio",
        "Interface Sounds",
        "Impact Sounds",
        "RPG Audio",
        "UI Audio",
        "CC0",
        "Phosphor Icons",
        "MIT License",
    ):
        assert expected in licenses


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
        "style.css",
    ]
    expected_types = {
        "index.html": "text/html; charset=utf-8",
        "licenses.html": "text/html; charset=utf-8",
        "page.js": "application/javascript; charset=utf-8",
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
    assert len(listed) == 4
    assert store.objects == {}
    assert len(lines) == 4
    assert any(line.startswith("index.html (") for line in lines)
