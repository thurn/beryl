import json
from pathlib import Path

from vellum_tools import thread_starts

CRATE = "client/crates/vellum_host"


def write(root: Path, rel: str, text: str) -> None:
    (root / rel).parent.mkdir(parents=True, exist_ok=True)
    (root / rel).write_text(text)


def allow(root: Path, files: dict[str, int]) -> None:
    entries = {p: {"count": c, "reason": "test"} for p, c in files.items()}
    write(root, thread_starts.ALLOWLIST, json.dumps({"files": entries}))


def test_listed_starts_pass_and_test_code_is_exempt(tmp_path: Path) -> None:
    write(tmp_path, f"{CRATE}/src/a.rs", "fn f() { std::thread::spawn(|| ()); }\n")
    write(tmp_path, f"{CRATE}/src/b.rs", "// thread::spawn(\nfn g() {}\n")
    write(
        tmp_path,
        f"{CRATE}/src/c.rs",
        "fn h() {}\n#[cfg(test)]\nmod t { fn x() { thread::spawn(|| ()); } }\n",
    )
    write(tmp_path, f"{CRATE}/tests/all/d.rs", "fn t() { thread::spawn(|| ()); }\n")
    allow(tmp_path, {f"{CRATE}/src/a.rs": 1})
    assert thread_starts.check(tmp_path) == []


def test_a_new_start_fails(tmp_path: Path) -> None:
    write(tmp_path, f"{CRATE}/src/a.rs", "fn f() { thread::Builder::new(); }\n")
    allow(tmp_path, {})
    found = thread_starts.check(tmp_path)
    assert len(found) == 1 and "spawn_named" in found[0]


def test_the_allowlist_may_only_shrink(tmp_path: Path) -> None:
    write(tmp_path, f"{CRATE}/src/a.rs", "fn f() { thread::spawn(|| ()); }\n")
    allow(tmp_path, {f"{CRATE}/src/a.rs": 2, f"{CRATE}/src/gone.rs": 1})
    assert len(thread_starts.check(tmp_path)) == 2
    write(
        tmp_path,
        f"{CRATE}/src/a.rs",
        "fn f() { thread::spawn(|| ()); thread::spawn(|| ()); }\nfn g() { thread::spawn(|| ()); }\n",
    )
    allow(tmp_path, {f"{CRATE}/src/a.rs": 1})
    assert "up from 1" in thread_starts.check(tmp_path)[0]
