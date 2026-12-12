"""XMage's answers to devour (CR 702.82a)."""

from __future__ import annotations

from typing import TYPE_CHECKING

from .xmage_java import java_string

if TYPE_CHECKING:
    from .xmage import Exporter


def queue_devour(exporter: Exporter, who: str | None = None) -> None:
    """Queues XMage's answers to devour: yes and the creatures sacrificed together, or no for
    none, and forgets the picks so that a devour is answered once."""
    if exporter.devour is None:
        if who is not None:
            exporter.emit(f"setChoice({who}, false);")
        return
    player, names = exporter.devour
    exporter.devour = None
    exporter.emit(f"setChoice({player}, true);")
    exporter.emit(f"addTarget({player}, {java_string('^'.join(names))});")
