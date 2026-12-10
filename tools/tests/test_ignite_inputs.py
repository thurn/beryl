"""Every Ignite check family declares the Python modules its adapter loads.

A check's input hash covers only what its family declares (docs/ignite.md, "Input hashes"),
so a family whose adapter imports a module it does not declare keeps its cached passes when
that module changes. A family run as `python -m vellum_tools.ignite.<adapter>` loads the
adapter, its parent packages and everything they import when the module is loaded. This test
follows those imports and fails on any module the family's `inputs` do not cover.

Imports inside functions are not followed: the adapters defer orchestration imports that way
on purpose, and following them would make nearly every family read all of `tools/`. A module
read only through such an import is left to the cache audits.
"""

from __future__ import annotations

import ast
import json
import re
import subprocess
import tomllib
from pathlib import Path

from vellum_tools.ignite import python
from vellum_tools.ignite.cygnus_parity import cygnus_inventory, evidence_gaps

REPO: Path = Path(__file__).resolve().parents[2]
ADAPTER: re.Pattern[str] = re.compile(r"-m (vellum_tools\.ignite\.\w+)")


def imported_at_load(module: str, files: dict[str, Path]) -> set[str]:
    """The project modules `module` imports outside functions and `TYPE_CHECKING` blocks,
    with their parent packages."""
    path = files[module]
    package = module if path.name == "__init__.py" else module.rpartition(".")[0]
    names: set[str] = set()
    pending: list[ast.stmt] = list(ast.parse(path.read_text()).body)
    while pending:
        node = pending.pop()
        if isinstance(node, ast.If):
            if "TYPE_CHECKING" not in ast.unparse(node.test):
                pending.extend(node.body + node.orelse)
        elif isinstance(node, ast.Try):
            pending.extend(node.body + node.orelse + node.finalbody)
        elif isinstance(node, ast.Import):
            names.update(alias.name for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            base = node.module or ""
            if node.level:
                parts = package.split(".")
                parts = parts[: len(parts) - (node.level - 1)]
                base = ".".join(parts + ([node.module] if node.module else []))
            names.add(base)
            names.update(f"{base}.{alias.name}" for alias in node.names)
    found: set[str] = set()
    for name in names:
        while name:
            if name in files:
                found.add(name)
            name = name.rpartition(".")[0]
    return found


def closure(adapter: str, files: dict[str, Path]) -> set[str]:
    """Every project module that loading `adapter` loads, `adapter` included."""
    seen: set[str] = set()
    stack = [adapter]
    while stack:
        module = stack.pop()
        if module in seen or module not in files:
            continue
        seen.add(module)
        stack.extend(imported_at_load(module, files))
    return seen


def loaded(adapter: str, files: dict[str, Path]) -> list[str]:
    """The paths, relative to the repository, of the modules in `closure`."""
    return sorted(
        files[m].relative_to(REPO).as_posix() for m in closure(adapter, files)
    )


def pattern(text: str) -> re.Pattern[str]:
    """A manifest path pattern (docs/ignite.md, "Declaring a family") as a regular expression
    that also matches every path below a named directory."""
    out = ""
    i = 0
    while i < len(text):
        if text.startswith("**/", i):
            out, i = out + "(?:.*/)?", i + 3
        elif text.startswith("**", i):
            out, i = out + ".*", i + 2
        elif text[i] == "*":
            out, i = out + "[^/]*", i + 1
        elif text[i] == "?":
            out, i = out + "[^/]", i + 1
        else:
            out, i = out + re.escape(text[i]), i + 1
    return re.compile(out + "(?:/.*)?$")


def undeclared() -> dict[str, list[str]]:
    """For each family with a Python adapter, the modules it loads and does not declare."""
    files = python.project_files(REPO / "tools")
    missing: dict[str, list[str]] = {}
    for manifest in sorted((REPO / "ignite" / "checks").glob("*.toml")):
        families = tomllib.loads(manifest.read_text()).get("family", {})
        for name, family in families.items():
            found = ADAPTER.search(str(family.get("list") or family.get("run") or ""))
            if not found:
                continue
            # A module named in `digest_inputs` is declared too: the family's listing is kept
            # under a hash covering it, and its effect reaches a check through the digest.
            declared = [
                pattern(p)
                for p in [*family["inputs"], *family.get("digest_inputs", [])]
                if not p.startswith("crate")
            ]
            gaps = [
                path
                for path in loaded(found.group(1), files)
                if not any(d.match(path) for d in declared)
            ]
            if gaps:
                missing[f"{manifest.name}: family.{name}"] = gaps
    return missing


def test_every_family_declares_the_modules_its_adapter_loads() -> None:
    assert undeclared() == {}


def test_the_oracle_family_hashes_only_its_run_modules_whole() -> None:
    """Each edit to a module in the oracle family's `inputs` reruns all ~14,400 of its checks,
    while a module that only builds the exported Java and Forge JSON is hashed through each
    check's digest and reruns only the scenarios whose export it changed. In the 7 days to
    2026-12-10, 22 tip rounds reran the whole family for an edit to such a module alone. So
    the family's Python `inputs` are exactly the adapter's `RUN_MODULES`, and every other
    module it loads is a `digest_input` (the test above holds that every one is declared).
    """
    from vellum_tools.ignite import oracle

    family = tomllib.loads((REPO / "ignite/checks/oracle.toml").read_text())["family"][
        "oracle"
    ]
    modules = {p for p in family["inputs"] if p.endswith(".py")}
    assert modules == set(oracle.RUN_MODULES)
    files = python.project_files(REPO / "tools")
    export_only = set(loaded("vellum_tools.ignite.oracle", files)) - modules
    assert export_only <= set(family["digest_inputs"])
    assert "tools/src/vellum_tools/xmage_java.py" in export_only


def test_every_oracle_harness_file_belongs_to_one_engine() -> None:
    """Each engine's checks hash only that engine's harness files, so a harness file that
    `SIDE_GLOBS` matches but no engine names would change no digest when edited."""
    from vellum_tools.ignite import oracle

    found = {
        p.relative_to(REPO).as_posix()
        for g in oracle.SIDE_GLOBS
        for p in REPO.glob(g)
        if p.is_file()
    }
    named = [f for files in oracle.ENGINE_SIDES.values() for f in files]
    assert sorted(named) == sorted(found)


def test_every_in_scope_family_can_run_on_cygnus() -> None:
    _, gaps = cygnus_inventory(REPO)
    assert gaps == []


def test_scenario_edits_require_recording_references_on_linux() -> None:
    name = "recording-references"
    manifest = REPO / "ignite/checks/recording-references.toml"
    family = tomllib.loads(manifest.read_text())["family"][name]
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    assert family["platforms"] == "any"
    assert family["always"]
    assert name in config["machine"]["cygnus"]["families"]
    assert name not in config["pool"]["cloud"]["skips"]
    assert set(family["needs"]) == {"engine-bins", "python-env"}
    assert family["list_needs"] == ["python-env"]
    paths = [pattern(path) for path in family["always_when"]]
    for changed in (
        "engine/cards/cards_2018/dom/damping_sphere.rs",
        "engine/crates/vellum_cards/src/library/costs.rs",
        "data/client/corpus.txt",
    ):
        assert any(p.fullmatch(changed) for p in paths)
    assert not any(p.fullmatch("tools/worker/intake/src/index.ts") for p in paths)


def test_cygnus_evidence_requires_every_listed_check_and_local_measurement() -> None:
    def passed(check: str, machine: str = "cygnus-id") -> dict[str, object]:
        return {
            "check": check,
            "outcome": "pass",
            "cached": False,
            "machine": machine,
            "os": "linux",
            "revision": "verified-tip",
        }

    listings = {"counts": ["counts:rollouts"], "rust": ["rust:a", "rust:b"]}
    expected = {*listings, "exhaust"}
    evidence = {
        "listings": listings,
        "results": [passed("counts:rollouts", "other-linux-id"), passed("rust:a")],
    }
    assert evidence_gaps(expected, evidence, "verified-tip", "cygnus-id", "linux") == [
        "exhaust: no listing or idle sample",
        "counts:rollouts: verdict is from a different verifier or revision",
        "rust:b: missing verdict",
    ]
    evidence = {
        "listings": {**listings, "exhaust": ["exhaust:sample"]},
        "results": [
            passed(check)
            for check in ["counts:rollouts", "rust:a", "rust:b", "exhaust:sample"]
        ],
    }
    assert evidence_gaps(expected, evidence, "verified-tip", "cygnus-id", "linux") == []


def test_the_closure_follows_imports_at_load_and_skips_those_in_functions(
    tmp_path: Path,
) -> None:
    package = tmp_path / "src" / "pkg"
    package.mkdir(parents=True)
    (package / "__init__.py").write_text("")
    (package / "a.py").write_text("from . import b\n\ndef f():\n    from . import c\n")
    (package / "b.py").write_text("import pkg.d\n")
    (package / "c.py").write_text("")
    (package / "d.py").write_text("")
    files = python.project_files(tmp_path)
    assert closure("pkg.a", files) == {"pkg", "pkg.a", "pkg.b", "pkg.d"}


def test_every_crate_input_names_a_workspace_package() -> None:
    """A `crate:` input that names no package leaves every check of its family unresolvable,
    so each would be `incomplete` forever. Cargo package names may use `-` where the
    directory uses `_`."""
    packages: set[str] = set()
    for manifest_path in (
        REPO / "engine" / "Cargo.toml",
        REPO / "Cargo.toml",
        REPO / "ignite" / "Cargo.toml",
    ):
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"]
            + ["--manifest-path", str(manifest_path)],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        packages.update(p["name"] for p in json.loads(out)["packages"])
    named: set[str] = set()
    for manifest in (REPO / "ignite" / "checks").glob("*.toml"):
        parsed = tomllib.loads(manifest.read_text())
        for table in ("family", "product"):
            for entry in parsed.get(table, {}).values():
                for p in entry.get("inputs", []) + entry.get("digest_inputs", []):
                    if p.startswith("crate:"):
                        named.add(p.removeprefix("crate:"))
                    elif p.startswith("crate-lib:"):
                        named.add(p.removeprefix("crate-lib:"))
    assert named - packages == set()


def test_engine_bins_uses_crate_lib_and_omits_non_compile_inputs() -> None:
    """`engine-bins` compiles only libraries and binaries, never test targets or runtime-only
    decks, so its inputs use `crate-lib:` and exclude test/runtime-only data files."""
    manifest = tomllib.loads((REPO / "ignite" / "checks" / "rust.toml").read_text())
    inputs = manifest["product"]["engine-bins"]["inputs"]
    assert not [p for p in inputs if p.startswith("crate:")]
    assert "crate-lib:vellum_cli_main" in inputs
    assert "crate-lib:vellum_cards" in inputs
    assert "crate-lib:vellum_workspace_hack" in inputs
    assert "data/table-commands.json" not in inputs
    assert "docs/sample-decks/**" not in inputs
    assert "data/deck-printings.csv" in inputs


def test_engine_clippy_tracks_embedded_data_and_skips_runtime_decks() -> None:
    """Clippy builds test targets that embed data. Both the product and family can
    reuse their results when only runtime data changes."""
    manifest = tomllib.loads((REPO / "ignite" / "checks" / "rust.toml").read_text())
    product = manifest["product"]["clippy"]
    family = manifest["family"]["clippy"]
    assert "clippy" in family["needs"]
    compile_inputs = [pattern(p) for p in product["inputs"]]
    embedded = [
        "data/card-store.tsv",
        "data/catalogs.json",
        "data/deck-printings.csv",
        "data/save-breaks.json",
        "data/set-groups.json",
        "data/table-commands.json",
        "data/ui-conventions.json",
        "data/words/en-US/table-commands.ftl",
    ]
    assert [
        path for path in embedded if not any(p.match(path) for p in compile_inputs)
    ] == []
    all_inputs = [*compile_inputs, *(pattern(p) for p in family["inputs"])]
    runtime = [
        "docs/sample-decks/2026-10-17-PrinceJools-wu-control.txt",
        "data/words/ja-JP/table-commands.ftl",
    ]
    assert [path for path in runtime if any(p.match(path) for p in all_inputs)] == []


def test_iroh_family_scopes_inputs_to_vellum_link_iroh() -> None:
    """`[family.iroh]` lists and runs only `vellum_link_iroh`, so its inputs must name
    `crate:vellum_link_iroh` rather than `crate-closure` (which expands across every crate in
    reached workspaces and triggers `[product.iroh-tests]` builds on unrelated edits).
    """
    manifest = tomllib.loads((REPO / "ignite" / "checks" / "rest.toml").read_text())
    family_inputs = manifest["family"]["iroh"]["inputs"]
    product_inputs = manifest["product"]["iroh-tests"]["inputs"]
    assert "crate-closure" not in family_inputs
    assert "crate:vellum_link_iroh" in family_inputs
    assert "crate:vellum_link_iroh" in product_inputs


def test_native_checks_track_production_crates_and_host_build_inputs() -> None:
    families = tomllib.loads((REPO / "ignite" / "checks" / "script.toml").read_text())[
        "family"
    ]
    for name in ("native-app", "native-swap", "native-ios", "native-android"):
        inputs = families[name]["inputs"]
        assert "crate-lib:vellum_client" in inputs
        assert not {"client/**", "engine/crates/**", "engine/cards/**"}.intersection(
            inputs
        )
        assert "client/crates/**/stories/**" in inputs
        assert "data/deck-printings.csv" in inputs
        assert ("client/crates/vellum_client/tests/c/**" in inputs) == (
            name in ("native-app", "native-swap")
        )

    swap = families["native-swap"]["inputs"]
    assert "crate-lib:vellum_desktop" in swap
    assert "client/crates/vellum_desktop/tests/stubs/**" in swap
    assert any(
        pattern(value).match("data/audio/assets/music/game-0.m4a")
        for value in families["native-ios"]["inputs"]
    )
