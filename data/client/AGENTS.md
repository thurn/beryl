# Client data

The app embeds runtime data. Tools load it from the checkout or from
`VELLUM_CLIENT_DATA`. The host passes validated `kit_base::data::Data` to the
client. Run `just client data` to validate it, including inspection-only
profiles.

- `autoplay-seeds.json` lists passing autoplay regression runs as objects with a
  `seed`, `deck` and `seat`. A fault fix adds its seed only after that run
  passes.
- `../size-limits.json` records release artifact and nightly base download size
  limits.
- `budgets.json` sets each gated board's worst-frame and total work limits,
  handle allocations, peak draws and fragment limits for both visual tiers,
  `memory.peak_bytes` for the peak live heap bytes of a recorded game, and under
  `startup` the instructions the app's main thread may execute from process
  start to its first frame (`tools/src/vellum_tools/client/startup.py`). Each
  limit has a `max` and a `why`.
- `frame-calibration.json` records each registered verifier's reference revision
  and runtime for the native and Callgrind frame gates. See
  [Frame calibrations](../../docs/vellum-3d.md#frame-calibrations).
- `levels.json` records the client-core levels and dependency order.
- `fixtures.json` defines the games, scripted boards and manual tables played by
  the native recorder and the shared script checks. The optional
  `client_end_presses` map tells the headless client to press a named control
  after a recording settles, from the first seat's view.
- `corpus.txt` lists the first recording by name for each distinct signature and
  every fixture. `just client corpus --update` writes it. The
  [game probe guide](../../client/crates/game_probe/AGENTS.md) defines the
  signature.
- `screens.json` names screens and prompt shapes with the recording, moment and
  tree line that show them.
- `conventions/` maps entries in `data/ui-conventions.json` to recordings with
  `at` and `shows`: `settled.json` holds those Arena was seen to do,
  `not-seen.json` those no recording shows, and `exception.json` and
  `no-equivalent.json` the rest. An entry moves to `settled.json` when the
  `arena-video` skill's procedure for settling a convention has been followed. A
  recording can specify actions (`do`), seat, layout and whether to let the
  frame settle (`still`). The inspector checks keys and recording names.
- `profiles/` holds window conditions, cameras, container tuning, slots,
  interface thresholds and test windows. `camera-fit.json` holds Arena card
  corner measurements that `just client camera-fit` fits to the desktop camera.
- `effects/` defines runtime drawing layers. The shared effect names and
  durations live in `data/ui-conventions.json`.
- `gates.json` holds material shader limits and the interface audit's frame
  limits. The limits count full frame checks and fault diagnostics.
  Visibility-only samples follow each judged step's sampling window and the
  replay clock. `test-faults/` holds the allowed fault counts by test and rule,
  split into one `<variant>.json` file per window, locale or scale variant (such
  as `1024x640.json` or `375x647-japanese.json`). A lower count is reported so
  `just client test --update` can record it.
- `verbs.json`, `catch-up.json` and `slide.json` tune verb motion, queued
  scripts and table regrouping. `pointer.json` and `audit.json` tune input and
  interface checks.
- `input.json` lists the actions a key or controller button gives (moving focus,
  Confirm, Cancel and the rest), each with an id, a label, a context and a
  default key and button, and the numbers that turn the controller's stick into
  repeating directions. The player's changes are stored by action id in the
  settings (`kit_scene::rebinds`), so never rename an id.
- `card.json` supplies card dimensions and stacking, and `badges.json` supplies
  badge sizes. `light.json` and `own.json` supply lines, marks and control
  symbols drawn into the light atlas. `lighting.json` supplies renderer
  lighting, shadows and bloom.
- `hud.json`, `flat.json`, `notices.json`, `revealed.json` and `shown.json` tune
  presentation. `frame-rate.json` and `tier-probe.json` tune host pacing and
  startup tier selection.

`motion-recordings.json` names the replay that demonstrates each listed verb,
effect and mark. `just client motion-film` uses the verb entries to select a
replay. Its `enhanced` entries name the scenes and draw or motion observations
that demonstrate each Enhanced effect. Run
`ignite test client-test:vellum_inspect_tests::all::enhanced_effects::enhanced_effect_fixtures_pass_every_tick`
to check those scenes on every tick and require each observation.
