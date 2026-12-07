"""Cached Java compilation and direct JUnit execution for the Forge and XMage oracles.

`compile_forge_harness` caches `BerylForgeHarness.class` by a stamp of its source, the Forge jar
and `JAVA_HOME`, avoiding a ~3.7 CPU-second `javac` invocation on every Forge check.

`run_xmage_tests` bypasses Maven on every XMage check: it caches `Mage.Tests`'s test classpath
per XMage pin and caches the compiled base classes (`BerylScenarioTest` and `BerylXmageRunner`),
then compiles only the generated `*BerylTest.java` files with `javac` and runs them directly via
`java` in `BerylXmageRunner`. Both `javac` and `java` receive their classpath and sources through
JDK `@argfile` files so Windows command-line limits are never hit.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import cast

from . import paths, xmage_java

XMAGE_RUNNER_SRC: Path = paths.TOOLS / "oracles" / "BerylXmageRunner.java"
XMAGE_RUNNER_CLASS = f"{xmage_java.PACKAGE}.BerylXmageRunner"


def _argfile_quote(value: str) -> str:
    """Quotes one token for a JDK `@argfile` (supports spaces and backslashes on Windows)."""
    escaped = value.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


def _write_argfile(path: Path, args: Sequence[str]) -> None:
    path.write_text("\n".join(_argfile_quote(a) for a in args) + "\n", encoding="utf-8")


def _forge_harness_stamp(java_home: Path, jar: Path, harness: Path) -> str:
    jar_stat = jar.stat()
    payload = "\0".join(
        (
            hashlib.sha256(harness.read_bytes()).hexdigest(),
            str(jar.resolve()),
            str(jar_stat.st_size),
            str(jar_stat.st_mtime_ns),
            str(java_home),
        )
    )
    return hashlib.sha256(payload.encode()).hexdigest()


def compile_forge_harness(java_home: Path, jar: Path, harness: Path, out: Path) -> None:
    """Compiles `BerylForgeHarness.java` into `out` when its source, jar or JDK changed."""
    out.mkdir(parents=True, exist_ok=True)
    stamp_file = out / ".stamp"
    compiled = out / "beryl" / "BerylForgeHarness.class"
    expected = _forge_harness_stamp(java_home, jar, harness)
    if (
        compiled.is_file()
        and stamp_file.is_file()
        and stamp_file.read_text().strip() == expected
    ):
        return
    subprocess.run(
        [
            str(java_home / "bin" / "javac"),
            "-nowarn",
            "-encoding",
            "UTF-8",
            "-d",
            str(out),
            "-cp",
            str(jar),
            str(harness),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    stamp_file.write_text(expected + "\n")


def xmage_classpath(
    xmage: Path,
    xmage_stamp: str,
    root: Path,
    mvn_argv: Callable[..., list[str]],
    java_home: Path,
    log: Path,
) -> str:
    """The test classpath of `Mage.Tests`, cached in `root` under `xmage_stamp`."""
    cp_file = root / "xmage-test.cp"
    stamp_file = root / "xmage-test.cp.stamp"
    if (
        cp_file.is_file()
        and stamp_file.is_file()
        and stamp_file.read_text().strip() == xmage_stamp
    ):
        return cp_file.read_text(encoding="utf-8").strip()

    raw_cp = root / "xmage-test.cp.raw"
    cmd = mvn_argv(
        "-pl",
        "Mage.Tests",
        "dependency:build-classpath",
        "-DincludeScope=test",
        f"-Dmdep.outputFile={raw_cp}",
        "-q",
    )
    with log.open("a", encoding="utf-8") as f:
        f.write(f"$ {' '.join(cmd)}\n")
        f.flush()
        done = subprocess.run(
            cmd,
            cwd=xmage,
            env={**os.environ, "JAVA_HOME": str(java_home)},
            stdin=subprocess.DEVNULL,
            stdout=f,
            stderr=subprocess.STDOUT,
            check=False,
        )
    if done.returncode != 0 or not raw_cp.is_file():
        raise RuntimeError(
            f"failed to resolve Mage.Tests test classpath (exit {done.returncode}); see {log}"
        )
    deps = raw_cp.read_text(encoding="utf-8").strip()
    raw_cp.unlink(missing_ok=True)
    parts = [
        str(xmage / "Mage.Tests" / "target" / "test-classes"),
        str(xmage / "Mage.Tests" / "target" / "classes"),
    ]
    if deps:
        parts.append(deps)
    cp = os.pathsep.join(parts)
    cp_file.write_text(cp + "\n", encoding="utf-8")
    stamp_file.write_text(xmage_stamp + "\n", encoding="utf-8")
    return cp


def _xmage_base_stamp(xmage_stamp: str, java_home: Path) -> str:
    payload = "\0".join(
        (
            xmage_stamp,
            str(java_home),
            hashlib.sha256(xmage_java.BASE.read_bytes()).hexdigest(),
            hashlib.sha256(XMAGE_RUNNER_SRC.read_bytes()).hexdigest(),
        )
    )
    return hashlib.sha256(payload.encode()).hexdigest()


def compile_xmage_base(
    java_home: Path, classpath: str, xmage_stamp: str, out: Path, log: Path
) -> None:
    """Compiles `BerylScenarioTest.java` and `BerylXmageRunner.java` into `out` when changed."""
    out.mkdir(parents=True, exist_ok=True)
    stamp_file = out / ".stamp"
    base_cls = out / "org" / "mage" / "test" / "beryl" / "BerylScenarioTest.class"
    runner_cls = out / "org" / "mage" / "test" / "beryl" / "BerylXmageRunner.class"
    expected = _xmage_base_stamp(xmage_stamp, java_home)
    if (
        base_cls.is_file()
        and runner_cls.is_file()
        and stamp_file.is_file()
        and stamp_file.read_text().strip() == expected
    ):
        return

    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="beryl-xmage-base-") as tmp:
        argfile = Path(tmp) / "javac.args"
        _write_argfile(
            argfile,
            [
                "-proc:none",
                "-nowarn",
                "-encoding",
                "UTF-8",
                "-cp",
                classpath,
                "-d",
                str(out),
                str(xmage_java.BASE),
                str(XMAGE_RUNNER_SRC),
            ],
        )
        cmd = [str(java_home / "bin" / "javac"), f"@{argfile}"]
        with log.open("a", encoding="utf-8") as f:
            f.write(f"$ {' '.join(cmd)} (base classes)\n")
            f.flush()
            done = subprocess.run(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=f,
                stderr=subprocess.STDOUT,
                check=False,
            )
    if done.returncode != 0:
        raise RuntimeError(
            f"failed to compile XMage base classes (exit {done.returncode}); see {log}"
        )
    stamp_file.write_text(expected + "\n", encoding="utf-8")


def run_xmage_tests(
    java_home: Path,
    xmage: Path,
    xmage_stamp: str,
    root: Path,
    mvn_argv: Callable[..., list[str]],
    src_dir: Path,
    classes: Sequence[str],
    log: Path,
) -> dict[tuple[str, str], str | None]:
    """Compiles the generated `*BerylTest.java` files in `src_dir` and runs them in XMage via
    `BerylXmageRunner`. Returns `(class_name, method_name) -> None | failure_message`.
    """
    if not classes:
        return {}
    cp = xmage_classpath(xmage, xmage_stamp, root, mvn_argv, java_home, log)
    base_dir = root / "xmage-base"
    compile_xmage_base(java_home, cp, xmage_stamp, base_dir, log)

    test_sources = sorted(
        p for p in src_dir.glob("*.java") if p.name != xmage_java.BASE.name
    )
    if not test_sources:
        return {}

    with tempfile.TemporaryDirectory(prefix="beryl-xmage-run-") as tmp:
        tmp_path = Path(tmp)
        out_dir = tmp_path / "classes"
        out_dir.mkdir()
        compile_cp = os.pathsep.join([str(base_dir), cp])
        javac_args = tmp_path / "javac.args"
        _write_argfile(
            javac_args,
            [
                "-proc:none",
                "-nowarn",
                "-encoding",
                "UTF-8",
                "-cp",
                compile_cp,
                "-d",
                str(out_dir),
                *(str(p) for p in test_sources),
            ],
        )
        javac_cmd = [str(java_home / "bin" / "javac"), f"@{javac_args}"]
        with log.open("a", encoding="utf-8") as f:
            f.write(f"$ {' '.join(javac_cmd)} ({len(test_sources)} test classes)\n")
            f.flush()
            compiled = subprocess.run(
                javac_cmd,
                stdin=subprocess.DEVNULL,
                stdout=f,
                stderr=subprocess.STDOUT,
                check=False,
            )
        if compiled.returncode != 0:
            return {}

        classes_file = tmp_path / "classes.txt"
        classes_file.write_text(
            "\n".join(f"{xmage_java.PACKAGE}.{c}" for c in classes) + "\n",
            encoding="utf-8",
        )
        results_file = tmp_path / "results.json"
        run_cp = os.pathsep.join([str(out_dir), str(base_dir), cp])
        java_args = tmp_path / "java.args"
        _write_argfile(
            java_args,
            [
                "-Dxmage.dataCollectors.printGameLogs=false",
                "-cp",
                run_cp,
                XMAGE_RUNNER_CLASS,
                str(results_file),
                str(classes_file),
            ],
        )
        java_cmd = [str(java_home / "bin" / "java"), f"@{java_args}"]
        with log.open("a", encoding="utf-8") as f:
            f.write(f"$ {' '.join(java_cmd)}\n")
            f.flush()
            subprocess.run(
                java_cmd,
                cwd=xmage / "Mage.Tests",
                stdin=subprocess.DEVNULL,
                stdout=f,
                stderr=subprocess.STDOUT,
                check=False,
            )
        if not results_file.is_file():
            return {}
        raw = cast(
            dict[str, str | None], json.loads(results_file.read_text(encoding="utf-8"))
        )
    outcomes: dict[tuple[str, str], str | None] = {}
    for key, message in raw.items():
        cls, _, method = key.partition(".")
        if cls and method:
            outcomes[(cls, method)] = message
    return outcomes
