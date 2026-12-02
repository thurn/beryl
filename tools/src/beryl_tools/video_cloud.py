"""`by video` in an Ignite cloud session: the recordings and their indexes are only on the
fleet's Macs, so each command runs on one of them through `ignite delegate video`, which
saves the files it prints under ~/arena here (docs/ignite.md, "Delegated commands")."""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

# Where `ignite start` saves a cloud session's tokens; the file exists only in a cloud session.
CLOUD_DIR_ENV = "IGNITE_CLOUD_DIR"
CLOUD_DIR = Path("/run/ignite-cloud")

# The verbs that run on a fleet machine. `index` is not one: it takes every core for minutes
# and needs macOS. The same list is `[pool.cloud.delegates.video.verbs]` in ignite.toml.
DELEGATED = {"list", "find", "fetch", "film", "card", "cards", "measure"}

Command = Callable[[argparse.Namespace], int]


def cloud_session() -> bool:
    """Whether this runs in an Ignite cloud session."""
    folder = os.environ.get(CLOUD_DIR_ENV) or str(CLOUD_DIR)
    return (Path(folder) / "session.json").is_file()


def delegated(verb: str, func: Command) -> Command:
    """`func`, except that in a cloud session the command runs on a fleet machine."""

    def run(args: argparse.Namespace) -> int:
        if not cloud_session():
            return func(args)
        if verb not in DELEGATED:
            print(
                f"`by video {verb}` runs only on the fleet's Macs, not in a cloud session",
                file=sys.stderr,
            )
            return 1
        argv = sys.argv[sys.argv.index(verb) :]
        return subprocess.run(["ignite", "delegate", "video", *argv]).returncode

    return run


def delegate_all(commands: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    """Makes every `by video` verb run on a fleet machine in a cloud session."""
    for verb, parser in commands.choices.items():
        func = parser.get_default("func")
        if func is not None:
            parser.set_defaults(func=delegated(verb, func))
