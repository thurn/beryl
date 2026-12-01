---
trigger: always_on
---
# Antigravity Token-Efficiency Rules

Antigravity auto-compacts only near 512k tokens and its prompt cache evicts
after roughly 5 minutes of inactivity. Every large read or cache miss multiplies
cost across the rest of the session, so keep context small and cache warm.

## Narrow reads and trimmed output

- Search before reading: locate the exact file and line numbers with `rg -n` via
  `run_command` before calling `read_file`.
- Always pass `StartLine` and `EndLine` to `read_file`, keeping each slice to at
  most 150 lines unless the whole file is already 150 lines or shorter. Do not
  call `read_file` without line bounds on long source files.
- When batching parallel reads as `AGENTS.md` asks, batch independent `rg`
  searches and narrow line-range reads — never speculative batches of whole-file
  `read_file` calls.
- Never re-read a file or line range that is already in your conversation
  history and has not changed.
- Each image opened with `read_file` adds roughly 2,500 carried tokens. Prefer
  one contact sheet (`just client film`) or 1–3 targeted PNGs instead of opening
  many individual frames.
- Trim verbose command output (`| head -n 80`, `--quiet`, `--status-level=fail`,
  or filtering to failures) instead of letting thousands of lines enter context.

## Offload broad surveys to `research`

- When you need to survey more than ~5 unfamiliar files, trace behavior across
  several crates, or scan long docs just to find which few files to edit, call
  `invoke_subagent` with `TypeName="research"` and `Model="flash"`.
- Ask the subagent for exact file paths, line ranges, symbol names, and a brief
  summary, then read only those narrow ranges in your own turn.
- Keep small, targeted lookups (1–3 known files) in your own turn.

## Wait for Ignite operations

These steps apply to headless Ignite workers (`cli-` sessions). Each wake
rereads the conversation at the cached input rate. A few wakes can save a fresh
read if the operation finishes while the cache is warm. If you end the turn
while an Ignite operation runs, Ignite resumes you with its result.

- If you expect `ignite run`, `test`, `check`, or `land` to take more than 15
  minutes, start it with `ignite --detach <verb> ...`.
- For shorter operations that may take more than 4 minutes, pass
  `NotificationTimeoutSeconds: 240` to `run_command`. If you are blocked when
  notified the command is still running, schedule one wake with
  `DurationSeconds: 240` and `TimerCondition` set to the Antigravity background
  task ID. This cancels the timer on completion. Set at most three timers for
  the entire operation. If you are still blocked about 15 minutes after the
  operation started, end the turn and say which command you are waiting for.
- If Ignite returns a running handle (exit code 5), end the turn and name the
  handle as soon as you need its result. Do not start a foreground `ignite wait`
  or schedule another wake for that handle. A new shell call would wait for the
  same operation and spend more on cache reads.
- Use the result in the resume prompt. If you need the full reply, run
  `ignite --detach wait <handle>`. If it still returns exit code 5, end the
  turn with that handle again.
- Never use `sleep` loops or background shell monitors.
