---
name: arena-video
description: Find out exactly how MTG Arena presents something (a card's cast or trigger, a prompt, a choice, a targeting arrow, an animation's timing) from the gameplay recordings indexed in ~/arena, and compare it with Vellum's UI. Gives a searchable timeline of every spell, ability, prompt and button with timestamps, a screenshot per event, and filmstrips of any moment at any frame rate and crop. Use when matching Vellum to Arena, when asked how Arena shows or animates something, or before designing a prompt, chooser or animation Arena already has.
---

# Arena video reference

Arena is Vellum's reference for flow, motion, timing, table layout and wording
(AGENTS.md, UI). The recordings in `~/Movies/arena` are hours of real Arena
play, indexed into `~/arena` (`$VELLUM_ARENA`), and `just video` makes them
answer questions like "how does Arena let you attack a planeswalker?" for the
price of a few images.

On Linux the folders are at the same paths as on macOS. On Windows, `~` is
`%USERPROFILE%`: the recordings are in
`%USERPROFILE%\Movies\arena` and the indexes in `%USERPROFILE%\arena`. The
`~/arena/...` paths below work as written in Git Bash, and `just video` finds
both folders on every system.

In an Ignite cloud session there are no recordings in the container. Every
`just video` verb except `index` runs instead on a fleet machine that has the
recordings, and the stills, sheets and text files it prints are copied to the
same paths under `~/arena` here. A file that no command printed is not there: run
`just video fetch <id>/timeline.txt` (or `<id>/events.jsonl`, `<id>/shots/...`)
before you `grep` or open it.

You cannot watch video. You read a text index to find the second something
happens, then look at stills tiled into one image. Never step through a
recording frame by frame: find first, then film a few seconds.

## What is there

`just video list` shows each recording's id and whether it is indexed. An
indexed recording has a folder `~/arena/<id>/`:

- `timeline.txt`: one line per event, `time  kind  name | detail [buttons]`.
  Read it with `grep`, or whole (about 600 lines an hour).
- `events.jsonl`: the same with end times and each event's `shot`.
- `shots/`: one full frame per event, named by its time.
- `text.jsonl`: every line of text on screen, twice a second, with its position
  in 1920x1080 pixels. `just video find` searches it.
- `film/`: the filmstrips you make.

`~/arena/cards/` holds the card dumps and their sheets.

To index one, run `just video index <id>`; `just video index --new` indexes each
recording not yet indexed, in turn. It takes about four minutes an hour of video
and all the machine's cores, so index one recording at a time, and never as part
of a check. It costs no tokens. Indexing again only derives the events again
unless `--force` is given. Indexing reads text with Apple's Vision framework,
so it runs only on macOS. On Linux and Windows, `list`, `find`, `film` and
`card` work on the indexes already in `~/arena`.

## Starting from a card

To study one card, start from its dump, which is every appearance of it in every
recording as a page of text:

```
just video card "Teferi, Time Raveler" --sheet
```

It prints, and saves to `~/arena/cards/`, the card's type line, each distinct
ability text lettered once, then per recording a numbered line for every cast
and every ability: the time, how long it stayed on the stack, whose turn, the
buttons offered, the shot's path, and what followed within ten seconds (prompts,
other stack objects, life changes). After those come the stretches it was in
hand, shown (a hover preview, a browser, a reveal) or in a draft pack. `--sheet`
tiles the numbered events' shots, twelve to an image, so one image shows how the
card looks on the stack across games. Read the text, pick the instances worth
seeing by number, then film them (below).

`just video cards` shows which of Vellum's own cards the recordings cover and how
well, and `just video cards --top 40` the cards seen most across the corpus,
which is where the recordings have the most to teach.

The kinds of event:

| Kind      | What was on screen                                           |
| --------- | ------------------------------------------------------------ |
| `spell`   | A spell became the top of the stack; detail is its type line |
| `ability` | An ability did; detail is its rules text                     |
| `prompt`  | A heading or one-line prompt, with the buttons offered       |
| `turn`    | The "YOUR TURN" / "OPPONENT'S TURN" banner                   |
| `life`    | A life total changed                                         |
| `match`   | A new opponent                                               |
| `draft`   | The draft began                                              |

## The loop

1. **Say what you are looking for in Arena's words.** A card name, a prompt's
   wording ("Choose attackers."), a button ("Decline"), a type line
   ("Planeswalker"), or a phrase of rules text ("surveil").

2. **Find the moments.**

   ```
   grep -n -i "planeswalker\|choose attackers" ~/arena/<id>/timeline.txt
   just video find <id> "search your library"
   ```

   In PowerShell, use
   `Select-String -Pattern "planeswalker","choose attackers" $HOME\arena\<id>\timeline.txt`
   instead of `grep`.

   `find` prints the timeline's matches, then every span during which the text
   was anywhere on screen, which catches what never became an event (a hovered
   card, a button, a counter). Read the timeline lines around a hit: the turn
   banner before it says whose turn it is, and the events after it say what the
   action led to. Search every indexed recording before concluding Arena never
   shows something.

3. **Look once, wide.** Open the event's shot, or film the whole exchange slowly
   to see its beats:

   ```
   just video film <id> 33:28 --span 12 --fps 2 --cols 5 --width 640
   ```

   It prints the image's path and the time of every frame, row by row. Read the
   image, and note the half second where each thing changes.

4. **Look again, close.** Film just that change:

   ```
   just video film <id> 33:30.3 --span 1.5 --fps 6 --cols 3 --width 960
   just video film <id> 33:32.3 --span 0.5 --fps 30 --cols 5 --width 576 \
     --crop 660,90,1260,600
   ```

   Use 6 fps to see states, and the recording's own rate (30, sometimes 60) with
   a crop to see motion: how long a flight takes, where an arrow starts, what
   eases. `--crop x,y,w,h` is in the table's pixels: the recording's own, less
   the black bars a 16:10 recording puts around it. Keep a sheet to about 16
   frames, or its text stops being readable.

   To put numbers on a motion, measure it instead of counting frames:

   ```
   just video measure SswBO8aOOgc 20:29.15 --span 1 --crop 1250,200,670,880
   ```

   It tracks the moving card and prints when it starts (and its delay from
   `--since`, default the clip's start), how long it moves, its path as
   fractions of the table, and its peak size over its size at rest, with an
   overlay of what it tracked. `--cards 3` measures a deal and its stagger. A
   folder of Vellum frames named by their time in ms measures the same way
   (`--glob "*-yours.jpg"`). The first two and last two frames must show the
   card at rest. When the clip shows more movers than cards (a hand making room,
   a banner, a glow) it says so and draws what moved: crop closer or move the
   span, and where that fails, read the motion from a filmstrip.

5. **Compare with Vellum.** Use `just client spec <card> <moment> --film` for
   a card or `just client png <recording> --at <moment> --tree` for a still.
   Use `just client motion-film <verb> [case]` for a verb with Arena samples.
   Compare what is highlighted and when, the prompt and its buttons, the
   path of each object, and how long each beat lasts.

6. **Report.** Give Arena's behavior as a numbered sequence, each step with its
   timestamp, so anyone can film it again. Then the differences from Vellum. Then
   what the recording could not show.

## Reading what you see

- **Say only what the frames show.** Stills show a cursor's position, not its
  button: you cannot tell a drag from two clicks. A recording that ends early (a
  concession, a cut) does not show the confirmed state. Name each such gap
  rather than filling it from memory of Arena, and look for a second instance in
  another recording.
- **Timing comes from frame times, not impressions.** Count frames between the
  first and last frame of a motion at the recording's rate.
- **One instance is one instance.** Arena varies by card type, by seat and by
  how many objects are involved. Find two or three before calling something a
  rule, and say how many you saw.
- **The streamer is always the bottom seat.** What the opponent does is seen
  from across the table, which is the view Vellum owes the other player.

## What the index does not know

- Who controls a spell or ability. The turn banner and the buttons ("Opponent's
  Turn", "Resolve") usually settle it; the shot always does.
- Anything that never reaches the stack or a heading: land drops, combat damage,
  which creatures attacked. Find these through the text layer, the life events
  and the prompts around them, then look.
- The right spelling, always. Names come from reading the screen: expect the odd
  "Alll Attack", a life total misread while mana floats beside it, and a wrong
  detail on unusual frames such as Classes. Search with a loose pattern.
- Layouts other than Arena's desktop client. A recording of another shape is the
  16:9 table with bars, and every command cuts it to the table first.

## What to take from Arena

Take everything but the skin: what is asked, in what order, with which defaults
and ways to decline; what is highlighted and what that means; what moves, from
where to where, how it eases and how long it takes; where things sit on the
table; and the words, exactly. Vellum keeps its own skin (colors, type, icon
drawings and frames, and full cards that tap), and differs from Arena only where
`docs/ui-conventions.md` lists a numbered exception: check that list before
copying Arena and before "fixing" a difference from it. What the recordings
cannot show is built from the motions and prompt shapes Vellum already has and
listed there under "Not seen in Arena".

## Settling a convention

An entry of `data/ui-conventions.json` under "Not seen in Arena" is settled when
a recording shows what Arena does. Find the moment in at least two recordings
(three where they exist), one with the opponent acting. Then:

1. In `data/ui-conventions.json`, change the entry's `kind` to `settled`, rewrite
   `rule` to what Arena does, and add `arena: {does, evidence: [{recording, time}]}`
   with every recording and time you read.
2. Move the entry's key from `data/client/conventions/not-seen.json` to
   `data/client/conventions/settled.json` with a recording of Vellum's, `at` and
   `shows`.
3. A new verb, effect or mark also needs its entry in
   `data/client/motion-recordings.json`.
4. Run `just conventions` and commit the JSON and the page it writes. Never edit
   `docs/ui-conventions.md` by hand, and check with `just conventions --check`.

Where you are unsure what Arena does, find another instance rather than ask;
where the user's eye might be wanted, proceed on Arena; never file a ticket
asking him to look at it. Never commit a recording, a shot or a filmstrip: they
stay outside the tree.

## A worked example

"How do you choose between attacking a player and a planeswalker?"

1. `grep -i "planeswalker\|kaito\|choose attackers"` on `SswBO8aOOgc` shows an
   opposing Kaito arriving at 33:07 and the next "Choose attackers." at 33:30.5.
2. `film 33:28 --span 13.5 --fps 2` shows the beats: outlines, a prompt, an
   arrow to the top right, then the game ending.
3. `film 33:30.3 --span 1.5 --fps 6` and the next 1.5 s show the states:
   attackers that can attack get a cyan outline; "No Attacks" and "All Attack"
   appear; a clicked attacker turns gold, and only then do the opponent's life
   total and the planeswalker glow cyan; no arrow is drawn for the default, the
   player.
4. `film 33:32.3 --span 0.5 --fps 30 --crop 660,90,1260,600` shows the motion:
   one arrow with a tail from each selected attacker follows the cursor and
   lands on the planeswalker in about a quarter of a second.
5. Not shown: drag or click, and the confirmed attack, because the opponent
   conceded at 33:32.8. Another recording is needed for those.

## Extending the index

The tool is `tools/src/vellum_tools/video.py` (regions, event rules, commands),
`video_cards.py` (matching card names across recordings) and `video_measure.py`
(tracking a moving card), with the recognizer in `video_ocr.swift` and tests on
synthetic screens in `tools/tests/test_video.py`. A new kind of event is a `Box`
for where its text appears and a function from frames to events: check the
region against `text.jsonl` first, then run `just video index <id>` to derive
again in seconds. Never tune a region to one recording without checking another.
