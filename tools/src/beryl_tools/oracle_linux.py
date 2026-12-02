"""What the oracles' setup needs on Linux: where JDK 21 is, and a Forge build step to skip."""

from __future__ import annotations

import os
from pathlib import Path


def linux_jdk() -> Path | None:
    """`JAVA_HOME` if it names a directory, else the newest Debian JDK 21 package."""
    configured = os.environ.get("JAVA_HOME")
    if configured and Path(configured).is_dir():
        return Path(configured)
    homes = sorted(Path("/usr/lib/jvm").glob("java-21-openjdk-*"))
    return homes[-1] if homes else None


# Forge's desktop build wraps its jar in a Windows executable with launch4j, whose `windres` is
# a 32-bit x86 binary that cannot run on an arm64 Linux machine (the Lima VM on Apple silicon).
# Nothing here runs that executable, only the jar, and the plugin's `skip` setting has no
# command-line property, so on Linux the build sets it in the checkout's pom. The jars are
# the same, so the build's stamp is the same as on other platforms.
LAUNCH4J_ANCHOR = "<headerType>gui</headerType>"


def skip_launch4j(pom: Path) -> None:
    if not pom.is_file():
        return
    text = pom.read_text()
    skipped = LAUNCH4J_ANCHOR + "<skip>true</skip>"
    if skipped not in text:
        pom.write_text(text.replace(LAUNCH4J_ANCHOR, skipped, 1))
