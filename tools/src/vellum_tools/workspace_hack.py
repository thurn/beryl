"""`workspace-hack`: writes `vellum_workspace_hack`'s manifest, which makes a build of any one
workspace package resolve every shared dependency with the whole workspace's features.

Cargo resolves features for the packages a command names, not for the whole workspace. So
`cargo test -p vellum_cards -p cards_1993` built serde without `rc`, serde_json without
`raw_value` and syn without `full`, which the whole workspace's build turns on for the Tauri
crates. Those units hash differently from the whole workspace's, so the subset compiled them
and every crate above them again. Ignite compares the two `cargo tree -e features` outputs
before it builds a subset of packages (`feature_differences` in
ignite/crates/ignite_daemon/src/build/cargo.rs), and when they differ it builds the whole
workspace instead: after a card edit, 35 crates' test binaries in 33-77 s.

`vellum_workspace_hack` depends on every external package whose features a package's own build
resolves differently, with the union of the features the whole workspace and the packages give
it. It lists them twice: as `[dependencies]` for the target side of the build and as
`[build-dependencies]` for the host side, which build scripts and proc macros use and which
Cargo resolves separately. Every workspace package names it as a dev-dependency, never a
normal one: the kernel, rules and card crates have no runtime dependencies, and the the client
workspace (client) depends on vellum_cli, whose normal dependencies it resolves with its
own versions. A plain build of the whole workspace still turns on what its tests do
(tools/tests/test_cli_build.py), because the hack crate is a workspace member. The reference
includes the iroh transport so its tests can run separately and share the other artifacts.
When a package is used on both sides, its features are shared too, so Cargo can reuse a
single artifact when both sides use the same compiler settings.
Cargo 1.98's `resolver.feature-unification = "workspace"` does the same, but needs nightly.

macOS and Windows each have their own pair of tables because `cargo tree` resolves for the
native platform. Regenerating the manifest replaces the native tables and preserves the other
platform's tables. The feature checks use the tables for the platform they run on.

Features of the workspace's own packages are not this crate's to fix: a package that the whole
workspace builds with a feature its own build lacks names itself or that package with the
feature among its dev-dependencies (the set crates turn on `scenarios`, for example).
tools/tests/test_workspace_hack.py fails when any package's features differ.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tomllib
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import paths

HACK = "vellum_workspace_hack"
MANIFEST: Path = paths.ENGINE / "crates" / HACK / "Cargo.toml"
CLIENT_HACK = "client_workspace_hack"
CLIENT_DIR: Path = paths.REPO / "client"
CLIENT_MANIFEST: Path = CLIENT_DIR / "crates" / CLIENT_HACK / "Cargo.toml"
NATIVE_TARGETS = {"darwin": "macos", "win32": "windows", "linux": "linux"}
PLATFORMS = ("macos", "windows", "linux")

HEADER_TEMPLATE = """# Written by `just workspace-hack` (tools/src/vellum_tools/workspace_hack.py), which says why
# this crate exists. Do not edit.

[package]
name = "{name}"
version = "0.1.0"
description = "Every shared dependency with the whole workspace's features, for builds of a subset"
edition.workspace = true
license.workspace = true
publish = false
build = "build.rs"

[lib]
path = "lib.rs"
test = false
doctest = false

[lints]
workspace = true
"""
HEADER: str = HEADER_TEMPLATE.format(name=HACK)
CLIENT_HEADER: str = HEADER_TEMPLATE.format(name=CLIENT_HACK)

# A `cargo tree --format '{p}|{f}'` line's package: a name and a version, and a source in
# parentheses for a workspace or git package.
PACKAGE: re.Pattern[str] = re.compile(r"^(\S+) v(\S+)(?: \((.*)\))?$")

# Each package can resolve independently for the host (build scripts and proc macros)
# and the target (libraries, tests and binaries).
PackageSide = tuple[str, str]
Features = dict[PackageSide, str]


def feature_tree(
    selection: list[str],
    *,
    tests: bool = True,
    update_lock: bool = False,
    workspace: Path = paths.ENGINE,
    target: str = "host-tuple",
) -> Features:
    """Read Cargo's resolved features for each package on each side of a build."""
    edges = "normal,build,dev" if tests else "normal,build"
    # Explicitly select the target so Cargo does not fold identical host
    # and target nodes together when it deduplicates the tree.
    out = subprocess.run(
        [
            "cargo",
            "tree",
            "--offline" if update_lock else "--locked",
            "--target",
            target,
            "-e",
            edges,
            "--charset",
            "ascii",
            "--format",
            "{p}|{f}",
            *selection,
        ],
        cwd=workspace,
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return parse_feature_tree(out)


# The ASCII tree prints four characters per level, including the branch to each
# package. A dependency heading is indented to the depth of its parent package.
INDENT: re.Pattern[str] = re.compile(r"^(?:[|]   |    )*(?:[|`]-- )?")


def parse_feature_tree(tree: str) -> Features:
    found: Features = {}
    host: dict[int, bool] = {-1: False}
    build_edges: dict[int, bool] = {-1: False}
    for line in tree.splitlines():
        indent = INDENT.match(line)
        assert indent is not None
        depth = indent.end() // 4
        node = line[indent.end() :]
        if "|" not in node:
            build_edges[depth] = node == "[build-dependencies]"
            continue
        package, features = node.split("|", 1)
        proc_macro = package.endswith(" (proc-macro)")
        package = package.removesuffix(" (proc-macro)")
        host[depth] = proc_macro or host[depth - 1] or build_edges[depth - 1]
        build_edges[depth] = False
        side = "host" if host[depth] else "target"
        features = features.removesuffix(" (*)").strip()
        existing = found.get((side, package))
        if existing is None:
            found[(side, package)] = features
        elif existing != features:
            merged = sorted(
                {f for s in (existing, features) for f in s.split(",") if f}
            )
            found[(side, package)] = ",".join(merged)
    return found


def members(workspace_dir: Path = paths.ENGINE) -> list[str]:
    """The names of the packages of the workspace that Cargo uses in `workspace_dir`, read from
    their manifests. Its root manifest is the nearest `Cargo.toml` with a `[workspace]` table
    there or above: the client's is the checkout's, above `client/`. The reads are recorded in
    data/pytest-reads.json so an edit to any manifest reruns the feature checks."""
    root = next(
        directory
        for directory in (workspace_dir, *workspace_dir.parents)
        if "workspace" in tomllib.loads(_read_or_empty(directory / "Cargo.toml"))
    )
    workspace = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]
    names: list[str] = []
    for pattern in workspace["members"]:
        for directory in sorted(root.glob(pattern)):
            manifest_path = directory / "Cargo.toml"
            if manifest_path.is_file():
                names.append(
                    tomllib.loads(manifest_path.read_text())["package"]["name"]
                )
    return sorted(names)


def _read_or_empty(manifest: Path) -> str:
    return manifest.read_text() if manifest.is_file() else ""


# Each shared package's features in a build and in the whole workspace, by side.
Difference = dict[PackageSide, tuple[str, str]]


def compare(build: Features, whole: Features) -> Difference:
    return {
        key: (features, whole[key])
        for key, features in build.items()
        if key in whole and features != whole[key]
    }


def differences(
    *,
    update_lock: bool = False,
    workspace: Path = paths.ENGINE,
    target: str = "host-tuple",
) -> dict[str, Difference]:
    """Compare the resolved features of the workspace, the check's scope, and single-package
    test builds. Include iroh in the reference without making it a regular build root.
    """
    whole: Features = feature_tree(
        ["--workspace"], update_lock=update_lock, workspace=workspace, target=target
    )

    def differ(package: str) -> tuple[str, Difference]:
        return package, compare(
            feature_tree(["-p", package], workspace=workspace, target=target), whole
        )

    threads = int(os.environ.get("IGNITE_CORES") or os.cpu_count() or 1)
    with ThreadPoolExecutor(max(1, threads)) as pool:
        found = dict(pool.map(differ, members(workspace)))
    found["workspace host vs. target"] = {
        (side, package): (host, target_feats)
        for (side, package), host in whole.items()
        if side == "host"
        and (target_feats := whole.get(("target", package))) is not None
        and host != target_feats
    }
    if workspace == paths.ENGINE:
        found["workspace without iroh"] = compare(
            feature_tree(paths.BUILD_SCOPE, workspace=workspace, target=target), whole
        )
        found["workspace libraries without iroh"] = compare(
            feature_tree(
                paths.BUILD_SCOPE, tests=False, workspace=workspace, target=target
            ),
            whole,
        )
    return {package: diff for package, diff in found.items() if diff}


def external(package: str) -> tuple[str, str] | None:
    """A crates.io package's name and version, from its `{p}` text; None for a workspace or git
    package."""
    found = PACKAGE.match(package)
    if not found or found[3]:
        return None
    return found[1], found[2]


def table_header(target_os: str, kind: str) -> str:
    return f"\n[target.'cfg(target_os = \"{target_os}\")'.{kind}]\n"


def dependency_tables(
    target_os: str, unions: Mapping[tuple[str, str], set[str]]
) -> str:
    """List each package with its features, by name and version, for the host and target.
    Multiple versions of a package get keys that include their version.
    """
    names: dict[str, int] = {}
    for name, _ in unions:
        names[name] = names.get(name, 0) + 1
    lines: list[str] = []
    for (name, version), features in sorted(unions.items()):
        requirement = version.split("+", 1)[0]
        suffix = re.sub(r"[^a-zA-Z0-9]", "_", requirement)
        key = name if names[name] == 1 else f"{name}_{suffix}"
        rename = f'package = "{name}", ' if key != name else ""
        listed = ", ".join(f'"{f}"' for f in sorted(features))
        lines.append(
            f'{key} = {{ {rename}version = "{requirement}", default-features = false,'
            f" features = [{listed}] }}"
        )
    body = "".join(f"{line}\n" for line in lines)
    return "".join(
        table_header(target_os, kind) + body
        for kind in ("dependencies", "build-dependencies")
    )


def manifest(
    previous: str,
    target_os: str,
    unions: Mapping[tuple[str, str], set[str]],
    *,
    header: str = HEADER,
) -> str:
    """Replace one platform's tables and keep the other platforms' generated text."""
    positions: list[tuple[int, str]] = []
    for platform in PLATFORMS:
        idx = previous.find(table_header(platform, "dependencies"))
        if idx != -1:
            positions.append((idx, platform))
    positions.sort()
    tables: dict[str, str] = {platform: "" for platform in PLATFORMS}
    for i, (start, platform) in enumerate(positions):
        end = positions[i + 1][0] if i + 1 < len(positions) else len(previous)
        tables[platform] = previous[start:end]
    tables[target_os] = dependency_tables(target_os, unions)
    return header + "".join(tables[platform] for platform in PLATFORMS)


def write(
    target_os: str,
    *,
    workspace: Path = paths.ENGINE,
    manifest_path: Path = MANIFEST,
    header: str = HEADER,
    target: str = "host-tuple",
) -> dict[str, Difference]:
    """Start with empty tables for `target_os`, then add differing crates.io features until they
    agree. Features only grow in each round, so the rounds end. Starting with empty tables
    drops packages and versions that no longer differ. Return any differences left."""
    previous = manifest_path.read_text(encoding="utf-8")
    unions: dict[tuple[str, str], set[str]] = {}
    while True:
        manifest_path.write_text(
            manifest(previous, target_os, unions, header=header),
            encoding="utf-8",
            newline="\n",
        )
        # Let the first tree record the manifest's dependencies in Cargo.lock at
        # the versions it already holds. The other trees use that lockfile unchanged.
        found = differences(update_lock=True, workspace=workspace, target=target)
        grown = False
        for diff in found.values():
            for (_, package), (alone, whole) in diff.items():
                key = external(package)
                if key is None:
                    continue
                features = {
                    f for selection in (alone, whole) for f in selection.split(",") if f
                }
                if key not in unions or not features <= unions[key]:
                    unions.setdefault(key, set()).update(features)
                    grown = True
        if not grown:
            return found


def describe(found: Mapping[str, Difference]) -> list[str]:
    """A line for each package that differs, for a person to read."""
    return [
        f"{package}: {dependency} has {side} features [{alone}], [{whole}] in the reference"
        for package, diff in sorted(found.items())
        for (side, dependency), (alone, whole) in sorted(diff.items())
    ]


def run(args: argparse.Namespace) -> int:
    del args
    target_os = NATIVE_TARGETS.get(sys.platform)
    if target_os is None:
        print("run `just workspace-hack` on macOS, Windows or Linux", file=sys.stderr)
        return 1
    left = write(target_os)
    client_left = write(
        target_os,
        workspace=CLIENT_DIR,
        manifest_path=CLIENT_MANIFEST,
        header=CLIENT_HEADER,
    )
    for line in describe(left) + describe(client_left):
        print(line)
    if left or client_left:
        print(
            "a package that differs in a crates.io package lacks its workspace hack crate among"
            " its dev-dependencies; for a workspace package's own feature, name that package with"
            " the feature among the dev-dependencies of the package built alone",
            file=sys.stderr,
        )
    return 1 if (left or client_left) else 0


def register(commands: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    c = commands.add_parser(
        "workspace-hack",
        help="write vellum_workspace_hack's manifest from the workspace's feature trees",
    )
    c.set_defaults(func=run)
