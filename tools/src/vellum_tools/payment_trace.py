"""Where in a scenario's trace a cast or activation pays its mana cost, which both oracle
exporters read to say how the player paid."""

from __future__ import annotations

from collections.abc import Sequence
from typing import cast

Json = dict[str, object]

# The kinds of answer a player gives while casting a spell or activating an ability, before
# paying for it (601.2b-601.2c): an X, the modes, the targets and the cards delve exiles (CR 702.66a, which
# applies once the total cost is known, before the mana is paid).
CAST_CHOICES = ("X", "Mode", "Target", "TargetCount", "ChooseUpTo")


def payment_position(
    actions: Sequence[Json], taps: Sequence[Sequence[str]], index: int
) -> int | None:
    """Finds the trace position where a cast or activation pays its mana cost.

    Announcement and payment-plan choices come before any tap. Continue past
    those answers so the exporter sees how the player paid, including for X.
    """
    after = index + 1
    while (
        after < len(actions)
        and after + 1 < len(taps)
        and (
            # A scenario's assertion that a choice is open, which has no taps either.
            (
                actions[after]["action"] == "Assert"
                and cast(Json, actions[after]["assertion"])["assert"] == "Decision"
            )
            or (
                actions[after]["action"] == "Answer"
                and actions[after]["kind"] in (*CAST_CHOICES, "PaymentPlan")
            )
        )
        and not taps[after]
    ):
        after += 1
    if after >= len(taps):
        return None
    return after
