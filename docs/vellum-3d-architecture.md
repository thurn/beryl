# Vellum 3D architecture

Vellum 3D is Vellum's native client (`client/`). This document describes the
client core's organization and the constraints its tools check. See
[Vellum 3D](vellum-3d.md) for the frame contract, determinism, hosts, rendering,
card faces, threads, sound and bug reports.

Terms used throughout:

- **The session** is the Rust code that runs a game and tells a client what to
  show (`vellum_session`). **A view** is everything one player may see at one
  moment, and **a script** is the list of animation steps that turns the
  previous view into the next. Both are defined in `vellum_protocol`.
- **The client core** is the code that turns views, scripts and input into a
  frame.
- **A recording** is the session's messages to one seat, saved, which the tools
  replay through the client with no rules engine running.
- **A level** is one of the three groups of crates described below. The word
  "tier" is not used for them, because it already names the two visual tiers,
  Baseline and Enhanced.

## What the first three weeks showed

The client took 528 changes in its first three weeks, 209 of them fixes. Read
together, the fixes show which properties the code did not guarantee and so had
to be repaired one case at a time.

| What kept going wrong                                                                              | How often                                                       | What was missing                                                                                                                            |
| -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| A card could not be pressed, or a card in flight was hidden, on a crowded hand, row, stack or pile | About 39 fixes; the same press-square fix was made 11 times     | Each zone computed its own poses, overlap and scrolling. Nothing guaranteed a pressable card for all of them.                               |
| A phone prompt, panel or button sat on the cards, or was too small                                 | About 20 fixes, and about 163 `phone` branches through the code | The phone layout was the desktop layout with exceptions, written wherever one was needed.                                                   |
| A mark, count or label did not follow the thing it belonged to, or sat on other text               | About 11 fixes                                                  | Things on the table and things in the flat layer were two systems. Each feature worked out for itself where the other system's things were. |
| A limit in `data/client/gates.json` had to be measured again                                       | About 24 fixes, and 45 fix commits touched the file             | Limits were pinned to exact measured counts, so every change that added work, and every pair of changes landing together, moved them.       |
| A screen read wrongly in the app but passed every tool                                             | 5 fixes                                                         | Only the picture tool's host loaded glyphs and card faces the way the checks assumed.                                                       |
| A change to `vellum_protocol` broke Vellum 3D's test builders                                      | 6 fixes                                                         | Vellum 3D built protocol values by hand in its own workspace.                                                                               |

Three more facts shaped the design:

- **One crate holds everything.** `vellum_scene` is 68,900 lines of source in
  264 files. Its modules import each other in 36 mutual pairs. An edit to one
  prompt recompiles all of it, which takes 1.3 to 2.1 seconds of the 3 seconds
  between an edit and the output of `just client tree`.
- **Every feature edits the same three places.** The `Client` struct has about
  55 fields. A screen or overlay adds a field there, a variant to the `Press`
  enum and an arm to `Client::press`.
- **An agent has no map.** Before changing the client an agent reads about 2,400
  lines of guidance, more than half of it about matching the web interface. No
  command lists the client's parts.

## Decisions

Later sections refer to these by number.

- **A1. Arena is the reference for game flow, timing and layout.** The client
  uses the regions and camera from its native layout profiles.
- **A2. Three levels of crates: toolkit, game and app.** The toolkit level knows
  nothing about Magic: it names no type of `vellum_protocol`, no zone, no prompt
  and no card. A check holds the levels apart.
- **A3. The division into crates preserved behavior.** The split landed before
  changes to arrangement, layout profiles and features.
- **A4. Layout profiles: any number, and three are shipped.** A profile
  describes the table and the screen for one class of window. Desktop, phone
  portrait and landscape are chosen by window size, orientation and whether the
  host has a touch screen. Features use the profile's slots and size class.
- **A5. Frame cost is held to budgets, and its trend is recorded.** A board's
  work counters must stay under a fixed budget. The measured counts are not
  committed. A job at the tip of `staging` records them and files a ticket when
  one jumps or drifts.
- **A6. Interface tests run the distinct moments.** Each recording has a
  signature of what the client can tell apart in it. The tests that gate a
  client change run one recording for each distinct signature, and every story.
  Every moment of every card runs afterward, at the tip.
- **A7. A screen, overlay or HUD piece is a self-contained feature**: its own
  state, its own closed set of messages, an update function and a pure view
  function, in one directory, listed in one registry.
- **A8. Tuning values, motion curves and effects are data files that reload
  without a recompile.** Shaders and the primitives that effects are made of
  stay code.
- **A9. Legibility to agents is held by a generated map and by caps on the
  guides**, not by prose that is kept current by hand. The client-core crate cap
  prompts a search for a natural seam (see
  [Levels and crates](#levels-and-crates)).
- **A10. Everything on screen is a node of one tree, and relations between nodes
  are declared.** A mark is anchored to its card and a prompt dock keeps clear
  of the rows, because the code says so once, and the toolkit solves it.
- **A11. A state made without the rules engine is a story: a text file in the
  notation the tools already print.** Any moment of any recording can be written
  out as a story. Card specs, fixtures and the playground are unchanged.
- **A12. New agent tools: `map`, `explain`, `new` and `story`.**

Of the first design's decisions, C3 (a retained tree of named elements laid out
with flexbox and grid) is extended by A10 to the table. C10 (the gate holds the
worst single frame as well as the total) stands, held to budgets by A5. C14
(interface tests are fast enough to run before every push) stands, with A6
choosing which recordings run. The others are unchanged.

## Levels and crates

The client core has fifteen crates in three levels. A crate may depend on crates
listed above it in its own level and on crates of a lower level.

| Crate         | Level   | What it holds                                                                                                           | Comes from, in `vellum_scene/src`                                                        |
| ------------- | ------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `kit_base`    | toolkit | Ids, geometry, paint, typography, `Pose`, curves, design tokens and the data store                                      | Shared types, `tokens.rs`, `data.rs`, curves and segments of `motion.rs`                 |
| `kit_text`    | toolkit | Shaping, line breaking, glyph requests                                                                                  | `text/`                                                                                  |
| `kit_frame`   | toolkit | `Frame`, `Draw` and `Material`: everything a renderer reads                                                             | `frame.rs`, `frame/`                                                                     |
| `kit_ui`      | toolkit | Elements, styles, flexbox and grid layout, widgets, focus, text entry, transitions, scrolling                           | `element/`, `layout/`, `widgets/`, `input.rs`                                            |
| `kit_space`   | toolkit | Objects in table space, the camera, tracks, containers and the arrangement solver                                       | `motion.rs`, `table/camera.rs`, the generic parts of `table/`                            |
| `kit_fx`      | toolkit | Effect primitives, the effect player, lines and outlines between nodes                                                  | `effects/`, the shapes of `light/`                                                       |
| `kit_scene`   | toolkit | The one tree: nodes, relations, the solve order, paint order, hit testing, input routing, the `Feature` trait           | `agent/hit.rs`, `pointer/`, and new code                                                 |
| `kit_probe`   | toolkit | The tree printout, locators, actions, the interface checks, toolkit stories                                             | `agent/`, the generic parts of `driver/`                                                 |
| `game_table`  | game    | Each zone as a container, for each profile: rows, hands, the stack, piles, trays, badges                                | `table/`                                                                                 |
| `game_play`   | game    | Scripts compiled to tracks, verbs, beats, life and mana floats, notices, sound cues, arrows and marks                   | `play/`, `verbs/`, `beat.rs`, `notice.rs`, `sound.rs`, `light/`, `art/`, parts of `hud/` |
| `game_hud`    | game    | The game screen's features: prompts, life totals, the log, the inspector, the pile viewer, the opening hand, the result | `hud/`, `prompts/`, `inspect/`, `navigation.rs`, parts of `screens/`                     |
| `game_manual` | game    | The manual table and its lobby                                                                                          | `manual/`, parts of `screens/`                                                           |
| `game_probe`  | game    | Game elements in recordings, table and feature stories, checks that read scripts                                        | `driver/element.rs`, `agent/steps.rs`, `testing.rs`, `probe.rs`                          |
| `app_screens` | app     | The screens with no game: start, settings, bug report, the story browser, testing                                       | `screens/` and the settings sheet's controls                                             |
| `app_client`  | app     | `Client`: the feature registry, routing, session commands and the test driver that runs the client                      | `client/`, `command.rs`, `settings.rs`, parts of `driver/`                               |

The supporting crates are `vellum_render`, `vellum_assets`, `vellum_host`,
`vellum_inspect`, `vellum_pictures`, `vellum_record` and `vellum_3d`.
`vellum_render` and `vellum_assets` depend on toolkit crates only, so an edit to
a prompt no longer rebuilds the renderer.

Rules, each held by the `levels` check from `data/client/levels.json`:

- **A toolkit crate does not depend on `vellum_protocol`**, on a game crate or
  on an app crate, and its source names no Magic zone, step or card type. A game
  crate hands the toolkit plain values: an opaque key for each object, a label
  for the tree printout, a size.
- **A game crate does not depend on an app crate.**
- **The toolkit is tested with no Magic in it.** Its tests and stories build
  rows of plain rectangles and trees of plain elements, so a change to the
  protocol cannot break them.

## Localization

`vellum_messages` generates message IDs, argument names and typed `Msg`
constructors from `data/words/en-US/*.ftl`. The engine and manual table send
message values and arguments in the protocol; card names and other data remain
text. `vellum_words` formats messages with Fluent and supplies locale-aware
sorting, case, numbers and lists through ICU4X. English is compiled in; a folder
loaded at run time falls back to English for each missing message.

The inspector and interface tests have two pseudo-locales: `doubled` expands
text to expose layout constraints, and `japanese` substitutes Japanese
characters to exercise wrapping and script fonts. Neither is a translation.

### Adding a language file

1. Create `data/words/<locale>/` and add Fluent `.ftl` files with the IDs and
   variables from `data/words/en-US/`. Translate values and plural forms while
   preserving the arguments, nested messages and symbols. Missing messages fall
   back to English. The English files' headers describe message conventions.
2. Load the folder with `Words::load_folder(locale, path)` to exercise the
   translation. Locale operations need the corresponding ICU data; adding a
   locale outside the formatter's compiled data also requires generating that
   data as described in `engine/crates/vellum_words/src/locale.rs`.
3. Supply any needed script font and localized card-image table separately;
   `data/AGENTS.md` describes the font manifest and printing tables. Integrating
   a language into the app's settings and asset delivery is separate from
   loading a Fluent folder.

## The scene: one tree

Everything on screen is a **node**: a card, a pile, a row, a prompt bar, a
button, a line of text, an arrow, a mark. A node has an id, a role, a name, a
parent and a **space**: table space for things that have a pose under the
camera, or screen space for things laid out in logical points. The tree printed
by `just client tree` is this tree.

Nodes are related in three ways, and each relation is declared where the node is
made:

- **Anchor.** A node stands at a point of another node's box on screen: a mark
  on its card, a count on its pile, an arrow's end on its target, the inspector
  beside the card under the pointer, a tooltip over its button. The anchored
  node follows its target on every frame with no layout and no allocation.
- **Keep clear.** A node names what it must not cover and the places it may
  stand, in order of preference: the prompt dock stands at the right of the
  viewer's strip, or else at the right of the middle band, or else at its left,
  taking the first that is clear of the viewer's rows and the stack.
- **Show.** An element shows a table object in its box, as the pile viewer and
  the opening hand do. The object is drawn in the box and cut to the box's clip.

The toolkit solves a change in a fixed order, once, with no iteration:

1. The table's containers arrange their items (see [Arrangement](#arrangement)).
2. Screen-space layout runs, with the boxes of the table's nodes known, and each
   keep-clear node takes its first clear place.
3. Anchored nodes are placed from their targets.

An anchor or a keep-clear relation never moves anything on the table, which is
why the order needs no second pass. The split between `handle`, `prepare` and
`frame` is unchanged: steps 1 and 2 run in `handle` and may allocate, and a
frame that only animates does step 3 for the nodes whose targets moved.

Two policies that features used to apply case by case belong to the tree:

- **Paint order.** Nodes are drawn in bands, in one order for every profile: the
  table at rest, things moving over the table, screen panels, objects shown in
  elements, overlays, and what the pointer is dragging. A card in flight is
  therefore above every card at rest without its verb saying so.
- **Hit testing and input.** One hit test walks the tree in reverse paint order.
  Pointer, touch and key input reach a node through one router, and the node's
  feature receives a message. The game, the manual table and touch no longer
  have routes of their own.

The interface checks gain one rule, **relations hold**: on every frame an
anchored node is within its tolerance of its target, and a keep-clear node
covers none of what it named. It replaces the check written for marks alone.

## Arrangement

A **container** is a node that arranges items in a region of the table: a
battlefield row, a hand, the stack, a pile, a tray of cards held up to be chosen
from. A container has a **policy** from a closed set:

| Policy    | Arranges its items                                  | Used by                                  |
| --------- | --------------------------------------------------- | ---------------------------------------- |
| `row`     | Side by side, in groups, from one end or the middle | Battlefield rows                         |
| `fan`     | In an arc, toward the viewer                        | Hands                                    |
| `cascade` | Stepped, each partly under the next                 | The stack                                |
| `pile`    | Stacked, with a count                               | Libraries, graveyards, exile, twin piles |
| `grid`    | In rows and columns                                 | Trays, the pile viewer, the opening hand |
| `spot`    | One item alone                                      | A card held up to be read                |

An item is a key, a size, whether it can be pressed, the key of the group it
belongs to and the key of the item it lies under, if any. The game level decides
which items a container holds and how they are grouped. The solver,
`kit_space::arrange`, decides where they go, and it alone guarantees:

- **A press square.** Every item that can be pressed and is in view keeps an
  uncovered square on screen of the profile's target size, 24 points on the
  desktop and 40 on a phone, measured through the camera.
- **One overflow order.** A container with too many items for its region tries,
  in this order: full size; identical items gathered into piles with a count;
  items overlapped down to the press square; the container scaled down to its
  least scale; a window that scrolls, with a count of the items off each end.
  Each policy and each profile says which of these it allows.
- **Stable places.** An item that leaves moves only the items after it.
- **A pure result.** The same items, region, camera and scroll offset give the
  same poses. The result records which overflow stage applied, which
  `just client explain` prints.

A fix to how a crowded container looks is made in the solver, once, and every
zone and both profiles get it.

## Layout profiles

A **profile** describes one class of window: when it applies, the camera, the
table's containers and their regions, the named **slots** of the screen where
features stand, the sizes of touch targets and text, and the windows its tests
run in. A profile is a data file, `data/client/profiles/<name>.json`, and one
module in `game_table` for what data cannot say.

- **Three profiles are shipped**: `landscape` for a window wider than tall whose
  shorter side is under 500 points, `phone` for any other such window, and
  `desktop` for windows with at least 500 points on both sides, including
  landscape tablet windows. On touch hosts the `phone` profile also applies to
  larger portrait windows. Hosts and inspection tools use `Profiles::for_size`
  to choose.
- **The landscape table** is banded like the phone's but laid out like the
  desktop's: each side has its creatures in front and one back row behind them,
  the lands from the left and the other permanents from the middle, with the
  piles at the left and the stack at the right. Its camera is moved until the
  table is centred in the battlefield (`phone::centred`), and its rows reach
  only as far as the battlefield's edges (`clearance::inside_battlefield`), so
  one set of numbers fits both short and wide phones. A card is drawn at least
  36 points wide on the smallest iPhone, and pressed over 40 with the press
  margin around it; a crowded row shrinks its cards to no less than 48 points
  wide, and its lands to no less than `land_least_height`. The back rows keep
  room for the piles at the left and the prompt's buttons at the right, the
  creatures' rows keep room for the phase icon, and the stack's column at the
  right is kept clear of the rows (`banded::Stack::reserved`).
- **A feature asks for a slot by name**, as `slot("prompt.dock")`, and for the
  profile's **size class**, compact or regular, when its content differs by
  size. It never asks which profile is in use.
- **Profile names belong in their definitions and data.** The `profile-words`
  check fails on any use outside those files.
- **Adding a profile** is adding a data file, a module and a row of the test
  matrix. `just client new profile` clones the landscape profile as an explicit
  preview that tools select by name.
- **The table has one of two shapes**, `TableShape::PerPlayerPiles` or
  `SharedPiles`, taken from whether the view has `shared` (the shared-deck
  format, `engine-architecture.md` §12.4). A per-player table has six piles, a
  library, graveyard and exile for each player, placed by the profile's `piles`
  data. A shared table has three: the library, the graveyard and the exile pile,
  placed by the profile's `shared_piles` data, and the places the per-player
  piles had stay empty. Hands, rows, the stack, life totals and the prompt tray
  do not change, except that the battlefield rows beside the shared piles start
  right of them (`table::clearance`). The three piles stand in one column at the
  table's left edge: the library on the seam between the two players' creature
  rows, the graveyard above it and the exile pile below it. On the desktop
  `shared_piles` holds their positions (`library`, `graveyard` and `exile`) and
  a scale. The phone and landscape profiles hold a `width`, the inset `left` and
  the `gap` between two piles of the column. A card moves between a shared pile
  and a hand, the stack or the battlefield with the same verbs as any other,
  from the pile's position.

## Features

A **feature** is one screen, overlay or piece of the HUD: the prompt bar, the
game log, the pile viewer, the settings sheet, the bug report, the start screen.
Each is one directory holding:

- **State**: a plain struct. It holds only what the session does not know, such
  as whether the log is folded, how far a list is scrolled or the text of a
  draft. Anything that follows from the latest view or prompt is computed in the
  view function, so the client keeps no copy of the game that can disagree with
  the session's.
- **Messages**: a closed enum of what can happen to the feature. A message is a
  value, so an unchanged element compares equal and a test can print it.
- **`update(state, message, context)`**, which changes the state and may send a
  session command, ask the host for something or send another feature a message.
- **`view(state, inputs) -> Element`**, a pure function, run again only when the
  state or an input changes.
- **Stories**: the feature in the states worth looking at.

`kit_ui` carries a message through an element without knowing its type, as an
opaque `Action` that can be compared and printed, and the router hands it back
to the feature that built the element. `app_client` holds the registry, the one
list of features, and routes. `Client` holds no feature's state by name and no
`Press` enum.

### What a player's marks come from

A feature that draws what a player has beside life and mana reads it from the
player's view, and keys on a kind the protocol names: `designations` (the
monarch and the initiative), `emblems` (their names), `dungeon` (the card and
the room of the venture marker) and `completed_dungeons`. The badge feature
(`game_hud/src/hud/badges.rs`) keeps one element for each designation as its
holder changes, so the layer can glide it between the holders' slots. It reads
the view at rest, after the last script to end, and a script step moves a badge
as the ability that moves it resolves.

### Menu and game boundaries

[Menu navigation](../client/crates/app_client/src/client/menu.rs) belongs to
`app_client`. Home, setup, Multiplayer, About and Developer Tools are pages of
`Screen::Start`. Gallery, Testing and Lobby retain their own screen identities.
A page records its opener and scroll position. The lobby also remembers which
deck and seat a detail page describes. A new peer snapshot can invalidate a held
action before release.

The [Settings feature](../client/crates/app_screens/src/screens/settings)
receives a presentation from the client. The menu card and in-game tabs send the
same settings changes to the host. A live game or table can cover a menu route,
so check the displayed screen before drawing the card or taking focus. Consent
is the exception. A new session can have a board before the player answers. Keep
its hand, player controls and mulligan prompt hidden until then.

The [Amethyst renderer](amethyst/README.md#rendering-in-vellum) consumes surface
records from the layout. The hit tester uses the original rectangles while the
light, elevation and opacity change. Opening a menu adds no game state to the
session protocol.

## Data and reload

Values that are tuned are data: the camera, regions, sizes, durations, curves
and the definitions of effects. They live in `data/client/` as JSON, one file
per subject, and `kit_base` reads each into a typed struct once.

- **The client core still reads no file.** A host hands it the data as an input,
  as it hands it a view, so a frame is still a function of the inputs.
- **A release build embeds the files.** The text tools, the picture tools and
  the app started with `--watch` read them from the checkout, and the app reads
  them again when one changes.
- **A file is validated when it is read**: an unknown key, a missing key or a
  value out of range fails with the file and the key. The
  `client-validation:tuning` check reads every file and fails for a key that no
  code reads.
- **A frame looks nothing up by name.** Values are resolved into structs when
  the data arrives.

`just client app --watch` loads runtime tuning from `data/client/` or
`VELLUM_CLIENT_DATA`. To watch with no window, run
`just client app --window none --for 3000 --watch`. A valid edit is recorded in
the frame log and places the table again, recompiling unfinished scripts. If an
edit fails validation, the app keeps the last valid data and shows a notice
until a valid edit arrives. The log names the file and the validation error.

To change how far a card lifts, edit `light.json` and run `just client png`. The
picture tool reads the new value without compiling.

### Effects

An **effect** is a data entry: a name, what it plays on, and layers on a shared
clock. Each layer is one **primitive** with its parameters on curves. The
primitives are a closed set that `kit_fx` implements once: a sprite of one of
the light shapes, a ring, a burst, a streak along a path, particles from an
emitter, a parameter of the subject's own surface (whiten, tint, dissolve,
opacity), a shake of the picture, and a number that floats away. A layer may be
marked for the Enhanced tier only.

The 44 effects are defined in JSON, one file each in `data/client/effects/`
(with `palette.json`, the tints they share). An effect's drawing needs a data
entry and a story. Changes to the primitive set belong in code.

Each definition in `data/client/effects/` names its default anchor. The shared
step timing supplies the effect's duration from `data/ui-conventions.json` and
can name an explicit target. When the timing has no effect duration, the effect
lasts as long as the step. Each layer's interval defaults to 0 through 1, with
the run's end excluded. It samples the run's eased clock by default. An elapsed
clock lets a layer, such as a floating number, advance uniformly while light
follows the run's easing.

A layer parameter can be a constant, a ramp, a two-ramp envelope, a power of the
remaining time, or a wave. A ramp adds `by` to `from` over the interval from
`start` to `end`, with optional easing and drift. A wave's amplitude uses a
ramp. The data store decodes these values before playback.

A burst can follow the resolved surface in its paint order, as in `settle`. A
directed sprite starts at an offset in the subject's plane, as in `beam`. The
two particle emitters sweep across a surface or spin toward its center. A
surface layer can show the previous face while a wash covers it, as in `cover`.
The stories under `kit_fx/stories/` play the layers on sample surfaces.

## Toolkit capabilities

The toolkit provides each once, for every feature, instead of where a fix first
needed it.

| Capability        | What the toolkit provides                                                                                               |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Transitions       | A style may declare how a property changes over time, and how an element enters and leaves                              |
| Scrolling         | Any element or container scrolls by wheel, drag, keys and touch, by one implementation                                  |
| Grid and flexbox  | Both, on every element                                                                                                  |
| Anchoring         | Any node to any node (A10)                                                                                              |
| Clipping          | A table object shown in an element is cut to its clip                                                                   |
| Paint             | Layered and inset shadows, drop shadows, linear and radial gradients, masks, blur and backdrop blur, grayscale, borders |
| Text              | Styled spans, inline symbols, truncation, entry and selection                                                           |
| Focus and keys    | A focus target list across table and flat UI, directional search, group jumps, and one bindings table with overrides    |
| Pointer and touch | Hover, press, long press, wheel and drag, recognized in one place                                                       |
| Drag and drop     | Dragging an item from one container to another                                                                          |

The same scroll recognizer takes input for clipped elements and arranged
containers. A flat element keeps its offset with its retained node and scrolls
in points. An arranged row scrolls in whole groups and reports the counts off
each end. After a touch drag, the client samples the offset track on its frame
clock before it draws.

A style truncates text with `Style::truncate` (`kit_text::text::Truncate`): the
text keeps to a number of lines and the last one ends with an ellipsis, as CSS's
`text-overflow: ellipsis` and `line-clamp` cut it, so a caller no longer
shortens its own string to pass the "text fits" check.
`kit_scene::targets::focus_targets` builds the frame's focus target list as a
pure function of the `Frame`, the modal `Scope`, and a table-group mapping. It
covers interactive controls in the flat layer and objects on the table (cards,
piles, and players), each with its uncovered press point and group (`Table`,
`Edge`, or `Sheet`). `kit_scene::focus_search::nearest` moves focus to the
nearest target whose center lies within 45 degrees of the requested direction
(scoring distance along the direction plus sideways offset), while group keys
(`Tab`/`Shift+Tab` and `1`–`5`) cycle or jump between groups. An element with
`holds_focus` (a sheet, an overlay, the pile viewer) or an open context menu
scopes focus to itself. Actions and their default keyboard chords, aliases, and
controller button names live in `data/client/input.json`, layered under the
player's saved `Overrides` via `kit_scene::rebinds` and editable in the Settings
Input tab. Features declare their shortcuts as data on their registry entry
(`kit_scene::Shortcut`), and the client's router in `app_client`'s
`features::keys` sends a key no focused element took to the matching feature.
`Client::shortcuts` lists every declaration, and `Shortcut::describe` gives a
binding's words for a menu row or tooltip. `Client` matches no chord of its own.

Stories exercise each capability's drawing and layout.

## Scenes: recordings and stories

Every tool that shows or checks the client takes a **scene** by name. A scene
comes from one of two places.

- **A recording is played by the rules engine.** Card spec moments are generated
  from each card's definition and scenarios. Fixtures are boards or seeded games
  stopped on a condition. Playground examples are games a person plays. Anything
  the engine can play is reached this way, and none of it changes. A fix to how
  a card behaves in the interface still adds a scenario or a fixture.
- **A story is a text file with no engine behind it.** Stories are for what the
  engine cannot reach or need not: a board at capacity whose cards all have
  different names, an app screen with no game, and toolkit samples such as a row
  of forty rectangles or a button in each of its states.

A story is written in the notation the tools print: a line of a story is a line
of `just client tree`, with the few things the printout leaves out. There is one
story form for each level of thing: an element tree, a container with its items,
an effect, a feature's state, and a table with its view and script.

- **Any moment can be written out.**
  `just client story from <scene> --at <moment>` writes that moment as a story,
  and replaying the story gives the same tree. A fault seen in a real game is
  written out, cut down to what shows it, and kept as a test.
- **A story lives beside what it shows**, in the `stories` directory of its
  crate or feature, and is named `story/<crate>/<name>`.
- **Stories replace the states that were built in Rust by hand**: the stress
  boards, the `screen/*` recordings, the sample views of the scene's tests and
  the gallery screen's samples. About → Developer Tools opens the Gallery. A
  story preview keeps its authored profile and window. With a recording library,
  Testing also offers stories, scenario replay and card playground examples. The
  scenario browser lays out at most 64 results per page to keep text positions
  precise on a large library. The playground dock at the table switches
  examples. The tools host reads stories from the checkout and release builds
  embed them.
- **The builders of protocol values belong to `vellum_protocol`**, behind a
  feature that only tests and tools turn on, so that a change to a protocol type
  fixes its builder in the same commit.

## The agent interface

The [command conventions](vellum-3d.md#the-agent-interface) apply to the
architecture tools:

- **`just client map [kind]`** prints the client's parts from its own
  registries: crates by level, features, containers, profiles and their slots,
  verbs, effects, primitives, roles, data files and checks, each with its path.
- **`just client explain <scene> --at <moment> <locator>`** prints why a node is
  where it is and looks as it does: its container, policy and overflow stage;
  its anchor or the places it tried to keep clear; and for each style value the
  rule, token or data key that set it, with paths.
- **`just client new <kind> <name>`** writes the files of a new feature, widget,
  container policy, profile, effect, verb or story, with a first story and a
  first test.
- **`just client story`** lists stories and writes one from a moment.

The guides are held to sizes:

- `client/AGENTS.md` is at most 150 lines, and says what the levels are and
  where to look.
- Each crate has an `AGENTS.md` of at most 60 lines.
- Each kind of thing that `just client new` writes has a recipe of at most 30
  lines.

The `guides` check holds the sizes, and fails for a kind in the map with no
recipe. Structure is recorded by the map, which cannot go stale, and the guides
say only what a program cannot.

## Checks

- **The interface checks** apply the same rules to standalone stories and corpus
  recordings, including whether the declared layout relations hold.
- **The corpus** selects recordings by distinct **signature** and includes every
  fixture from `data/client/fixtures.json`. A signature covers what the client
  can tell apart in a recording: the shape of each view (how many objects in
  each zone, grouped as the table groups them), each script's verbs and beats,
  each prompt's shape and its numbers of candidates and buttons, and each text's
  measured number of lines. Card names and rules text are left out.
  `data/client/corpus.txt` names the corpus, and the recordings pack built
  before a landing holds only those recordings.
- **At the tip**, a job with no deadline records every moment of every card,
  runs the interface checks on all of them, and files a ticket naming any
  signature the corpus lacks, with the command that adds it.
- **Budgets.** `data/client/budgets.json` gives each gated board a budget for
  its worst frame and its total, for each work counter, and for the fragments it
  shades. A count over its budget fails. A count under it passes. A budget is
  set from the floor device's frame time with headroom, with the derivation
  beside it, and is changed by a deliberate change that says why. A frame that
  only animates still allocates nothing, which has no budget because the limit
  is zero.
- **The trend.** An Ignite exploration check records the gated boards at the
  verified tip. It includes Callgrind instruction counts when the benchmark
  machine is free. A rise of more than 5% since the previous measurement or more
  than 10% since the oldest measurement within seven days files a ticket naming
  the commit. `just client trend record` measures the current checkout,
  `just client trend check` checks the saved counts, and `just client trend`
  shows recent measurements. Each row records its verifier and calibration
  digests. The series for the selected profiles lives at
  `$VELLUM_CACHE/b3d/trend/<verifier>/<digest>.jsonl`.
- **Compile cost** is measured outside the landing gate by Ignite's rebuild
  counts for edits to the prompt bar, button widget, battlefield rows and
  bundled flat-layer tuning. `ignite rebuild client-flat-tuning` appends a
  newline to `data/client/flat.json`, which `kit_base` and `vellum_3d` embed at
  compile time. The extra newline leaves the parsed tuning values intact and
  lets Ignite measure the work of rebuilding the bundled data. Ignite restores
  the file after the measurement.

## Hosts and assets

One asset service prepares glyphs, icons and card faces, and every host uses it:
the desktop window, the two phone programs and the windowless host that draws
pictures. The hosts differ only in where frames go and where input comes from.
The text tools keep their stub atlas, which answers every glyph the client asks
for, because they draw nothing.

## Where a thing goes

| To add                            | Add                                                   | In                                         |
| --------------------------------- | ----------------------------------------------------- | ------------------------------------------ |
| A screen, overlay or HUD piece    | A feature directory and a line of the registry        | `game_hud`, `game_manual` or `app_screens` |
| A prompt shape                    | A feature under the prompts, and its `ShapeBody` arm  | `game_hud`                                 |
| A verb                            | One file, and its entry in `data/ui-conventions.json` | `game_play`                                |
| An effect                         | A data entry and a story                              | `data/client/effects/`                     |
| A new way to arrange cards        | A policy of the solver, with stories                  | `kit_space`                                |
| A zone, or a zone's new behavior  | A container declaration                               | `game_table`                               |
| A window class                    | A profile                                             | `data/client/profiles/`, `game_table`      |
| A widget                          | One function returning an element, with stories       | `kit_ui`                                   |
| A way to draw                     | A paint capability or a primitive, with stories       | `kit_ui`, `kit_fx`, `vellum_render`        |
| A tuning value                    | A key of a data file                                  | `data/client/`                             |
| A test of a state no game reaches | A story                                               | Beside what it shows                       |
| A test of a card's moment         | A scenario in the card's file                         | `rust/cards/`                              |

`just client new` writes each of these, and `just client map` shows the ones
that exist.
