"""Cached Java compilation and direct JUnit execution for the Forge and XMage oracles.

`compile_forge_harness` caches `VellumForgeHarness.class` by a stamp of its source, the Forge jar
and `JAVA_HOME`, avoiding a ~3.7 CPU-second `javac` invocation on every Forge check.

`run_xmage_tests` bypasses Maven on every XMage check: it caches `Mage.Tests`'s test classpath
per XMage pin and caches the compiled base classes (`VellumScenarioTest` and `VellumXmageRunner`),
then compiles only the generated `*VellumTest.java` files with `javac` and runs them directly via
`java` in `VellumXmageRunner`. Both `javac` and `java` receive their classpath and sources through
JDK `@argfile` files so Windows command-line limits are never hit.
"""

from __future__ import annotations

import hashlib
import json
import os
import shlex
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from pathlib import Path
from typing import cast
from urllib.parse import unquote, urlsplit

from . import paths, xmage_java

_FORGE_HARNESS_SRC: Path = paths.TOOLS / "oracles" / "VellumForgeHarness.java"

XMAGE_RUNNER_SRC: Path = paths.TOOLS / "oracles" / "VellumXmageRunner.java"
XMAGE_RUNNER_CLASS = f"{xmage_java.PACKAGE}.VellumXmageRunner"


def write_xmage_tests(
    exports: Sequence[xmage_java.Export], directory: Path
) -> list[str]:
    """Writes the base class and one test class per card with a supported scenario into
    `directory`, which it empties first. Returns the class names.

    This lives here, with the code that runs the tests, rather than in `xmage_java` with the
    rendering: the oracle check family hashes the rendered class into each check's digest, so
    `xmage_java` is only a digest input, while this module is one of the family's inputs
    (`RUN_MODULES` in `vellum_tools/ignite/oracle.py`)."""
    directory.mkdir(parents=True, exist_ok=True)
    for old in directory.glob("*.java"):
        old.unlink()
    base = xmage_java.BASE
    (directory / base.name).write_text(base.read_text(), newline="\n")
    by_card: dict[str, list[xmage_java.Export]] = {}
    for export in exports:
        by_card.setdefault(export.card, []).append(export)
    classes = []
    for card, group in by_card.items():
        if all(e.unsupported is not None for e in group):
            continue
        name = xmage_java.class_name(card)
        text = xmage_java.render_class(card, group)
        (directory / f"{name}.java").write_text(text, newline="\n")
        classes.append(name)
    return classes


# Options for every JVM this module starts (`java` and `javac`). Each JVM lives for seconds, and the
# default collector and JIT compilers start worker threads that burn several times the wall time
# in CPU (a 12 s XMage run used 39 CPU-s). The serial collector and the first-tier compiler only
# trade a little speed for far fewer CPU-seconds, which is what the landing gate pays for.
JVM_FLAGS = ("-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xshare:auto")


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
    """Compiles `VellumForgeHarness.java` into `out` when its source, jar or JDK changed."""
    out.mkdir(parents=True, exist_ok=True)
    stamp_file = out / ".stamp"
    compiled = out / "vellum" / "VellumForgeHarness.class"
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


def run_forge_harness(
    java_home: Path,
    jar: Path,
    classes: Path,
    cwd: Path,
    scenarios: Path,
    results: Path,
    log: Path,
) -> list[dict[str, object]]:
    """Play exported scenarios in Forge and return one result per scenario."""
    compile_forge_harness(java_home, jar, _FORGE_HARNESS_SRC, classes)
    with log.open("w") as f:
        code = subprocess.run(
            [
                str(java_home / "bin" / "java"),
                *JVM_FLAGS,
                "-Djava.awt.headless=true",
                "-cp",
                os.pathsep.join([str(jar), str(classes)]),
                "vellum.VellumForgeHarness",
                str(scenarios),
                str(results),
            ],
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            stdout=f,
            stderr=subprocess.STDOUT,
            check=False,
        ).returncode
    if code != 0:
        tail = "\n".join(log.read_text().splitlines()[-30:])
        raise RuntimeError(f"the Forge harness exited {code}; see {log}\n{tail}")
    return cast(list[dict[str, object]], json.loads(results.read_text()))


def _maven_settings(path: Path) -> ET.Element:
    return ET.parse(path).getroot() if path.is_file() else ET.Element("settings")


def _active_maven_proxy(settings: ET.Element) -> bool:
    return any(
        proxy.findtext("{*}active", "true").strip().lower() == "true"
        for proxy in settings.findall("{*}proxies/{*}proxy")
    )


def _maven_bypass() -> str:
    entries = (os.environ.get("no_proxy") or os.environ.get("NO_PROXY", "")).split(",")
    hosts = []
    for entry in entries:
        host = entry.strip().lstrip(".")
        if host and ":" not in host and "/" not in host:
            hosts.append(host)
            if "*" not in host:
                hosts.append(f"*.{host}")
    return "|".join(hosts)


@contextmanager
def maven_egress(
    argv: Sequence[str], cwd: Path | None
) -> Iterator[tuple[list[str], dict[str, str]]]:
    """Supply Codex Cloud egress to Maven without changing the user's settings files."""
    cmd = list(argv)
    env = dict(os.environ)
    trust_store = env.get("VELLUM_CODEX_MAVEN_TRUST_STORE")
    proxy_url = env.get("https_proxy") or env.get("HTTPS_PROXY")
    if not trust_store or not proxy_url or Path(cmd[0]).name != "mvn":
        yield cmd, env
        return

    proxy = urlsplit(proxy_url if "://" in proxy_url else f"http://{proxy_url}")
    if proxy.scheme not in {"http", "https"} or not proxy.hostname:
        raise ValueError("Invalid Codex Cloud HTTPS proxy URL")
    if Path(trust_store).is_file() and not any(
        "-Djavax.net.ssl.trustStore=" in env.get(name, "")
        for name in (
            "JAVA_TOOL_OPTIONS",
            "JDK_JAVA_OPTIONS",
            "MAVEN_OPTS",
            "_JAVA_OPTIONS",
        )
    ):
        env["JDK_JAVA_OPTIONS"] = (
            f'{env.get("JDK_JAVA_OPTIONS", "")} -Djavax.net.ssl.trustStore="{trust_store}"'
        ).strip()

    # Explicit settings may carry routing and credentials of their own.
    config = (cwd or Path.cwd()) / ".mvn" / "maven.config"
    options = shlex.split(env.get("MAVEN_ARGS", "")) + cmd[1:]
    if config.is_file():
        options += config.read_text(encoding="utf-8").splitlines()
    if any(
        option.strip().split("=", 1)[0]
        in {"-s", "--settings", "-gs", "--global-settings"}
        or option.lstrip().startswith(
            ("-s ", "--settings ", "-gs ", "--global-settings ")
        )
        for option in options
    ):
        yield cmd, env
        return

    user_settings = env.get("VELLUM_CODEX_MAVEN_USER_SETTINGS")
    settings = _maven_settings(
        Path(user_settings) if user_settings else Path.home() / ".m2" / "settings.xml"
    )
    executable = shutil.which(cmd[0])
    if executable:
        global_settings = (
            Path(executable).resolve().parent.parent / "conf" / "settings.xml"
        )
        if _active_maven_proxy(_maven_settings(global_settings)):
            yield cmd, env
            return
    if _active_maven_proxy(settings):
        yield cmd, env
        return

    namespace = settings.tag.rpartition("}")[0] + "}" if "}" in settings.tag else ""
    proxies = settings.find(f"{namespace}proxies")
    if proxies is None:
        proxies = ET.SubElement(settings, f"{namespace}proxies")
    node = ET.SubElement(proxies, f"{namespace}proxy")
    fields = {
        "id": "vellum-codex-egress",
        "active": "true",
        "protocol": proxy.scheme,
        "host": proxy.hostname,
        "port": str(proxy.port or (443 if proxy.scheme == "https" else 80)),
        "nonProxyHosts": _maven_bypass(),
    }
    for field, credential in (
        ("username", proxy.username),
        ("password", proxy.password),
    ):
        if credential is not None:
            name = f"VELLUM_MAVEN_PROXY_{field.upper()}"
            env[name] = unquote(credential)
            fields[field] = "${env." + name + "}"
    for field, value in fields.items():
        ET.SubElement(node, namespace + field).text = value
    with tempfile.TemporaryDirectory(prefix="vellum-maven-") as tmp:
        path = Path(tmp) / "settings.xml"
        ET.ElementTree(settings).write(path, encoding="utf-8", xml_declaration=True)
        yield [cmd[0], "--settings", str(path), *cmd[1:]], env


def xmage_classpath(
    xmage: Path,
    xmage_stamp: str,
    root: Path,
    mvn_argv: Callable[..., list[str]],
    java_home: Path,
    log: Path,
) -> str:
    """The test classpath of `Mage.Tests`, cached in `root` under `xmage_stamp`.

    The classpath holds absolute paths under `xmage` and `root`, so the stamp names them too: a
    cache directory that moved, as when the project was renamed, resolves the classpath again
    instead of handing `javac` paths that no longer exist."""
    cp_file = root / "xmage-test.cp"
    stamp_file = root / "xmage-test.cp.stamp"
    stamp = f"{xmage_stamp} {xmage} {root}"
    if (
        cp_file.is_file()
        and stamp_file.is_file()
        and stamp_file.read_text().strip() == stamp
    ):
        cached = cp_file.read_text(encoding="utf-8").strip()
        # The classpath names absolute paths, so it is stale when the cache has moved (the
        # project's rename moved it from ~/.cache/beryl) even though XMage has not changed.
        # javac then failed to find any XMage class, and no XMage check reported a result.
        # The `Mage.Tests/target` directories exist only after a Maven build, which this runner
        # never does, so they are not checked: requiring them made every run resolve the
        # classpath again with `mvn` (about 10 CPU-seconds).
        unbuilt = {
            str(xmage / "Mage.Tests" / "target" / "test-classes"),
            str(xmage / "Mage.Tests" / "target" / "classes"),
        }
        if all(
            Path(part).exists()
            for part in cached.split(os.pathsep)
            if part not in unbuilt
        ):
            return cached

    raw_cp = root / "xmage-test.cp.raw"
    cmd = mvn_argv(
        "-pl",
        "Mage.Tests",
        "dependency:build-classpath",
        "-DincludeScope=test",
        f"-Dmdep.outputFile={raw_cp}",
        "-q",
    )
    with maven_egress(cmd, xmage) as (cmd, env), log.open("a", encoding="utf-8") as f:
        f.write(f"$ {' '.join(cmd)}\n")
        f.flush()
        done = subprocess.run(
            cmd,
            cwd=xmage,
            env={**env, "JAVA_HOME": str(java_home)},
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
    stamp_file.write_text(stamp + "\n", encoding="utf-8")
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
    """Compiles `VellumScenarioTest.java` and `VellumXmageRunner.java` into `out` when changed."""
    out.mkdir(parents=True, exist_ok=True)
    stamp_file = out / ".stamp"
    base_cls = out / "org" / "mage" / "test" / "vellum" / "VellumScenarioTest.class"
    runner_cls = out / "org" / "mage" / "test" / "vellum" / "VellumXmageRunner.class"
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
    with tempfile.TemporaryDirectory(prefix="vellum-xmage-base-") as tmp:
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
    """Compiles the generated `*VellumTest.java` files in `src_dir` and runs them in XMage via
    `VellumXmageRunner`. Returns `(class_name, method_name) -> None | failure_message`.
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

    with tempfile.TemporaryDirectory(prefix="vellum-xmage-run-") as tmp:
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
        javac_cmd = [
            str(java_home / "bin" / "javac"),
            *(f"-J{flag}" for flag in JVM_FLAGS),
            f"@{javac_args}",
        ]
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
                *JVM_FLAGS,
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
