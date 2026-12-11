# Amethyst

Amethyst is Vellum’s design system. A player looking at the main menu sees a
single card resting above the same table where they play Magic. Move the mouse
along a button and a glint travels around its silver edge. Press it and the face
sinks, the shadow tightens and the violet light gathers at the point of contact.
Open Settings and the same card holds a different set of controls.

![Vellum’s main menu on Tideglass Observatory. Single Player has focus. Quit is in the upper-right corner of the desktop.](images/main-menu.webp)

This is the **design target** for Vellum’s native menus. The pictures are
reference mockups. The [current client](../vellum-3d.md) and
[UI conventions](../ui-conventions.md) describe what ships, including the
existing Settings tabs. Amethyst replaces those tabs with a continuous list. The
measurements below use logical points at a 1600 × 900 desktop viewport. The
motion and lighting values are starting points for tuning in the engine.

[Component sheet](#component-sheet) · [Layout](#one-card-at-every-size) ·
[Light](#light-and-materials) · [Motion](#motion) · [Controls](#controls) ·
[Input](#input-and-focus) · [Review](#review-a-menu)

## Component sheet

[![The menu frame, checkboxes, dropdown, sliders, header, icons, tooltip, bindings, type samples and six color swatches.](images/components.webp)](images/components.webp)

Open the sheet at full size to inspect the controls. Its pixel labels refer to
the reference viewport. The larger image files preserve fine edges for review.
Build the controls from geometry, materials, type and effects. The illustrations
belong in the design reference. Baking them into a screen would freeze the
light, text, interaction states and layout.

## One card at every size

The menu always occupies a **5∶7 portrait rectangle**, the proportions of a 2.5
× 3.5 inch Magic card. All menu pages share its silhouette and center. The
tabletop continues to the edges of the display. A change of page keeps the
table, camera, frame and light direction continuous.

On desktop the one application-level exception is **Quit Game**. Its door and
outward arrow sit in the upper-right of the screen, outside the card. The button
is 54 points across, inset about 30 points from the safe edges. It is available
on the main menu. The **×** in the card’s header always closes the current
sheet. It never quits Vellum.

### Fit the frame, then lay out the contents

1. Start with the usable rectangle after the system safe insets. Reserve a small
   gutter for the bevel and shadow. Use 16 points on a phone with room to spare
   and 8 on a short edge.
2. On desktop, aim for a card height of 78.75% of the usable height. On a
   compact screen, use the largest card that fits the remaining space. Given
   available width `W` and height `H`, take the smaller of `W / 5` and `H / 7`
   as one unit. The card is five units wide and seven high. Apply the desktop
   height cap before this calculation.
3. Center the card in that rectangle. Keep the outer size constant across pages.
   Lay out the contents again at the new width and text size. Scale decorative
   insets before reducing space for fingers or text.

| Usable area                         | Card, rounded | What the player sees                                                           |
| ----------------------------------- | ------------- | ------------------------------------------------------------------------------ |
| 1600 × 900 desktop                  | 506 × 709     | The four actions fit with generous space around the wordmark.                  |
| 393 × 780 portrait, 16-point gutter | 361 × 505     | The same stack nearly fills the width. Table remains visible above and below.  |
| 780 × 360 landscape, 8-point gutter | 246 × 344     | Shorter header, tighter gaps and a scrolling body keep the controls reachable. |

The desktop reference renders at 2560 × 1440 with an 810 × 1134 card. Retain
fractional dimensions through layout so that adjacent edges land together.

### Phone and touch

![Paired portrait studies. The left card shows a touch on Settings. The right card shows Audio and Language in the same frame.](images/mobile.webp)

A phone uses the same buttons, fields, headings and order. A finger supplies the
local light on contact. The glow on Settings in the study lasts through the
press. Lifting the finger leaves no persistent hover. Omit Quit on mobile. The
compact client also omits FPS Limit, Full Screen, Resolution and Mute in
background, which the host controls.

- Give each independent action at least **40 × 40 points** of unshared hit area,
  as the [phone profile](../../data/client/profiles/phone.json) requires. Aim
  for 48 where space permits. A small info glyph can sit inside a larger target.
  Exclude that target from the enclosing checkbox row.
- Keep the title, close button and scroll indicators inside the frame. Scroll
  the contents under the header. When the keyboard opens or the device turns,
  fit the card to the new usable area and bring the active field and its label
  into view. Preserve its edit, focus and position in the list.
- At 100%, 115%, 130% and 150% text size, measure the actual translated strings.
  Wrap the label in the left half. If either column no longer fits, give the
  label its own line above the control. Stack binding cells with explicit device
  labels. Grow the row and scroll before truncating text.
- In short landscape layouts, spend the available height on the current
  decision. A dropdown that cannot fit on either side of its field opens a
  scrollable list within the card with the field name as its heading. Back
  restores the previous row. No choice requires a hover or a precise drag.

## Light and materials

Amethyst borrows the quiet invitation of an arcade cabinet in attract mode. Even
while the player is thinking, a faint reflection travels across the bevel and a
few particles drift past the divider. The brightest point belongs to the
player’s current action. An unattended menu never cycles through commands, moves
focus or pretends someone has pressed a button.

![Three views of Settings. A raised neutral button casts a shadow, the pointer lights its right bevel, and a press brings the face close to the panel.](images/button-light.webp)

The oblique view exaggerates depth to show the contact shadow. The normal menu
faces the camera. **Depth must explain light.** The table receives the panel’s
shadow. The panel receives the shadow of each raised button. A dropdown casts
onto the rows beneath it. At the same instant a silver edge can catch a moving
light, cast a shadow and reflect a neighboring violet rim. These relationships
require a shared 3D scene. A CSS prototype can establish the composition and
text metrics but cannot specify the final lighting.

### Build the image from back to front

1. Keep the live tabletop and its camera. The examples use
   [Tideglass Observatory](../../client/crates/vellum_render/assets/tabletops/tideglass-observatory.png).
   Quiet the table under the menu while keeping the surface grain visible.
2. Give the dark glass panel a thin silver chamfer and a fine inset line. Light
   it with a broad cool key from above left. Use a soft cast shadow in the
   opposite direction, darkest at contact. On a raised surface, increasing the
   height widens and softens the shadow.
3. Use a small local 3D light at the pointer’s projection onto the panel,
   slightly above it. Smooth its position over roughly 50 ms. Let surface
   normals and roughness move the reflection along the nearest bevel. Fade with
   distance and respect occlusion. Moving across a label changes the surrounding
   light without brightening individual letters.
4. In the material shader, use distance to the control edge for a crisp,
   approximately 1–2 point emissive line. Add a softer violet falloff over 8–14
   points and a narrow pale glint near the light. Bloom the bright emission in
   linear color. Retain the line when bloom is absent. Keep the center dark
   enough to read.
5. Composite the glyphs, checkmarks and values sharply. Mask particles away from
   text, clip each list to its viewport and keep light from a covered control
   from leaking through a popup. The outer shadow may cross the card edge. Input
   targets never move with a reflection.

### Color and type

These are sRGB reference colors. Convert them to linear values for lighting. A
swatch names a material or a light before shading. A sampled pixel on the
finished surface will vary with angle and illumination.

| Role      | Color     | Use                                                       |
| --------- | --------- | --------------------------------------------------------- |
| Panel     | `#171D28` | The darkest broad surface is ink blue.                    |
| Field     | `#303849` | Neutral fields and raised faces catch a cool reflection.  |
| Selection | `#38256C` | Indigo sits underneath a selected value or checked box.   |
| Glow      | `#9775FF` | Iris supplies the active rim, spill and nearby particles. |
| Heading   | `#D6C5FF` | Pale lavender distinguishes sections and line icons.      |
| Text      | `#F4F2FA` | Near-white text stays steady through a light sweep.       |

Use the [bundled OFL fonts](../../client/crates/kit_base/fonts). The Vellum
wordmark is ordinary Cinzel text. Keep its letterforms intact. Reserve silver
for structure and violet for interaction. A check, a line, a label or a change
in position must still distinguish states in grayscale.

| Element         | Face        | Size | Weight |
| --------------- | ----------- | ---: | -----: |
| Vellum wordmark | Cinzel      |   77 |    515 |
| Page title      | Cinzel      |   43 |    520 |
| Section heading | Cinzel      |   24 |    560 |
| Main action     | Crimson Pro |   34 |    500 |
| Setting label   | Crimson Pro |   21 |    450 |
| Field value     | Open Sans   |   16 |    500 |
| Help text       | Open Sans   |   15 |    400 |
| Binding value   | Open Sans   |   14 |    500 |

## Motion

Every visible, active menu carries a little motion at rest. Type, alignment and
hit regions remain stable. Let the reflected light and drifting dust carry the
idle motion. Give each motion a cause, an initial velocity, a destination and a
way to settle. For a button, animate its height above the panel and derive the
shadow and rim from that height. One change of height drives all three cues.

| Moment      | Physical response                                                                              | Starting values                                                                     |
| ----------- | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Idle        | Dust drifts at different depths. A soft glint crosses a short part of the rim.                 | Keep 12–24 faint motes visible. Stagger lifetimes of 3–7 s and glints 6–12 s apart. |
| Approach    | The light follows the pointer. The nearest edge brightens first.                               | Keep reflected spill local. Reach the hover height in 100–140 ms.                   |
| Focus       | The new target acquires its crisp ring immediately. Light settles around the ring.             | Raise the face about 1 point. Settle the light in 100 ms.                           |
| Press       | The face sinks about 2 points toward its seat. The shadow contracts and the highlight narrows. | Begin on input down. Reach contact in 60–80 ms.                                     |
| Release     | The surface returns under damping. The point of contact fades into the rim.                    | Settle in 120–160 ms. Allow at most one small overshoot.                            |
| Change page | The frame stays in place. The old contents recede slightly as the next layer settles forward.  | Complete the exchange in 180–220 ms. Retain the phase of the ambient light.         |

Retarget an interrupted spring from its current position and velocity. A quick
reversal should feel like catching the same object. Commit an action once on a
valid release, independently of animation completion. Moving off a pressed
button, starting a scroll, losing focus or losing the device cancels the press.
The next input must work while the previous surface settles.

Apply the same physical rules at smaller scales.

- A checkbox settles into its socket on contact. On release the check appears
  immediately and the violet fill spreads from the contact point. Clearing it
  removes the check at once while the light fades.
- A dropdown lifts from the field and opens toward the available space. Keep the
  edge nearest the field anchored. The chevron turns as the shadow grows.
  Reversing the action closes it along the same path.
- A slider thumb stays under the finger. The readout follows the chosen step
  immediately. Only the trailing reflection has inertia. A scroll carries the
  rows, their shadows and their local lights together beneath the fixed header.

Seed particle positions and phases per surface. Spread births across time so a
freshly opened page already has particles in flight. Use the host clock,
including for idle motion. Wake for visible changes and stop requesting ambient
frames when the menu is hidden. Resume without replaying missed bursts. See
[frame scheduling](../vellum-3d.md#drawing-only-when-something-changes) and
[determinism](../vellum-3d.md#determinism).

**Reduce Motion** takes precedence over attract mode. System follows the
operating system. On holds ambient light still, suppresses particles and flares,
and resolves page changes, hover and presses immediately. Off restores normal
motion. Preserve the ring, the selected mark, the shadow at rest and the change
in contrast under a press in every mode.

## Controls

### Main menu

Place the wordmark above a tapered divider with a single four-point glint. Stack
**Single Player**, **Multiplayer**, **Settings** and **About** in that order. At
reference size each button is about 398 × 71 points, with a gap of about 24.
Their labels share one axis. The first action receives initial keyboard or
controller focus. The violet light in the main menu picture belongs to whichever
action has focus or hover. It can move to any of the four.

### Settings

![Settings on desktop. The title and close button sit above a scrolling list. Long gameplay labels wrap before the checkbox column.](images/settings-gameplay.webp)

Keep a fixed header about 96 points high. The title stays centered regardless of
the close button. Inside the card, leave about 40 points on each side of the
content and a narrow lane for the scrollbar. Each section starts with a 25-point
line icon, a heading and a fading rule. The list moves under the header. Keep
scroll position when help opens, adjusting just enough to reveal the
explanation.

The following views show positions in **one scroll**, in reading order.

| Section                                             | What belongs here                                                                                                                    |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| [Gameplay](images/settings-gameplay.webp)           | Auto Tap, Auto Order Triggered Abilities and Auto Choose Replacement Effects start checked. Full Control starts unchecked.           |
| [Graphics](images/settings-graphics.webp)           | Quality Level, FPS Limit, Full Screen, Resolution and FPS monitor. Keep Enhanced visible with an explanation when unavailable.       |
| [Accessibility](images/settings-accessibility.webp) | Font Scale, Reduce Motion and Colourblind indicators. A change of font size reflows the current page around the focused row.         |
| [Audio](images/settings-audio.webp)                 | Master, Music and Effects start at 100%, 35% and 70%. Mute leaves these levels intact. Mute in background starts checked on desktop. |
| [Language & Privacy](images/settings-language.webp) | Language and the two independent choices to send crash reports and gameplay logs. Both start unchecked.                              |
| [Input](images/settings-input.webp)                 | Expand a group to edit the keyboard and controller bindings for its actions. Reset at the end applies to bindings.                   |

### Choose a control by the decision

| Decision                  | Component    | Behavior                                                                                                                                                                |
| ------------------------- | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Do something              | Button       | The face lifts on hover or focus and sinks on contact. A disabled action stays readable and explains its unavailability without a hover.                                |
| Turn an option on or off  | Checkbox     | Use a 26-point square and a white check. The row toggles it once. The separate info button never toggles it.                                                            |
| Choose one named value    | Dropdown     | Use a 38-point field with a 7-point radius, the value on the left and a chevron on the right. Keep the field about 46% of the row.                                      |
| Adjust a continuous level | Slider       | Use a 7-point track, a 20-point thumb and a fixed-width percentage. Keep the readout steady as digits change.                                                           |
| Understand a setting      | Info button  | A circled i reveals one line of explanation under the row. Let the explanation wrap. A second activation closes it.                                                     |
| Reveal related rows       | Disclosure   | A chevron turns up when open. If a group closes around the focused item, return focus to the group heading.                                                             |
| Bind a command            | Binding cell | Wait for input from the selected device. Name any conflicting action in that context. Require a second press to take the binding. Cancel leaves the old binding intact. |

Use a 54-point minimum row height. Increase it for a wrapped label or enlarged
type. Keep the label in the left 50% and align the controls on the right. Keep a
narrow gap between the two columns. Use one dropdown for each of Quality Level,
FPS Limit, Resolution, Font Scale, Reduce Motion and Language. A repeated line
of segmented buttons makes the values compete with the labels.

![The Resolution dropdown opens within the Settings card. The field stays visible, with its current percentage checked in the list.](images/settings-dropdown.webp)

Align the popup with its field. Leave a 6-point gap and open below when it fits,
otherwise above. Keep it within the scrolling viewport. The nearest edge casts a
short shadow onto the covered rows. While open, the list owns input. An outside
press dismisses it without activating anything behind it.

**Full Screen** changes what Resolution means. Keep separate choices for the
full-screen render scale and the window size. Switching from 85% to a 1920 ×
1080 window and back restores 85%. Changing the field’s options must never send
focus to the top of the page.

Use the 5-point scrollbar thumb to show position and the fraction visible. Give
it a larger hit region. Fade the last few points of clipped content and show the
down chevron only while more content remains below. A click, a wheel, a drag and
directional focus all update the same scroll position.

## Input and focus

Keyboard and controller navigation are complete ways to play. Give every action
a stable identity, a readable name, a role, a current value where applicable and
a reachable target. A controller moves directly among those targets. Never ask
the player to steer a simulated pointer.

![The saved Resolution is 100%, marked by a check. A bright outline surrounds 85%, the value that Confirm would choose.](images/focus.webp)

**Focus answers “What will Confirm do?” Selection answers “What do I have
now?”** In the study, moving down once has put the ring on 85%. The field and
check still show 100%. Confirm moves the check to 85%, updates the field and
closes the list. Cancel keeps 100%. Either path restores focus to Resolution.
Both marks remain legible with bloom and particles disabled.

### Default actions

Read the current bindings from [the input map](../../data/client/input.json) and
the player’s overrides. The examples use Xbox positional names. When displaying
a binding, show the key or button the player actually uses.

| Intent                      | Keyboard                        | Controller                         | Pointer or touch                       |
| --------------------------- | ------------------------------- | ---------------------------------- | -------------------------------------- |
| Move focus                  | Arrow keys                      | D-pad or left stick                | Hover or touch the target.             |
| Activate                    | Return                          | South face button (A)              | Release on the same enabled target.    |
| Back out one level          | Escape                          | East face button (B)               | Dismiss the list or press ×.           |
| Change group                | Tab or Shift+Tab                | Right or left shoulder             | Scroll to the section.                 |
| Scroll the body             | Page Down or Page Up            | Right stick                        | Use the wheel, thumb or vertical drag. |
| Open Settings from the menu | Focus Settings and press Return | Menu or focus Settings and press A | Press Settings.                        |

- **One owner.** The most recent deliberate input controls the highlight.
  Keyboard or controller navigation draws one pale continuous ring with a violet
  halo. A centered light replaces the pointer glint. Ignore stick drift and a
  parked cursor. Actual pointer movement hides the ring. A touch lights its own
  contact. Remember the last valid focus for return.
- **Travel.** Up and Down visit the next enabled control in reading order. Left
  and Right reach the info button or the other binding cell in the row. Group
  jumps move between sections, including the header. Make Close and desktop Quit
  reachable. Keep Quit out of the ordinary downward path through the four
  actions. Reveal the whole focused row before it can disappear behind a fade.
- **Editing.** In a dropdown, Up and Down move the ring only. On a slider, Left
  and Right adjust by
  [five percentage points](../../client/crates/kit_ui/src/widgets/slider.rs) per
  step and a held input repeats. Up and Down leave the slider. On touch, lock to
  a horizontal drag only after it wins over vertical scrolling. An interrupted
  drag releases capture.
- **Scope.** A sheet owns navigation until dismissed. An open list or binding
  capture takes precedence over the sheet. Cancel unwinds one level per press.
  Returning to the menu restores the action that opened the page. If an action
  disappears, choose its nearest enabled neighbor.
- **Help.** The desktop exit icon shows “Quit Game” on hover or focus. Keep the
  tooltip out of the focus order. Give the button that same accessible name even
  while the tooltip is hidden. Essential information belongs in the row or its
  explanation.

### A complete path with no pointer

From Single Player, move down twice to Settings and confirm. Start on Auto Tap.
Jump to the next group to reach Quality Level, then move down through FPS Limit
and Full Screen to Resolution. Open the list and move down once. Cancel twice.
The first cancel discards the highlighted value. The second closes Settings and
restores focus to the Settings button on the main menu. The same path works with
arrows, Tab, Return and Escape or with the D-pad, right shoulder, A and B.

## Rendering in Vellum

Keep one logical layout for rendering, picking and focus. The
[flat layer](../vellum-3d.md#the-flat-layer) supplies identities, text bounds,
clipping and input. Project its rectangles to the menu plane for the depth,
lighting and shadow passes. Keep the screen-space press rectangle fixed through
a lift. Particle quads, bloom, reflections and drop shadows never receive a hit.

- The
  [Settings views](../../client/crates/app_screens/src/screens/settings/view)
  supply the decisions. Use shared [widgets](../../client/crates/kit_ui/src) for
  roles and control behavior. Reuse the
  [focus search](../../client/crates/kit_scene/src/focus_search.rs) and
  [binding model](../../client/crates/kit_scene/src/rebinds.rs) for every page.
- Author the light and particle response once per component state. Drive
  [effects](../vellum-3d-architecture.md#effects) from changes of state and the
  sampled pose. Feed the [renderer](../../client/crates/vellum_render/src) the
  same geometry, emission masks and light direction for both tiers.
- **Enhanced** uses real lights, depth shadows, material highlights and bloom.
  **Baseline** preserves contact shadows, a shader-drawn rim and a small number
  of drifting particles using small blended quads. Reduce particle density, blur
  resolution and reflection detail before sacrificing the outline or feedback.
  The player must see the same choice and reach it at the same point in either
  [graphics tier](../vellum-3d.md#the-baseline-tier).

## Review a menu

| Exercise                                                                                           | What to look for                                                                                                              |
| -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Leave it alone for ten seconds, then move the pointer slowly along a bevel.                        | Particles drift from the first frame. The reflection follows the pointer. The letters and hit area stay put.                  |
| Press, slide off, release, then press again before it settles.                                     | The shadow follows the face. The canceled press does nothing. The second press acts once.                                     |
| Navigate from the first action to Resolution using only the keyboard, then repeat on a controller. | The ring survives scrolling and group changes. Cancel dismisses the options first, then the sheet. Focus returns to Settings. |
| Open the last visible dropdown and rotate a phone with enlarged text.                              | The card stays 5∶7. All options remain reachable. No two controls compete for the same touch.                                 |
| Swap input devices with a list open, then disconnect the controller while pressing.                | Only one target has focus. A lost release never commits a value or leaves a stuck press.                                      |
| Compare both tiers with Reduce Motion on, then off.                                                | Static marks identify focus and selection in both. Motion resumes without a burst. Shadows stay on the same side.             |

Use a still for proportions, a timed sequence for light and depth, and a
complete input path for reachability. A beautiful first frame cannot show
whether a player can close the last dropdown and find their way back.
