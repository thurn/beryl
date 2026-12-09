"""The startup instruction count (`client/startup.py`): reading the main thread's Callgrind file,
charging the software GPU driver's work apart, and holding the rest to its limit."""

from vellum_tools import calibration
from vellum_tools.client import gate, startup, trend

DRIVER = "/usr/lib/aarch64-linux-gnu/libvulkan_lvp.so"
LIBC = "/usr/lib/aarch64-linux-gnu/libc.so.6"
APP = "/home/guest/targets/client-gate/release/vellum"

# A main thread's file as Callgrind writes it with `--dump-line=no --compress-strings=no`: the
# app spends 700 instructions of its own and calls the driver, which spends 2,000 of its own and
# calls `memcpy` for 300. The app's own `memcpy` is 100 more. Only the driver's own 2,000 are
# counted apart.
CALLGRIND = f"""version: 1
creator: callgrind-3.26.0
positions: line
events: Ir
summary: 3100
totals: 3100

ob={APP}
fn=main
600
cob={DRIVER}
cfn=vkCreateDevice
calls=1 0
2300
cob={LIBC}
cfn=memcpy
calls=1 0
100
100

ob={DRIVER}
fn=vkCreateDevice
2000
cob={LIBC}
cfn=memcpy
calls=2 0
300

ob={LIBC}
fn=memcpy
400
"""


def limits(maximum: int) -> dict[str, gate.Budget]:
    return {"instructions": {"max": maximum, "why": "test"}}


def test_the_drivers_own_instructions_are_counted_apart() -> None:
    counted = startup.measured(CALLGRIND)
    assert counted == startup.Startup(total=3100, driver=2000)
    assert counted is not None and counted.instructions == 1100


def test_a_count_under_its_limit_passes() -> None:
    counted = startup.Startup(total=3100, driver=2000)
    failures, said = startup.judge(counted, limits(1100))
    assert failures == []
    assert said == [
        "startup to the first frame: instructions is 1,100 (and 2,000 in the software GPU"
        " driver), budget 1,100"
    ]


def test_a_count_over_its_limit_fails_naming_both_numbers() -> None:
    counted = startup.Startup(total=3_000_000_000, driver=1_000_000_000)
    failures, said = startup.judge(counted, limits(1_999_999_999))
    assert said == []
    assert len(failures) == 1
    assert "instructions is 2,000,000,000" in failures[0]
    assert "over its budget 1,999,999,999" in failures[0]


def test_a_missing_limit_fails() -> None:
    failures, _ = startup.judge(startup.Startup(total=10, driver=0), {})
    assert failures == [
        "startup to the first frame: instructions is 10 (and 0 in the software GPU driver)"
        " with no budget"
    ]


def test_the_script_output_holds_the_main_threads_file() -> None:
    output = f"runtime arch=aarch64\nstartup-file /tmp/startup.out-01\n{CALLGRIND}"
    assert startup.parse(output) == startup.Startup(total=3100, driver=2000)
    assert startup.parse("runtime arch=aarch64\n") is None


def test_the_checked_in_limit_has_a_reason_and_a_verifier_may_replace_it() -> None:
    budgets = gate.read_budgets()
    shared = budgets["startup"]["instructions"]
    assert shared["max"] > 0 and shared["why"]
    profile = calibration.Profile(
        verifier="m-test",
        revision="test",
        fixture="client-frame-instructions/v1",
        runtime={},
        limits={"base": "budgets.json", "startup": limits(5)},
    )
    assert startup.limits(budgets, profile) == limits(5)


def test_the_trend_keeps_the_startup_count_beside_the_boards() -> None:
    native: trend.Boards = {"stress-255": {"elements": 3}}
    instructions: trend.Boards = {
        "stress-255": {"total_instructions": 9},
        trend.STARTUP: startup.counters(startup.Startup(total=30, driver=10)),
    }
    assert trend.with_instructions(native, instructions) == {
        "stress-255": {"elements": 3, "total_instructions": 9},
        trend.STARTUP: {"startup_instructions": 20},
    }
