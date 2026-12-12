# UI Conventions

MTG Arena is the reference for Vellum's flow, the order and timing of events,
table layout and wording (AGENTS.md, UI;
[Engine architecture](engine-architecture.md), K22). This page lists only what
Arena does not settle: where Vellum differs on purpose, what Arena has no
equivalent for, and what the recordings do not show.

The rulings were made on 2026-11-10 from an audit of 180 bug reports against the
recordings in `~/arena`. Each Arena finding cites the recording moments that
show it, as `<recording id> <time>`, for `just video film`.

This page is generated from `data/ui-conventions.json` (K28) by
`just conventions`: edit the data, not the page. The repo lane fails when the
page is stale.

## Vellum exceptions

Vellum does these and Arena does not. A bug report from the user adds, changes
or removes an entry; nothing else does.

01. **Phase icons.** Twelve icons, two rows of three on each side of the life
    total, filled where a stop is set, the same rows for both seats. On the
    phone they open under the phase icon, each player's twelve in two rows of
    six. The drawer names the current step. A finger resting on an icon shows
    its name in a tooltip until the finger lifts or drags away. Tapping outside
    the drawer closes it and consumes the tap (by-2o5, by-42v, by-sjp, by-cio).
    Arena shows one row above the action button.
02. **Full cards that tap.** A permanent is its whole card and turns when it
    taps. Each row stands its permanents apart with a gap, and a crowded row
    shrinks them, to no less than three fifths of their size, before it lays one
    over another. Arena shows a crop of the art, on cards small enough that a
    row of them stands apart with a gap even on a crowded board (IACoyoys7w8
    38:40 and 42:45).
03. **No question before a choice.** Never ask a yes or no whose answer the next
    screen could take: open the search, chooser or payment with a way to decline
    (by-kac). Arena asks "Search your library…?" first.
04. **Target arrows by relationship.** Red at something an opponent controls,
    green at your own. This is skin, listed so nobody removes it (by-pnm,
    by-sm5, by-vrv). Arena draws every target arrow cyan, whoever controls
    either end; its one red line is an opponent's declared attack, with a red
    chevron under the attacker (UrGalw_f35w 40:58, UrGalw_f35w 48:57,
    IEXcjBn3BXk 34:04, UrGalw_f35w 48:33.5).
05. **Lands and desktop creatures unstacked until seven.** Each land is separate
    until its controller has seven or more; then same-named lands stack. On a
    desktop, creatures follow the same rule in their own row: alike creatures
    stack only once their controller has seven or more creatures. A phone, with
    less room, stacks alike creatures from the second copy (by-p9e, by-goui).
    Arena piles same-named lands from the second copy, a tapped pile apart from
    an untapped one, and a pile of four shows "x4" (UrGalw_f35w 17:00,
    UrGalw_f35w 48:44, iRr-GeSF0lI 49:10).
06. **Linked exile under its host.** A card exiled "until this leaves the
    battlefield" sits tucked under the permanent that exiled it (by-8g5). Arena
    shows no link on the table.
07. **Own-target warning.** Confirm before a counter or removal spell targets
    the player's own spell or permanent (by-cp2y, by-jmx9).
08. **Cards put back in one screen.** Cards a player puts from their hand on top
    of their library (Brainstorm, Jace, the Mind Sculptor's 0) are chosen and
    ordered in one screen over the shaded table: the library face down at the
    left, the cards put on it fanned down its face with the top card lowest and
    in front, and the hand fanned beside it. A click moves a card between the
    hand and the library, and a drag puts it at a height on the library
    (by-rm60). Arena has the cards picked in the hand itself, "Put two cards
    into your library. (ordering will be done in next step)" with Submit, then
    orders them in an "Order Cards" screen between Bottom and Top (AhTcvQ-lQQQ
    4:52, IT6nwh6HtYk 10:35).
09. **AI thinking indicator.** While the AI opponent is deciding, an indicator
    shows beneath the opponent's life orb on desktop and phone. In Enhanced,
    gold and blue comets chase each other around a tilted ellipse. In Baseline,
    a bright arc runs around a faint ring once every 0.8 seconds. The indicator
    hides as soon as the opponent acts. It shows while the AI decides whether to
    keep its opening hand. It does not show during a combat step banner, while
    the player is deciding, or at a manual table. Arena has no AI opponent and
    shows only a disabled "Opponent's Turn" button.
10. **Combat glow without spikes.** From the beginning of combat to its end, the
    active player's turn glow on their life orb keeps its own outline: in
    Enhanced its rim brightens, and a band of light runs round it once every two
    seconds. It grows no spikes. Baseline draws no combat mark. Arena's avatar
    frame grows blade-like spikes along its arms while combat lasts
    (`Player_CombatFrame`, UrGalw_f35w 20:53.5).
11. **Choosing X.** On the desktop, the value of X is set in the action dock:
    the question "Select a value for X." over one row of -5, -, the button that
    answers, +, +5, over Cancel. Replicate and multikicker counts are set the
    same way. On the phone the row stands under the spell, as Arena puts it. The
    button reads "Pay" over "X = 1". No other value or cost is shown, and the
    permanents that would pay it are outlined as the value changes (BDR53).
    Arena writes the question across the middle of the table and puts the row
    under the spell on the stack, at the right edge, away from Cancel (Mind
    Twist, 0VsYGs88NXA 55:32.0) (0VsYGs88NXA 55:32.0, WQiYBv23buw 1:03:49.0,
    3sEoP_s4DQE 25:01.0, FHDdnadkX70 6:47.0, GMOLhMTuijg 10:08.5, Qrd11-wXZrk
    20:44.5, SN9QFe2kM4Y 22:49.0, 0VsYGs88NXA 20:39.0).
12. **Choose for me.** While you are deciding, the settings sheet offers Choose
    for me above Concede. It has the AI answer the open decision for you, so
    that a prompt you cannot finish never costs you the game. Arena has no way
    to hand a decision to the computer; Concede is the only way out of a prompt
    that cannot be finished.

## Settled as Arena

Arena's way stands where an earlier report asked for something else, so do not
restore the old behavior.

- **A batch exile.** Cards exiled together leave one at a time, about 0.3 s
  apart. A batch from a graveyard, from exile or from a library spreads its
  starts over at most 1.5 s, however many cards it holds (by-5pj). Delve's cards
  gather on the graveyard, then peel off its top one by one into a vortex.
  Doomsday's exile of the rest of a library and a graveyard is over in about
  half a second, after its "Order Cards" closes and before the life loss
  (5UHzpVvUkfI 26:06.7, 5UHzpVvUkfI 47:36.2, XQi0k3X_Zu0 6:00.0).
- **A card a look puts in the graveyard.** It appears on the graveyard at pile
  size once the chooser closes; it is not shown large first (by-2ma). A
  surveilled card lands on the graveyard as the overlay closes; kept cards close
  with the overlay (iRr-GeSF0lI 21:23.9, SN9QFe2kM4Y 13:10).
- **A card only you see.** Cards a player looks at without revealing them
  (Mishra's Bauble, Gitaxian Probe) appear in a dimmed overlay under "Seen
  Cards" with "Done" for the viewer only, pausing their playback until they
  press "Done". The opponent sees nothing. Mishra's Bauble opens a dimmed
  overlay headed "Seen Cards" with the card large in the center and "Done" below
  it. The opponent's Bauble shows the watcher nothing (2VW6ZzmS8U4 8:43,
  AhTcvQ-lQQQ 17:42).
- **A card picked face down.** While the other player still has to pick, a card
  a player has picked from their hand stays in their hand. The opponent sees no
  card separated from the hand and cannot tell which opposing card was picked
  early. Once both players have chosen, the chosen cards leave their hands for
  the battlefield together, and the opponent's card joins Revealed Cards once it
  lands. After submitting a card, the picker still sees it in their hand while
  the other player chooses. The opponent sees no card separated from the hand
  while making their own choice. Both chosen cards start entering together, and
  the opponent's card joins Revealed Cards (AhTcvQ-lQQQ 29:08.5, AhTcvQ-lQQQ
  29:10.6, AhTcvQ-lQQQ 29:11.4, FGsR_FGChOU 39:03.0, 3SEgIYXJgdQ 40:44.5).
- **A card returned from a graveyard to the battlefield.** The card flies face
  up from its graveyard directly to its controller's row and flashes at the
  landing. The flight takes about one sixth of a second from both seats. The
  next card in the graveyard is exposed as the creature departs (WQiYBv23buw
  36:03.42, SN9QFe2kM4Y 33:49.69, XYkigNjhINU 34:22.57).
- **A card the pick cannot take is blocked.** In a chooser, a card that cannot
  be picked, whether the prompt never allowed it or an earlier pick ruled it
  out, has no eligible mark and shows the blocked mark. Clicking it plays the
  refusal sound and changes nothing. Only the cards that can be picked have cyan
  outlines. Picking a creature removes the outlines of the other creatures, and
  they can no longer be picked (krskVfn2v5Q 23:46.5, krskVfn2v5Q 23:52.6).
- **A card you may cast from outside your hand.** While you may cast a card from
  your graveyard (flashback, escape, or a permanent that lets you) or from exile
  (Ragavan, Elite Spellbinder, adventures, or warp), it lies at the right end of
  your hand's fan, after the cards in your hand and with exile cards after
  graveyard cards. A card on an adventure wears an open-book badge in its
  top-left corner, and a warped card wears a warp badge; a warped card that
  cannot be cast until a later turn waits there without the playable outline.
  Rising pale violet wisps and a soft edge mark a graveyard card in Enhanced
  (breathing violet halo in Baseline); dark wisps mark an exiled card in
  Enhanced (breathing halo in Baseline). The cyan outline still shows whether
  you can play it now. The card flies into the fan when it gains permission (or
  directly from the library when exiled with permission) and flies back onto its
  pile when it loses permission. An exiled card that cannot be cast, such as an
  exiled land, stays in the exile pile. A card stays in the fan without the
  outline while its permission lasts but it cannot be played now, as a graveyard
  land does once the turn's land plays are used. A card the opponent may cast or
  play from their own graveyard, such as a land under Icetill Explorer, lies
  face up at the end of their hand row with the same violet wisps, and leaves
  from there when they play it. The opponent's castable exile cards stay on
  their pile. Hovering an exiled card shows "Entered Exile this turn." when it
  entered exile on the current turn, and "May Play Until End of Turn" when an
  until-end-of-turn permission applies. Hovering a playable exiled card in your
  hand fan shows the permission in a tooltip above the raised card. When Past in
  Flames or Emry grants permission from the graveyard, the cards fly into the
  right end of the hand fan wrapped in drifting violet smoke over the cyan
  playable outline. When Ragavan exiles a nonland card, it flies from the
  opponent's library directly to the right end of the hand row with dark wisps
  and the cyan outline; an exiled land stays in the opponent's exile pile;
  hovering a card exiled by the opponent's Ragavan shows "Entered Exile this
  turn." and "May Play Until End of Turn". After Expressive Iteration, Inti sits
  at the right of the hand with dark wisps before being cast. A warped Quantum
  Riddler waits at the right end of the hand row in purple wisps until a later
  turn, and Brazen Borrower waits there after Petty Theft resolves with a yellow
  open-book badge at its top-left until its creature half is cast. With Icetill
  Explorer, the graveyard's lands (Wasteland, Forest) join the right end of the
  hand fan in violet wisps with the cyan outline, Wasteland returns there as
  soon as it is sacrificed, and once the turn's land plays are used the lands
  stay at the end of the fan in wisps without the outline. The opponent's
  playable graveyard lands lie face up in violet wisps among the face-down cards
  of their hand at the top of the table, and a land they play from the graveyard
  leaves from there, turns face up large near the middle and drops into their
  land row (tovCPHl-gOM 9:07.75, MnhyzykajXw 31:30.0, MnhyzykajXw 31:44.0,
  qF4GF-vfc8Y 32:13.0, IHPV6yRaFlk 24:25.5, tovCPHl-gOM 15:02.5, IT6nwh6HtYk
  6:07.0, 3sEoP_s4DQE 35:47.5, IHPV6yRaFlk 28:03.8, mO8wiR8IHXU 25:12.5,
  Q-Hlet3WXig 13:15.7, T83EnnSBzLA 8:50.0, EyXrltZ1IBE 6:12, SN9QFe2kM4Y 42:50,
  SN9QFe2kM4Y 51:31.9).
- **A Class's level.** A Class shows which levels it has reached. On the table
  its numbered badges brighten from the first level through the current one, and
  its inspector names the current level. The level changes when the level
  ability resolves, before any triggered ability that gaining it puts on the
  stack. Stormchaser's Talent has a full-height Class face on the right of the
  battlefield. Reached rules sections are dark ink and later sections are gray.
  The inspection callout names the level. The flash on the stack accompanies
  mana payment, and the level changes as the ability resolves (TbrYIs2juCw
  1:00:36.5, 3sEoP_s4DQE 26:30.3, 3sEoP_s4DQE 26:33.7, 5UHzpVvUkfI 59:01.0).
- **A companion.** The opponent's revealed companion has a paw and its name at
  the top left, from opening hands onwards. Hover to see the card and its Public
  Information and Chosen Companion reminders. On the phone, tap the line to
  inspect the card. The companion line takes the place of the title below the
  opponent's name (3SEgIYXJgdQ 5:52.0, 6aai5sMxV1o 4:20.0, \_IBqPx0gcag 5:05.0).
- **A conditional alternative cost.** Where a conditional alternative cost is
  offered alongside the ordinary cast, the casting chooser shows the ordinary
  face without the alternative-cost paragraph. The alternate face keeps that
  paragraph, puts the alternative mana cost in the cost corner, and reads "Cast
  With" over "Alternate Cost". If the condition fails, the cast proceeds with
  the ordinary cost and the chooser has no alternative to offer. Only the player
  casting sees the chooser. Force of Negation has two copies in Choose One. The
  ordinary copy omits the exile paragraph and the alternate copy has {0}. On
  selecting the alternate copy, Arena asks "Exile a blue card." On the caster’s
  own turn Force of Negation goes straight to the stack and the caster pays
  mana. Across the table the viewer sees a spell on the stack, as also seen for
  Once Upon a Time and Snuff Out (9-iWvWANENU 38:06.0, EyXrltZ1IBE 14:06.5,
  9-iWvWANENU 16:56.5, xc8o0M3H124 41:41.0, ESfG6j5tDn8 5:30.0, 3sEoP_s4DQE
  18:40.5).
- **A copy on the stack.** A spell copy grows into place on the stack. Its edges
  have a blue haze while it is there. A player who can choose a new target can
  press Decline to keep the original target. A spell copy grows into place with
  a blue haze and bright motes at its edges. For a player's target, the prompt
  says "Target a player." with Decline and Submit 0. The top copy fades as it
  resolves, exposing the next one (3SEgIYXJgdQ 44:51.5, G-0349Izc0U 10:59.5,
  tovCPHl-gOM 15:54.0).
- **A cost to enter.** A permanent spell that enters only if its controller pays
  asks as it resolves: "(Mox Diamond) Discard a land card?" over the hand, with
  Decline and Submit 0, the lands outlined. Declining, or having no land to
  discard, puts the card into the graveyard without it entering. Mox Diamond is
  held at the right, then the heading "(Mox Diamond) Discard a land card?" shows
  with Decline over Submit 0 and the hand's lands outlined; a picked land turns
  the button to Submit 1. The Mox then enters, and the land goes to the
  graveyard. The declined case was not filmed (bJQDi6NIrZA 23:29.0, bJQDi6NIrZA
  57:20.5).
- **A countered spell.** It leaves before the spell that countered it (by-kxyq).
  The countered spell crumbles in place under the counterspell, which stays
  until the debris is gone and then fades, 0.5 to 0.9 s later. A spell that is
  exiled by the counter disappears into a vortex, followed by a flash at exile
  before the counterspell leaves (I3Te0m1bBFw 39:50.0, IEXcjBn3BXk 51:35.0,
  9-iWvWANENU 46:32.85, 9-iWvWANENU 46:33.97).
- **A creature that enters attacking.** A creature put onto the battlefield
  attacking what another creature attacked, as ninjutsu puts it, asks nothing:
  the returned attacker vanishes to its owner's hand, the creature flies from
  the hand and lands tapped at the end of its controller's creature row, and an
  attack line to a planeswalker moves from the returned creature to it. The
  opponent sees the card held up in Revealed Cards while its ability waits.
  After the cost's pick, a white puff takes the returned attacker to hand, then
  Kaito lands tapped at the right end of the creature row with the attack
  chevron and no question. On the opponent's side the card shows in Revealed
  Cards at the top left while the ability resolves (0VsYGs88NXA 27:58.0,
  0VsYGs88NXA 28:01.0, SswBO8aOOgc 33:09.3).
- **A finished ability.** It is removed at once, with no fade (by-c8b).
- **A land that is a creature.** A land that becomes a creature, such as an
  activated Mutavault, slides from the lands row into the creatures' row when
  the effect starts, with its power and toughness in its lower-right corner and
  no other mark. It taps for mana from there. When the effect ends, as the turn
  ends, it slides back to the lands row and piles with its twins again under
  exception 5. The land leaves its land row as its ability resolves and stands
  in the creature row beside the other creatures, showing its power and
  toughness at the lower right; it attacks from there. As the turn ends it is
  back in the land row, before the next turn's banner. The opponent's lands do
  the same at the top of the table (0VsYGs88NXA 41:22.0, GMOLhMTuijg 16:01.0,
  GMOLhMTuijg 16:06.0).
- **A library search that may find one card.** A library browser that can find
  one card or none is headed "Choose Up To One". The instruction under it says
  "({source}) Search for {what}." when it can name both the source and the kind
  of card. Decline takes none, and Submit takes the selection. The library's
  cards lie in one fan of full-size cards. A fan with more cards than fit
  scrolls sideways, and the cards scrolled past either end stack at that end,
  each showing an edge, instead of being cut off; a stacked card is pressed once
  it is scrolled out of the stack. On the desktop a slider lies under a fan that
  scrolls: a thin line centred under the fan, about four tenths of its width,
  with a pill on it that shows two arrows and stands as far along the line as
  the fan is scrolled. Dragging the pill, or pressing the line, scrolls the fan,
  and scrolling the fan any other way moves the pill. A phone draws no slider,
  since it has no room for one between the fan and the prompt's question, and a
  finger drags the fan itself. Only the searching player sees the browser.
  Players pay life and sacrifice Prismatic Vista, Flooded Strand, Misty
  Rainforest or Verdant Catacombs before the browser opens. The acting player's
  browser highlights eligible lands, including Volcanic Island for Misty
  Rainforest. The opposing player sees the life change, the sacrifice and the
  land that enters. A Demonic Tutor search holds up the whole library in one fan
  of full-size cards, turned more toward its ends, with a slider under it; the
  cards past either end of the fan lie stacked at that end, three edges showing,
  and the stack at the right lies under its top card (0VsYGs88NXA 26:50.0,
  3SEgIYXJgdQ 30:05.0, AhTcvQ-lQQQ 12:31.5, 2VW6ZzmS8U4 9:38.5, 3SEgIYXJgdQ
  21:20.5, s8bAMcK1U9c 6:48.0, 9-iWvWANENU 6:41.0, 9-iWvWANENU 5:50.0,
  3sEoP_s4DQE 43:46.5, jD7VqaT8VC8 57:03.5).
- **A library while its owner scries.** In the Enhanced tier, while a scry or
  surveil prompt holds a library's cards up, a glow lies over that library's
  pile: an eye-shaped symbol breathing over the top card, pale blue ghost-line
  wisps rising from it, and a polar wave that leaves the card's outline every
  half second or so. When the prompt closes, a flash, a shock ring with spokes
  and thrown motes burst from the pile for 0.65 s. The Baseline tier draws one
  pale halo while the prompt is up and no burst. Surveil and explore have no
  symbol or flash of their own yet: every prompt that holds cards from a library
  in boxes shows the scry glow. Arena shows a symbol, blue wisps and a polar
  wave over the library while a scry or surveil prompt is up, and ends it in a
  burst (`Bucket_Card.MultistepEffects_FX` Start and End, `Ability_SubCategory`
  15 for scry, 11 for surveil, 8 for explore) (UrGalw_f35w 24:33.5, UrGalw_f35w
  43:24.5).
- **A line from an ability to its source.** It is always shown while the ability
  is on the stack, thin and faint as Arena draws it, and hidden during a prompt.
  A heavy arrow is not that line (by-wkr, by-afh, by-110h).
- **A mulligan's hand.** The opening's own hand drops out of the screen's foot
  in about 0.17 s as soon as the player takes the mulligan, fading as it goes,
  and the title and coin stay where they are. About 0.1 s after it has gone, the
  new hand rises from the screen's foot into the opening's fan in about 0.27 s,
  and Keep and Mulligan come back with it. The opponent's mulligan shows only in
  the line under the opening's title, and their cards on the dimmed table go and
  come back in place. The fan collapses to the screen's foot and is gone 0.1 to
  0.2 s after the click; the dimmed opening stays empty for 0.03 to 0.2 s; the
  new hand rises from the foot's middle as a pile and spreads into the fan in
  0.1 to 0.25 s, and the buttons return about 0.5 s after the click. The
  opponent's mulligan is only the line under the title, "Your opponent has taken
  1 mulligan" and "Your opponent is choosing whether to keep 6 cards or to
  mulligan." (kQSea5k5YQs 27:40.6, f3lG55afpgI 9:32.6, 0VsYGs88NXA 54:16.15,
  kQSea5k5YQs 20:13.0).
- **A mythic rare spell on the stack.** In the Enhanced tier, a mythic rare
  spell is ringed in a looping aura in its colors from the moment it starts its
  flight to the stack until it leaves: a soft glow hugging the card's edge that
  drifts upward in wisps, faint slow rays, a thin shockwave that leaves the edge
  every few seconds with its red and blue split apart, sparks and dust motes
  rising past the edges, and a four-point star flare that travels round the
  outline. The card's face stays clear. As the spell resolves or is countered,
  the outline flares and a card-shaped shockwave, a ring of rays, a star flare
  and thrown sparks burst from it for up to 0.55 s, riding on the card as it
  goes. The color follows the effects palette
  (`data/client/effects/palette.json`): violet for black, blue, white, red,
  green, gold for more than one color and pale silver for colorless. The
  Baseline tier rings the card in two breathing halos in its colors instead, and
  draws no burst. Abilities of mythic rare permanents get no aura yet. Arena
  outlines a mythic rare spell on the stack in a looping colored aura with rays,
  a chromatic shockwave, sparks and dust motes
  (`VFX_Stack_Mythic_Tier2_loop_LUT`, chosen by rarity alone as the card moves
  to the stack), and bursts it as the card moves off the stack
  (`VFX_Stack_Mythic_Tier2_outro_LUT`). Sheoldred, the Apocalypse glows violet;
  Ugin, Eye of the Storms, which is colorless, is wrapped in pale smoke
  (9-iWvWANENU 28:46.0, 0VsYGs88NXA 1:11:36).
- **A permanent that is not yet a creature.** A permanent counting down its
  impending cost is dimmed in the noncreature row beside the lands. Its round
  badge shows its time counters. Its creature stats and place in the creatures'
  row appear on the counter step that makes it a creature. The smaller, dark
  permanent with an impending counter stands to the right of the lands, away
  from the creatures, from both seats. Its stats appear as the last counter
  comes off, and it slides into the creatures' row (6aai5sMxV1o 5:10.5,
  EyXrltZ1IBE 3:10.0, G-0349Izc0U 5:16.1).
- **A permanent that skips its next untap.** A permanent that will not untap
  during its controller's next untap step, because an effect said so or because
  it was exerted, wears a chain badge in its top corner, beside the lock when it
  has one. The badge is the corner badge the lock and the monstrous claw marks
  use. It leaves when the untap step passes over the permanent. An exerted
  Glorybringer is tapped with a blue chain wrapped across the middle of the
  card. The chain stays while the card is tapped, and the card is upright
  without it after the untap step. Vellum draws a chain icon in the corner badge
  row instead of a chain across the card, to keep card faces readable and to
  reuse the badge code (3sEoP_s4DQE 26:27.0, 3sEoP_s4DQE 26:31.0, 3sEoP_s4DQE
  27:30.0).
- **A planeswalker that becomes a creature.** While a planeswalker is also a
  creature, as Kaito, Bane of Nightmares is on his controller's turn, it stands
  in the creatures' row with its power and toughness on its plaque and its
  loyalty in the first disc down its right edge, below the name bar. When it
  stops being a creature it slides to the other permanents' row as the turn
  changes, and back again on its controller's next turn. Kaito, Bane of
  Nightmares as a 3/4 Ninja sits among the creatures with "3/4" at the lower
  right and his black loyalty shield at the upper right edge below the name bar,
  for the player and for the opponent. On the opponent's turn he moves to the
  planeswalker spot at the table's right, showing only his loyalty, as the turn
  banner plays (0VsYGs88NXA 31:16.0, 9-iWvWANENU 13:52.0, 0VsYGs88NXA 57:07.0).
- **A player losing the game.** When a game ends with a loser, from both seats,
  the table is left in view for the game-ending dwell before the result covers
  it. The defeat burst plays over the loser's orb at the dwell's start
  (blue-white after a draw from an empty library), and from 0.25 s into the
  dwell the loser's orb and life total go dark over 0.5 s and stay dark, as the
  ended game stays on the table when its result is put aside. The darkened orb
  wears no turn or decision glow. The spell or ability that ended the game stays
  on the stack through the dwell and leaves only as the result appears. Baseline
  draws the burst from flat layers and darkens the orb the same way. Vellum's
  dwell lasts 1.6 s where Arena's lasts about 3 s. Red beams converge on the
  loser's avatar, which bursts with a red flash and throws debris over about
  half a second; the avatar and its life total are dark from then on. The spell
  or triggered ability that ended the game stays on the stack until the result
  display begins about 3 s after the burst (XQi0k3X_Zu0 15:08.75, XQi0k3X_Zu0
  15:12.25, UrGalw_f35w 38:04.0, UrGalw_f35w 38:06.5).
- **A player's counters.** A player's counters stand to the right of their life
  total. Energy has a lightning symbol and a count. Each other kind uses the
  same badge with an abbreviated name. The phone puts the counters beside the
  life total in its resource area. Inspecting the life orb names the counters.
  Both seats show the same dark lightning badge to the right of the life orb,
  with the count at the lower right. The count changes as an energy streak
  reaches its destination (2VW6ZzmS8U4 28:51.0, bJQDi6NIrZA 20:47.0, g_Oit-lEcs4
  12:29.5).
- **A private look that may reveal a card.** A look at the top cards of your own
  library that may reveal one card a filter describes and put it into your hand,
  as Narset, Parter of Veils' −2 does, opens "Choose One" over "Reveal {what}?",
  with the cards fanned over the shaded table, the ones the filter accepts
  outlined, "Submit 0" and "Decline" below and View Battlefield at the upper
  right. Inspecting one of the cards shows "Private Information" under it, over
  "Only you can see this card. It's hidden to your opponent." The rest go to the
  bottom with no question. Narset's −2 opens Choose One over Reveal a
  noncreature, nonland card? with the eligible cards outlined in cyan, Submit 0
  and Decline. Hovering a card enlarges it and shows Private Information, Only
  you can see this card. It's hidden to your opponent., beside it (yvNZVakbnrQ
  26:06.0, yvNZVakbnrQ 34:29.0, yvNZVakbnrQ 34:30.5).
- **A protected player.** Protection from everything puts a gold shield around
  the protected player's life orb. Enhanced flashes as the shield appears, then
  light moves along its rim. Baseline draws a still outline. The frame clears
  when the protection ends. Inspecting the life total shows "Protection from
  Everything". The desktop tip also shows the ability's reminder text. The
  protected player gets no eligible mark when a spell or ability asks for a
  target. A translucent gold shield flashes into place around either avatar as
  the trigger resolves and stays until their next turn. The shield clears in one
  frame. A tooltip on the card names the ability "Protection from Everything"
  (xc8o0M3H124 10:24.78, 9-iWvWANENU 27:31.02, Q-Hlet3WXig 5:50.01, uzg_P976qhc
  42:16.42, uzg_P976qhc 42:19.5).
- **A reduced cost.** A card in its owner's hand shows in its cost corner what
  casting it would cost now, after reductions such as affinity for artifacts,
  and the cost falls as the count rises. The card stays its scan: the current
  cost is drawn on larger mana symbols over the printed cost corner, never as a
  redrawn card. Paying for it asks for that cost. Thought Monitor in hand beside
  artifacts shows {1}{U} in its corner instead of {6}{U}. Casting it with more
  artifacts asks "Pay {U}." With It That Heralds the End on the battlefield,
  Devourer of Destiny in hand shows {4}{C}{C} instead of {5}{C}{C} (hLEgbzXzmhM
  8:05.0, hLEgbzXzmhM 8:09.5, hLEgbzXzmhM 39:45.5, FHDdnadkX70 8:22.0).
- **A Saga's chapters.** A Saga shows its chapters down the left edge and its
  lore count on the right. The current chapter stands out. Each chapter ability
  shows its numeral at the foot of its stack card. The battlefield card
  emphasizes the rules text for its current chapter. The stack ability shows a
  Roman numeral centered at its foot. Fable's chapter II asks "Discard up to two
  cards?" with "Decline" and "Submit 0". Urza's Saga stands among its
  controller's lands and taps like one; hovering it shows the card with "2 Lore
  Counters" beside it. When an opponent's chapter III triggers, the watching
  player sees its stack card with the numeral III at its foot and then the card
  it found arrive (GMOLhMTuijg 6:15.0, GMOLhMTuijg 6:26.0, IT6nwh6HtYk 16:49.0,
  IT6nwh6HtYk 17:39.2, FHDdnadkX70 39:38.0, SswBO8aOOgc 51:32.5, gIhJjyoJ0_M
  28:12.0, mO8wiR8IHXU 38:48.5).
- **A search of three zones that exiles.** A search of a player's graveyard,
  hand and library whose cards are exiled, as Surgical Extraction's, opens one
  browser headed "Exile": every card it can find, from all the zones searched,
  lies in one fan sorted by name, with no zone tabs. "Done" answers with the
  cards picked, any number, none included. The other player sees only the cards
  that leave for exile. Surgical Extraction, cast at instant speed on the
  opponent's turn, opens a browser headed "Exile" over the shaded table about 13
  s after the cast, once the spell resolves. About nine cards fan in the middle
  with a slider under them, and one "Done" button sits under the fan. There are
  no tabs. The recordings hold only this one instance, so how the zones are told
  apart and whether the fan holds only the cards that can be chosen is not seen
  (tovCPHl-gOM 40:24.0, tovCPHl-gOM 40:28.0).
- **A shuffle.** When a library is shuffled, a dark swirling puff of dust rises
  over the library pile for about 0.7 s. A dark smoky dust puff with pale specks
  expands over the library pile for about 0.7 s (XQi0k3X_Zu0 17:14.0,
  3SEgIYXJgdQ 15:34.0, TbrYIs2juCw 1:01:49.0).
- **A target in either graveyard.** Each graveyard tab shows the cards in its
  pile and marks the eligible targets. Picks stay selected when the other tab is
  shown. On portrait phones, the tabs sit below the fan, beside the stack.
  Choose One opens on Opponent Graveyard over the shaded table. The two tabs sit
  to the left of the fan, with the open tab filled. Every card of that graveyard
  can be read and legal targets have an outline. A click on the one target
  closes the chooser and an arrow connects the stack entry to its graveyard
  (WQiYBv23buw 35:54.3, WQiYBv23buw 35:55.5, 2VW6ZzmS8U4 6:13.7).
- **A target with ward.** Choosing an opponent's permanent with ward as the
  target of the player's spell or ability asks first, as the own-target warning
  does: "Are You Sure?" over "This target has Ward. Your spell will be countered
  unless you pay the Ward cost.", answered Yes or No. No takes the pick back and
  the target prompt returns; Yes aims the spell at it. The question waits for
  the answer, with no timer. On the phone, its two lines stand in the pill clear
  of the cards. Sink into Stupor's target prompt is replaced by "Are You Sure?"
  with the ward sentence under it and Yes and No, as Ulamog, the Defiler is
  clicked. No brings back "Target a spell or nonland permanent an opponent
  controls."; the second time, Yes puts the spell on the stack and the ward
  trigger follows (kQSea5k5YQs 9:41.5, kQSea5k5YQs 9:52.0).
- **A Vehicle.** A Vehicle on the battlefield uses the noncreature row while it
  is not a creature. The battlefield power and toughness plaque appears as it
  joins the creature row and disappears as it returns. An attack chevron
  indicates a declared attack. When crew resolves a brief flash and ring travel
  with the Vehicle. The Copter starts with no plaque, then moves beside the
  creature that paid for crew and shows 3/3. The red chevron first appears when
  the Vehicle attacks (UrGalw_f35w 57:13.5, UrGalw_f35w 57:14.5, 5UHzpVvUkfI
  17:53.0).
- **A ward trigger and its payment.** The ward trigger goes on the stack over
  the spell it threatens as the source's ability card, its text the ward line
  ("Ward—Pay 2 life.", "Ward {4}"), with no arrow or link between the trigger
  and the spell. The targeting player is asked to pay as it resolves: mana as a
  counterspell's tax ("Pay {4}." with Auto Pay and Decline), life as "Pay 2
  life?" with Pay 2 Life and Decline, a discard as "Discard a card?", and a
  sacrifice as "Sacrifice two permanents?" over the battlefield with the
  permanents that qualify outlined, Decline over Submit 0. The ward's controller
  watches the trigger on the stack while the other player decides, and sees
  their life drop when they pay. Ulamog's "Ward—Sacrifice two permanents." sits
  over Sink into Stupor, then "Sacrifice two permanents?" outlines the caster's
  permanents with Decline and Submit 0, Submit 1 once one is picked. Hexing
  Squelcher's "Ward—Pay 2 life." sits over Galvanic Discharge for two to three
  seconds from the ward controller's seat, and the opponent's life drops from 18
  to 16 when they pay (kQSea5k5YQs 9:53.5, kQSea5k5YQs 9:56.0, FGsR_FGChOU
  28:46.5, wF9V0THz2Ms 23:40.5).
- **Additional costs.** A chooser that lowers the mana to pay (Delve) opens
  before mana taps, over every card of the graveyard, titled "Delve" with "Each
  card you exile from your graveyard pays for {1}" under it, and with "Submit"
  and "Cancel"; a sacrifice cost is chosen after the lands tap, as "Sacrifice a
  land." over Cancel and Submit 0 (Crop Rotation) (by-jqd). Treasure Cruise's
  Delve chooser opens before any land taps and lays out the whole graveyard face
  up under its "Delve" title and subtitle, with a dim "Submit 0" and "Cancel";
  Natural Order's lands send their mana, then "Sacrifice a green creature."
  opens. Uro sends mana before the five-card escape chooser; Psychic Frog puts
  its ability on the stack before its three-card graveyard chooser (5UHzpVvUkfI
  47:31.0, RwKoGGUmw2k 39:26.0, RwKoGGUmw2k 1:07:02.25, T83EnnSBzLA 8:57.7,
  9-iWvWANENU 34:25.7, s8bAMcK1U9c 7:32.0, y1U1ASq94mY 17:45.0).
- **An ability with a reduced activation cost.** The ways chooser shows the land
  face and the Channel ability as separate choices, with Channel above the
  ability. The ability text shows its current activation cost. The other player
  sees the ability on the stack. Boseiju, Who Endures opens Choose One with the
  land face at left and an ability with the label Channel above it at right. The
  mana symbols are in the first line of the ability text. The other player sees
  the ability on the stack and its target (RwKoGGUmw2k 36:22.5, yvNZVakbnrQ
  28:16.5, xc8o0M3H124 32:44.5).
- **An ability word's progress.** Inspecting a permanent shows its ability word,
  when it has one, with the current count and the threshold. A count of distinct
  card types also lists the types, using the graveyard the ability refers to.
  The card preview shows Delirium 0/4 for an empty graveyard, Delirium 1/4
  beside one card type, and Delirium 4/4 beside four types. No recording shows a
  count for Metalcraft: the text read from the Mox Opal and Galvanic Blast games
  has only the rules text (3SEgIYXJgdQ 36:25.5, AhTcvQ-lQQQ 2:18.5, y1U1ASq94mY
  24:41.0).
- **An adventure on the stack.** A spell cast as an adventure shows the card's
  full frame on the stack with its adventure box highlighted, its permanent half
  dimmed, and an open-book badge in its top-left corner. When Petty Theft is
  cast onto the stack, Arena shows the full Brazen Borrower card with the Petty
  Theft adventure box on the left and a glowing yellow open-book badge at the
  card's top-left corner (3sEoP_s4DQE 57:37.5, SN9QFe2kM4Y 42:47).
- **An arrow to the pointer.** While a target is chosen, an arrow runs from the
  spell or ability that asks to the mouse, thin and pale. On something that may
  be chosen it becomes the arrow the choice will draw, in that arrow's color and
  along its way, and the click draws the stage's own. It follows the pointer
  itself, with no lag: only the swing onto a target takes time. Nothing is drawn
  over a target already chosen, and a touch pulls none (by-w8gv.21.67). As the
  prompt opens, a cyan arrow runs from the ability that asks to the creature or
  avatar under the cursor (or briefly from the opponent's avatar to the cursor
  when the prompt first appears), "Submit 0" is shown with zero targets
  selected, and what may be chosen is outlined (IEXcjBn3BXk 23:13.17,
  6aai5sMxV1o 32:38.9, 6aai5sMxV1o 3:14.3, 0VsYGs88NXA 25:59.7, G-0349Izc0U
  7:24.2, G-0349Izc0U 13:51.7).
- **An earthbent land.** Earthbend asks "Target a land you control." The land
  then slides into the creatures' row like any land that becomes a creature,
  with its power and toughness at the lower right, its +1/+1 counters down the
  right edge, and a stone-peaks badge in its top-left corner while earthbend's
  return waits for it. When it dies or is exiled, the return goes on the stack
  drawn over the land's picture, reading "When this dies or is exiled, return it
  to the battlefield tapped under your control." ("Opponent's control" for the
  other seat), and a prompt that targets it calls it the land's ability.
  Vellum's plate keeps the land's printed name where Arena titles the plate
  "Earthbend", and Vellum shows no haste icon, as its cards print their
  keywords. The target prompt reads "Target a land you control." with Submit 0.
  The earthbent Windswept Heath stands in the creature row with a blue +1/+1
  counter disc, a 1/1 plaque, and a haste icon beside an amber earthbend badge
  at the lower left. Sacrificed, it bursts in light and a stack plate titled
  "Earthbend" with the land's art and the words "When this dies or is exiled,
  return it to the battlefield tapped under <player>'s control." goes above the
  land's own ability (IACoyoys7w8 6:43.5, IACoyoys7w8 6:55.0, IEXcjBn3BXk
  57:06.0, IEXcjBn3BXk 57:07.5).
- **An opponent's spell returned to hand.** It breaks up in place on the stack
  over 0.5 to 1 s; it does not fly or flip toward their hand (by-e0l). Seen for
  Remand on the opponent's spells (3sEoP_s4DQE 45:32.0, 3sEoP_s4DQE 56:19.5,
  TbrYIs2juCw 36:04.5).
- **An optional sacrifice or discard.** An effect that says the player may
  sacrifice a permanent or discard a card asks once, as a pick that can be
  declined: "Sacrifice a creature?" over the battlefield with the creatures that
  qualify outlined, or "Discard a card?" over the hand, with Decline over Submit
  0\. A picked card turns the button to Submit 1. With nothing that qualifies,
  the question is not asked. Grist's −2 resolves and "Sacrifice a creature?"
  shows above the table, the one creature its controller has outlined, with
  Decline over Submit 0. Formidable Speaker's enters trigger asks "Discard a
  card?" over the hand with Decline and Submit 1 once a card is picked
  (XYkigNjhINU 33:11.0, IEXcjBn3BXk 45:46.0).
- **Attacking a planeswalker.** No prompt: an attacker defaults to the player,
  and the player pulls an arrow to the planeswalker (by-p00u). Attackers that
  can attack get a cyan outline; a clicked attacker turns gold, the opponent's
  life total and the planeswalker glow, and an arrow follows the cursor to the
  planeswalker (SswBO8aOOgc 33:30.5).
- **Button order.** It follows Arena prompt by prompt; there is no blanket
  "default on the right" (by-ceo3).
- **Cards discarded at random.** Cards discarded at random fly in the order they
  were picked, about 0.3 s apart. A card that leaves face down turns face up on
  its way to the graveyard. The opponent's cards leave their hand in succession
  and land face up on their graveyard. The spell stays on the stack until the
  hand finishes discarding. An opponent's spell made the viewer discard one card
  straight from their own hand (WQiYBv23buw 1:03:55.3, UrGalw_f35w 1:13:56.9).
- **Cards put on the bottom after a mulligan.** A card clicked in the hand
  glides down into its slot under the hand in a quarter of a second, slowing as
  it arrives, and the cards left in the hand close up in about a sixth of a
  second. A card clicked in its slot glides back up to its place in the hand the
  same way. Nothing jumps from one place to the other (by-uo1r). Arena's card is
  dragged to a Library box at the left of the hand, then settles into the
  library in about 0.2 s, slowing as it arrives, and slips behind its top card;
  the hand closes up as the card leaves it. Vellum keeps its slots under the
  hand, where a card clicked again comes back (2VW6ZzmS8U4 8:05.4, AhTcvQ-lQQQ
  14:16.3, 6aai5sMxV1o 11:38.5).
- **Cards the opponent looks at.** They come off the top of their library face
  down at library size and lie beside it; a top-bound card slides back onto the
  library and a bottom-bound one slides away from it, to either side. A
  surveilled card sent to the graveyard moves there face up, and a card kept on
  top stays face down. A pill above their avatar gives a scry's result for about
  3 s; their surveil shows no result pill (by-pv6p, by-yfb2, by-nva). The
  opponent’s surveil leaves the table and the resolving trigger visible. A card
  kept in the library stays face down. A card sent to the graveyard turns face
  up as it moves there. After their surveil nothing appears above their avatar,
  while their scry shows “Scry: 0 top, 1 bottom” there (IHPV6yRaFlk 52:55–52:58)
  (9-iWvWANENU 44:27.5, 6aai5sMxV1o 33:00.5, IHPV6yRaFlk 52:54.6, IHPV6yRaFlk
  53:31.2, qF4GF-vfc8Y 52:59.9, IEXcjBn3BXk 33:32.3, 9-iWvWANENU 14:01.3,
  6aai5sMxV1o 25:04.8, y1U1ASq94mY 24:39.0).
- **Choosing a colour of mana.** Mana symbols form a wheel in white, blue,
  black, red and green order, clockwise from the top. Unavailable colors are
  dimmed. A press takes the color immediately. When a resolving effect asks for
  several colors, the slots above the wheel show the picks made so far and the
  picks left. A colorless option, when offered, sits in the hub. The player
  adding mana sees five wedges over the table, with no title or submit button.
  Chromatic Star's wheel appears over the source and Manamorphose's under the
  stack. The two slots above Manamorphose's wheel fill one at a time as the
  player chooses (tovCPHl-gOM 44:03.17, IHPV6yRaFlk 23:04.40, 2VW6ZzmS8U4
  6:17.03).
- **Choosing a replicate count.** Choose options. appears across the table. The
  stepper starts at Replicate 0 and updates the amount on the confirm button.
  The outer steps change the amount by five where available. Cancel remains a
  separate action. After payment, the trigger shows the keyword and cost on its
  ability card for both players. Lose Focus shows the replicate stepper below
  the spell and Cancel in the action dock. Its trigger is a separate ability
  card reading Replicate {U} (yvNZVakbnrQ 54:31.5, sMpAJ0HKDdg 30:21.0,
  yvNZVakbnrQ 46:04.5).
- **Choosing an energy payment.** Choose amount of {E} to pay. appears across
  the table. The stepper has single steps and starts at Pay 0. Its buttons have
  at least 40-point targets on phones. The confirm button shows the selected
  amount. The other player sees the spell and energy feedback. Wrath of the
  Skies asks for an energy payment under the spell as it resolves. Energy gained
  from the spell reaches the badge before the payment. The paid energy streak
  returns toward the spell before the affected permanents leave together. From
  the other seat, the spell resolves with the energy badge visible (Ho50lkx10Zc
  14:48.0, Ho50lkx10Zc 40:49.5, vh8OpGnYC1U 22:21.5).
- **Choosing cards from two zones.** A search of a library and a graveyard
  together opens one browser headed "Choose Cards" over "Click a zone name on
  the left to view that zone. Choose a card by clicking it.", with a tab for
  each zone at its left ("Your Library", then "Your Graveyard"). The library's
  tab opens shown, and the shown zone's cards lie in one fan sorted by name,
  which scrolls sideways where it cannot show every card with room to press it,
  with the cards scrolled past either end stacked at that end and, on the
  desktop, the slider a library search's fan has under it. Cards picked stay
  picked when the other tab is shown. "Done" carries no count and answers once
  as many cards as the effect takes are picked. The spell stays on the stack at
  the right. On portrait phones the tabs sit below the fan, as the graveyard
  target chooser's do. Doomsday's search opens "Choose Cards" about 1 s after
  the spell reaches the stack, over the shaded table with "View Battlefield" at
  the upper right. The "Your Library" and "Your Graveyard" tabs sit at the left
  with the open one filled, the zone's cards fan in the middle sorted by name
  with a slider under them, every card glows as selectable, and a chosen card
  gets a gold outline. One "Done" button under the fan shows no count. The
  spell's card stays at the right edge (XQi0k3X_Zu0 4:39.0, XQi0k3X_Zu0 4:41.0,
  XQi0k3X_Zu0 5:40.0).
- **Choosing from a list.** The entries stand in a column over the shaded table.
  A press lights an entry and "Submit 1" answers with it. A choice of color for
  a card effect keeps this column. A card-name choice opens a framed panel with
  a "Filter..." search field above the scrolling list. A choice of mana uses the
  wheel. Mother of Runes' color: Choose One over Choose Color, and White, Blue,
  Black, Red and Green in a column, each taken at a click. Pithing Needle's card
  name: (Pithing Needle) Choose a card name. over a framed list with a Filter...
  search field and Done (UrGalw_f35w 45:18.5, xc8o0M3H124 8:47.0).
- **Choosing from a revealed hand.** The player choosing sees the whole hand in
  a fan with the resolving spell or ability beside it. Cards they can choose are
  outlined. The other cards are dimmed and can still be inspected. The player
  whose hand it is watches from the table. The chooser is the only place the
  hand shows: no card of it joins Revealed Cards, so once the pick is made the
  table shows no pile. After the pick, the top left of the table is empty: no
  Revealed Cards pile holds the rest of the hand. Thoughtseize and Grief open
  Choose One over Choose a nonland card. and Submit 0. Lands stay in the fan
  with a dim face and no outline. Hovering over a card lifts it above the fan.
  On the other side, the targeting arc reaches the player's avatar and the
  chosen card leaves their hand. Thought-Knot Seer puts a separate triggered
  ability on the stack before the hand choice (3SEgIYXJgdQ 6:43.4, 3SEgIYXJgdQ
  6:33.0, 3SEgIYXJgdQ 8:39.0, SswBO8aOOgc 28:07.8, EyXrltZ1IBE 2:41.3,
  GMOLhMTuijg 10:56.0, pA-b71DMGcs 26:20.5).
- **Choosing how to cast.** A card or permanent with more than one way to cast
  or use it opens "Choose One" with one face per option and a Cancel button.
  Kicker says "Choose options." and the other casting and payment choices shown
  here say "Click an option below to select it." The alternate casting face has
  "Cast With" over "Kicker", "Dash", "Warp", "Impending", "Evoke" or "Alternate
  Cost", with mana symbols when the option has a mana cost. The ordinary cast
  and the two distinct Adventure faces have no such caption. An alternative cost
  without a keyword appears in the rules text of the copy that pays it. A spell
  already on the stack stays dimmed beside the chooser, which can be put aside
  with View Battlefield. An artifact that can pay by improvising or making mana
  opens the same chooser during payment. The left option reads "Pay With" over
  "Improvise", and the right shows the mana the artifact makes. A permanent with
  two or more activated abilities, a mana ability among them, shows them in
  their card's order on every click, with an unusable ability dimmed and
  unpressable. A planeswalker shows each loyalty ability with its cost, the one
  it cannot pay dimmed. A level 1 Class shows its two level abilities in order.
  At level 2, clicking an eligible Class activates its remaining level directly
  (by-lzl, by-9fb). Brazen Borrower, Bonecrusher Giant and Force of Will open it
  from hand, Wasteland on the battlefield. Liliana of the Veil at 3 loyalty
  shows its +1 and −2 outlined and its −6 dimmed. Kicker and Warp show the mana
  symbols beside their keyword. Wastescape Battlemage shows the ordinary cast
  and one copy for each affordable single kicker, with the cost of that kicker
  over its copy. Its opponent sees the spell and then the cast trigger above it.
  Dash and Impending show the symbols on the modified face instead, and the
  Evoke example exiles a card. Vault of Whispers offers both Improvise and its
  mana ability during payment. The opponent sees the resulting cast without
  being shown the chooser. Stormchaser's Talent at level 1 shows each level as
  an ability face with the cost and rules of that level. Its level 2 option is
  outlined and level 3 is dimmed. The same Class at level 2 activates level 3
  directly. A land with a mana ability and a second ability (Wasteland, Ugin's
  Labyrinth) and a creature whose mana ability taps an artifact (Urza, Lord High
  Artificer) open it with the mana ability as one face. Ugin, Eye of the Storms
  shows +2, 0 and −11 (SN9QFe2kM4Y 42:44.2, 3sEoP_s4DQE 50:44.3, 3sEoP_s4DQE
  46:50.2, MnhyzykajXw 35:43, 2VW6ZzmS8U4 6:24.5, TbrYIs2juCw 1:10:20.5,
  FHDdnadkX70 10:59.0, FHDdnadkX70 36:54.5, f3lG55afpgI 14:33.0, mO8wiR8IHXU
  24:56.66, jD7VqaT8VC8 35:23.5, FHDdnadkX70 41:38, RwKoGGUmw2k 54:21,
  3sEoP_s4DQE 31:59, EyXrltZ1IBE 4:56.0, 6aai5sMxV1o 4:23.9, rjPyWNcNT_Y
  17:27.15, 3SEgIYXJgdQ 8:28.0, sybcO8S7x6A 3:45.0, EyXrltZ1IBE 15:38.5,
  hLEgbzXzmhM 9:15.0, MnhyzykajXw 31:19.7, IHPV6yRaFlk 26:50.7, SswBO8aOOgc
  22:20.7, FGsR_FGChOU 7:08.2, hLEgbzXzmhM 9:19.4, EyXrltZ1IBE 4:05.6,
  TbrYIs2juCw 55:26.45, 3sEoP_s4DQE 26:32.3). The cards a `mode` prompt is about
  are the one thing on screen twice: the duplicate audit allows them while it is
  open.
- **Choosing modes.** The caster chooses modes from copies of the spell, each
  showing one mode in printed order. Unavailable modes stay visible and dimmed.
  A chosen mode stays available when repeats are allowed, and the lower-left row
  shows a copy for each pick. The final pick closes the chooser and moves to
  targets or payment. The stack shows the chosen mode text. A spell that simply
  says "Choose one —" keeps that heading above its chosen bullet. Only the
  player making the choice sees the chooser. Sheoldred's Edict shows three mode
  cards and Cancel. Mystic Confluence counts down the remaining choices and
  shows a disabled Done. Two picks of the return mode make two copies before the
  final pick opens the first target prompt. From the other seat, the spell
  appears with its announced targets and no mode chooser. Warping Wail
  emphasizes the chosen bullet on the stack and fades its other two bullets
  (gIhJjyoJ0_M 25:26.5, iRr-GeSF0lI 1:04:36.83, iRr-GeSF0lI 1:04:37.50,
  5UHzpVvUkfI 40:05.5, FHDdnadkX70 6:12.5, zeY9X6BWXEY 14:25.0, hLEgbzXzmhM
  6:41.0).
- **Choosing one card of each type.** Choose Up To N gives the maximum number of
  cards that can be picked with distinct types. Choose up to one card of each
  type. appears underneath. The cards stay in one scrolling fan in reveal order.
  Picked cards have the selected mark. A pick removes the eligible mark from
  cards that can no longer be assigned a different type. Submit counts the picks
  and Decline takes none. The unpicked cards fly back to the library. The
  heading reads Choose Up To 4. The ten cards share one scrolling fan, with
  Submit and Decline beneath it. Picking a creature removes the cyan outlines of
  the other creatures. After Submit, the unpicked cards fly toward the library
  and turn face down (krskVfn2v5Q 23:46.5, krskVfn2v5Q 23:52.6, AhTcvQ-lQQQ
  12:52.0).
- **Choosing what an entering permanent copies.** When an entering card may copy
  a permanent, the picker says "({source}) Select object to copy." on the table.
  Eligible permanents are marked where they stand. Submit confirms a pick, and
  Decline lets the card enter as itself. The player across the table sees the
  spell resolve and the copied face enter. The copied face adds any new subtype
  after those printed, and a permanent that gains flying shows its flying mark.
  After Mockingbird's X and mana are paid, its spell stays on the stack while
  the player picks a creature. The five eligible creatures in the first clip are
  marked across both rows. At 20:13.5 the copied Orcish Bowmasters reads
  Creature — Orc Archer Bird and has flying. In the other recording the opponent
  sees the spell on the stack without the picker (\_IBqPx0gcag 20:12.0,
  \_IBqPx0gcag 20:13.5, \_IBqPx0gcag 26:31.0, GMOLhMTuijg 19:27.5).
- **Costed modes.** A modal chooser whose modes cost mana shows each mode's
  additional mana as a badge on the option, including {0}. The player selects
  options by pressing them, and a selected option is highlighted. Options that
  cannot be afforded are dim and disabled. The confirming button reflects the
  total of the selected modes before the payment prompt opens. Fire Magic's
  Tiered chooser and Spree choosers share this display; they differ in how many
  modes may be selected. Three Steps Ahead's Spree chooser says "Choose one or
  more additional costs" and displays the additional mana above each mode. It
  dims unavailable choices, highlights the selected ones and enables Pay when a
  mode is selected, before the payment prompt (iRr-GeSF0lI 24:13.0, iRr-GeSF0lI
  36:28.5).
- **Counters and their names.** A permanent's counters appear as round discs
  down the card's right edge just below the name bar, green for +1/+1, red for
  -1/-1, and neutral grey for every other kind. Hovering the permanent lists
  each counter in the inspector by count and kind, singular or plural, such as
  "1 Burden Counter" or "2 Burden Counters". A round badge stands at the card's
  upper right edge just below the name bar (grey for burden and charge counters,
  blue for +1/+1 counters and red for -1/-1 counters). Moonshadow lands with a
  red disc numbered 6 and a 1/1 plaque. When its next trigger resolves, the disc
  flashes and reads 5 and the plaque reads 2/2. The hovered card's side panel
  names the count and kind: "1 Burden Counter", "2 Charge Counters" (uzg_P976qhc
  42:19.0, FHDdnadkX70 7:31.0, G-0349Izc0U 13:52.0, 6aai5sMxV1o 25:00.17,
  6aai5sMxV1o 25:06.90).
- **Counters on cards in exile.** The top card of the exile pile and each card
  in its browser keep their counter discs. An effect that chooses among exiled
  cards opens a browser of eligible cards, with their counter discs and a
  counting Submit button. Inspecting an exiled card names its counters. When a
  player is permitted to cast the card they chose, it moves to the right end of
  their hand fan and gets the castable exile effect. Dauthi Voidwalker's
  activation opens Choose One with Submit 0 and a counter disc on the eligible
  exiled cards. The hovered candidate's inspector names the Void counter. The
  chosen card moves to the hand fan (RwKoGGUmw2k 32:13.5, bJQDi6NIrZA 31:03.5,
  bJQDi6NIrZA 42:14.5, bJQDi6NIrZA 61:07.5).
- **Dividing among targets.** Each target wears its share on its card, between a
  step that raises it and a step that lowers it, under the arrow to it; "Submit"
  answers once everything is given out. The prompt says after what it asks how
  much is still to give, as a cost paid with permanents says what is left. Fire
  Covenant's damage: an arrow from the spell to each target, a count on each
  between an arrow up and an arrow down, Submit and Cancel (3sEoP_s4DQE 28:32.5,
  bJQDi6NIrZA 21:42.5, rjPyWNcNT_Y 17:40.0).
- **Equipment.** Equipment rises from its row when it first attaches, slides
  between hosts when it is moved, and settles upright behind the left edge of
  the creature from either seat. When the creature leaves, the Equipment slides
  from where the creature stood back to its controller's row. An Aura settles
  behind the left edge of the permanent it enchants in the same way. The first
  equip takes about half a second. Moving between hosts and returning to the
  artifact row each take about a sixth of a second. A narrow left strip stays
  visible when the host turns. Animate Dead settles behind the left edge of the
  creature it returned, both on the streamer's side (Fallen Shinobi) and on the
  opponent's (Atraxa, Grand Unifier) (Qrd11-wXZrk 16:00.80, krskVfn2v5Q
  45:41.84, IHPV6yRaFlk 37:43.70, WCknTZNbraE 29:26.00, krskVfn2v5Q 24:58.00,
  0VsYGs88NXA 18:31.00).
- **Exiled and returned transformed.** A permanent that exiles itself and
  returns transformed vanishes from the battlefield when exiled (0.42 s on your
  turn, 0.21 s on the opponent's) and returns to its new battlefield row from
  exile (0.8 s on your turn, 0.4 s on the opponent's). Inspecting a transformed
  permanent on the battlefield shows its front face beside it under "Transformed
  From". Tamiyo, Inquisitive Student (the opponent's) is swallowed by a dark
  vortex on the battlefield, a wisp flies to exile, and about 2.6 s later
  Tamiyo, Seasoned Scholar appears in the planeswalker row with a transform
  flare. Fable of the Mirror-Breaker dissolves in golden pixels and Reflection
  of Kiki-Jiki appears in the creature row about 0.4 s later. Hovering
  Reflection of Kiki-Jiki shows a second panel headed "Transformed From" with
  the Saga (FGsR_FGChOU 33:52.2, GMOLhMTuijg 7:27.8, Jid9FrYiQSs 12:33.5,
  SN9QFe2kM4Y 37:19.0).
- **Hover inspection.** A hovered card in hand rises upright and grows in place,
  with no inspector beside it: about 0.3 of the table's height wide, its foot on
  the bottom edge, less where it would cover a card a prompt asks you to pick.
  It may cover your own life orb. It eases up in a tenth of a second and back
  down into the fan in about a sixth when the pointer leaves. A hovered
  permanent gets a separate copy about three times its size, away from the
  cursor, with its keywords explained. A card on the stack gets none. A card a
  prompt holds up in its tray, such as a card put back from the hand, is already
  shown large: hovered, it only turns upright and lifts a little in its place,
  and dragged, it keeps its size and faces the camera. A card of the opening
  hand, hovered, turns upright and grows by a quarter where it stands, over its
  neighbours, without rising off the row or over the screen's title (by-jxo1,
  by-q2hn). The raised hand card is 0.29 to 0.31 of the table's height wide (1.8
  times a card at rest in its hand), its top 0.58 of the way down, its foot just
  inside the bottom edge, over the avatar where it lies there, and no preview
  shows beside it; the permanent's copy is estimated from stills. The hand
  card's rise (70 to 130 ms) and drop (130 to 200 ms) were filmed at 30 frames a
  second; each covers about half its way in the first frame and slows as it
  arrives. In the "Order Cards" screen a hovered card turns upright and rises
  about 0.015 of the table's height within a frame, about its size at rest, and
  a dragged card stays upright at about its size there while its neighbors make
  room. In the opening hand a hovered card turns upright and grows about 1.25
  times over its neighbours, its foot about where it rested, within a frame; no
  other card moves (jD7VqaT8VC8 45:26.77, 0VsYGs88NXA 17:00.5, SswBO8aOOgc
  21:02.75, IEXcjBn3BXk 18:06.62, jD7VqaT8VC8 45:27.5, SswBO8aOOgc 21:02.0,
  pE4XSNi-nZc 34:21.0, jD7VqaT8VC8 17:34.0, IT6nwh6HtYk 9:17.93, IT6nwh6HtYk
  9:18.2).
- **Looking at the table during a prompt.** View Battlefield puts the prompt's
  cards aside and uncovers the table. View Browser restores the prompt with its
  picks. Answer controls stay in the browser. The instruction for picking cards
  to exile as a cost remains at mid-table. The upper-right button switches
  between View Battlefield and View Browser as the shade changes. The cards
  return to their zone or rise back into the chooser in about 150 ms. Submit,
  Decline and Cancel leave with the chooser. Psychic Frog's exile cost keeps its
  instruction over the table (0VsYGs88NXA 26:48.0, 3SEgIYXJgdQ 8:40.9,
  9-iWvWANENU 34:27.7, 9-iWvWANENU 34:30.1, 6aai5sMxV1o 4:33.4).
- **Mana into what it pays for.** Each tapped land bursts in the color of its
  mana ("mana-birth") and sends one streak of that color straight to the spell
  on the stack, which flares as they land ("mana-hit"), in about 0.3 s. Mana
  does not stop at a pool. A spell that counts the colors spent (Prismatic
  Ending) shows no count of them: the player chooses the colors by which lands
  they tap, and Auto Pay proposes the plan that spends the most colors (by-p1j).
  Seen for casts paid with lands (TbrYIs2juCw 33:32.45, 3sEoP_s4DQE 45:30.85,
  GMOLhMTuijg 10:13.0, FHDdnadkX70 19:33, SN9QFe2kM4Y 22:53.0, 0VsYGs88NXA
  20:43.0).
- **Mana spent from a pool.** Mana added to a pool streaks from its source to
  the pool. Mana spent from a pool streaks from beside its player's life total
  to the spell or ability it pays for. The source flashes and the destination
  flares in the mana's color. Mana that empties as a step ends clears from the
  pool. A resolving mana spell flashes, sends a trail that flares at the pool
  beside its player's avatar, then moves to the graveyard. When the player
  spends mana, a flash on the avatar sends a trail in that color to the spell,
  which flares. The pool loses the amount paid (2VW6ZzmS8U4 1:39.2, 2VW6ZzmS8U4
  1:42.8, IACoyoys7w8 37:31.8, IACoyoys7w8 37:35.9).
- **Milled cards.** Each card turns face up as it leaves the library, arcs
  inward over that pile, and drops onto the graveyard. Each flight lasts about
  0.5 s, with starts about 0.4 s apart. The library glows through the group and
  flashes when the last card lands. A mill of many cards, such as a whole
  library, keeps that rhythm only up to 1.5 s from first start to last, so the
  starts come closer together as the cards grow in number. The card rises into
  the table toward the land row and grows by about a fifth before it settles.
  The effect stays on the milling player's library from the first card to the
  last, even when the opponent mills (6aai5sMxV1o 4:28.07, EyXrltZ1IBE 3:03.13,
  tovCPHl-gOM 14:55.15, tovCPHl-gOM 26:20.0, bJQDi6NIrZA 19:02.10, G-0349Izc0U
  10:23.60).
- **Naming a card for a spell cost increase.** As the permanent enters, the
  player naming a card uses the same searchable card-name catalog as Pithing
  Needle. On the battlefield the permanent uses the usual chosen-value display.
  In its owner’s hand the named spell uses the updated cost corner, as other
  spells whose casting cost changes do. Disruptor Flute stays on the stack next
  to "(Disruptor Flute) Choose a card name." The catalog has a Filter field and
  a Done button, and View Battlefield lets that player set the catalog aside
  (4NAmeM3Eoj4 17:27.0, uzg_P976qhc 36:44.5).
- **Opening hand actions.** After the mulligans, a player whose opening hand
  holds cards that can act from it, such as Gemstone Caverns, Devourer of
  Destiny and Leyline of the Void, sees "Opening Hand Actions" over "You will
  take all available opening hand actions unless you deselect them." on the
  dimmed table. Only those cards are laid out, large and side by side, and each
  opens picked with the selected outline. A click on a card unpicks it or picks
  it again, and "Submit" takes the actions still picked, in the order the cards
  were offered. Nothing else is asked first, and the hand's other cards stay out
  of sight under the screen. Submit stands in the prompt bar, as Keep 7 does,
  where Arena puts it under the cards. After Submit the table shows again: a
  card that begins the game on the battlefield flies there from the hand, and a
  question its action asks, such as Gemstone Caverns' "Exile a card.", is asked
  over the table with the hand at its foot. A card revealed from the hand stays
  in its owner's hand, and the opponent sees it in the Revealed Cards pile at
  the upper left. Leyline of the Void's use from an opening hand is not in the
  recordings: it is composed from the same screen. A dark screen titled "Opening
  Hand Actions" over that line, with the one card that can act in the middle,
  outlined in gold, an orange Submit under it and View Battlefield at the top
  right. After Submit the table shows again. Gemstone Caverns lands at the left
  of its owner's side, and "(Gemstone Caverns) Exile a card." is asked over the
  table with the hand glowing and "Submit 0" at the lower right. An opponent's
  revealed Devourer of Destiny stands in the Revealed Cards pile at the upper
  left of the table until its trigger at their first upkeep. The revealing
  player's own table shows no pile (FHDdnadkX70 4:51.5, Jid9FrYiQSs 23:25.0,
  Jid9FrYiQSs 23:28.0, tovCPHl-gOM 7:24.0).
- **Ordering cards on a library.** Cards a player puts back on their library in
  an order of their choice (Halimar Depths, and the cards a look leaves on top
  or on the bottom) lie in one row under "Order Cards", the library's top card
  at the right: "Bottom" is written under the row's left end and "Top" under its
  right. A card dragged along the row goes where it is let go. A scry lays its
  cards in the same kind of row, with the library among them, and cards put back
  from the hand keep their own screen (exception 8). Ponder's "Order Cards",
  over "Drag cards to order them on top of your library.", has the three cards
  in a row with Bottom under its left end and Top under its right; Brainstorm's
  has the same ends (Qrd11-wXZrk 8:04.0, AhTcvQ-lQQQ 4:59.0, AhTcvQ-lQQQ 3:28.0,
  XQi0k3X_Zu0 17:10.5, AhTcvQ-lQQQ 2:01.0).
- **Other numbers.** Each kind of unspent mana appears to the left of its
  player's life total as a small symbol with its count, including one. A
  permanent's power and toughness update in its badge. Each raised number is
  tinted against its printed value. The pool shows one colored symbol and count
  per kind. The opponent's pool also shows the count. A permanent's power and
  toughness box flashes as its numbers change. Urza's Saga's Construct tokens
  grow from 5/5 to 6/6 on their plaques as another artifact enters. With It That
  Heralds the End on the battlefield, Glaring Fleshraker shows 3/3 and Eldrazi
  Linebreaker and Sowing Mycospawn show 4/4. Both raised numbers use blue ink
  (2VW6ZzmS8U4 1:39.75, tovCPHl-gOM 44:02.8, IACoyoys7w8 37:32.6, FHDdnadkX70
  7:00.05, IEXcjBn3BXk 42:34.4, mO8wiR8IHXU 38:51.5, FHDdnadkX70 8:22.0,
  pA-b71DMGcs 32:14.0).
- **Passing to the end step.** "End Turn" passes until the end step, or the
  player's next stop where the end step is not one, through every spell and
  ability the opponent puts on the stack meanwhile. It stops sooner only for a
  decision other than priority, such as declaring blockers; "Resolve" beside it
  is the way to stop at the opponent's next spell (by-sqo, by-xuku). The button
  reads "End Turn" over "To End", and goes blank while it passes (SswBO8aOOgc
  21:00, WQiYBv23buw 37:52, jD7VqaT8VC8 45:29).
- **Permanents that leave.** A permanent that is not a token dissolves where it
  is: destroyed, it breaks into ash at its slot; exiled, it becomes a vortex
  there. Nothing flies to the pile. What it leaves room for closes up only once
  it has gone (by-1ug). A destroyed creature glows and falls to ash over about 1
  s; the spell then goes to its graveyard. The row closes up after the permanent
  is gone (RwKoGGUmw2k 27:36.4, bJQDi6NIrZA 51:46, TbrYIs2juCw 30:37,
  5UHzpVvUkfI 58:17.0, 3sEoP_s4DQE 24:49.6).
- **Phyrexian mana.** A cost with Phyrexian symbols draws each as the Phyrexian
  symbol on its color's disc wherever a cost is drawn: the card, the stack card
  and the payment. Casting such a spell first opens "Select Cost" over "Φ
  represents a cost of 2 life.", with the cost drawn symbol by symbol: a symbol
  only mana pays is drawn as itself, and each Phyrexian symbol is a button
  showing its color's symbol while it is paid with mana and the Phyrexian symbol
  while it is paid with 2 life. A press switches that symbol. A symbol whose
  switch would leave a cost the player cannot pay, such as more life than they
  have, cannot be pressed. "Done" answers with how many are paid with life, and
  "Cancel" takes the cast back. The target comes next, then the payment of the
  mana left, and the life is lost as the cost is paid. Dismember's cast opens a
  full-screen "Select Cost" browser over "Φ represents a cost of 2 life." about
  1 s after the card reaches the stack. The cost row sits in the middle: the
  generic "1", then each Phyrexian symbol as its color's symbol with a small up
  arrow above it and a down arrow below. Clicking an arrow flips that one symbol
  to Φ. "Done" (orange) and "Cancel" (blue) sit under the row, and "View
  Battlefield" at the upper right. After "Done" comes "Target a creature.", and
  the life total drops by 2 for each symbol paid with life, with a red "2"
  beside it each time (g_Oit-lEcs4 10:48.0, g_Oit-lEcs4 10:49.0, g_Oit-lEcs4
  10:52.5).
- **Revolt.** Revolt uses the usual spell and target presentation. The ability
  word appears on the card and the table has no separate Revolt badge. Fatal
  Push shows the ability word in its rules text and points to the targeted
  creature from the stack. The HUD has no separate Revolt badge (9-iWvWANENU
  9:24.5, 5UHzpVvUkfI 48:41.5, 4NAmeM3Eoj4 17:24.0).
- **Stun counters.** A stun counter is a grey disc down the permanent's right
  edge, named "Stun Counter" in the inspector. A tapped permanent with a stun
  counter also wears the lock in its top corner, the manual table's mark for a
  permanent that does not untap, until the counters are gone. The stunned
  permanent is tapped and carries a round counter badge with its count at the
  upper right; blue chains are wrapped across it while it stays tapped. Hovering
  it names "Stun Counter: If a permanent with a stun counter would become
  untapped, remove one from it instead." (5UHzpVvUkfI 27:56.0, 5UHzpVvUkfI
  28:08.0, 0VsYGs88NXA 31:14.0).
- **Summoning sickness on the battlefield.** From the moment a summoning-sick
  creature lands on the battlefield, a slate-blue effect orbits over its art.
  Enhanced draws two tapered strokes of mist. Baseline draws a softly shaded
  oval ring. The effect follows the card when it taps and disappears when the
  creature loses summoning sickness. The opponent's Magus of the Moon has dark
  smoke circling over its art after it lands. The smoke continues after the turn
  passes to the other player (AhTcvQ-lQQQ 15:35.0).
- **Taking cards from a private look.** A private look that puts cards into the
  hand and the rest on the bottom of the library shows Choose One or Choose Two
  over the instruction to put that many into the hand. The cards share one tray
  and Submit counts the selected cards. Flow State shows three cards and says
  Choose One over Put one of them into your hand. or Choose Two over Put two of
  them into your hand. The Submit button counts the selection (SN9QFe2kM4Y
  54:07.5, y1U1ASq94mY 18:59.0, y1U1ASq94mY 19:00.5).
- **Targeting a permanent.** A spell or ability that asks for one permanent
  names the kind of permanent in its targeting instruction. Only the eligible
  permanents are marked to pick. The confirmed arrow connects the stack item to
  the chosen permanent. Karakas asks "Target a legendary creature." before the
  ability returns the creature to its owner's hand. The opponent sees the
  ability and its arrow, then the card move away from the battlefield
  (UrGalw_f35w 44:59.0, iRr-GeSF0lI 28:50.0, UrGalw_f35w 40:26.0).
- **Targeting a spell.** With one spell on the stack, a spell that targets a
  spell takes it with no prompt and no Confirm. With more, a "Choose One"
  browser of the stack, "Target a spell.", opens with nothing preselected,
  Submit and Cancel (by-2lwc, by-69ps). Counterspell and Mana Leak at a lone
  spell go straight onto the stack; Spell Pierce over two spells opens the
  browser at "Submit 0" (vPdoSA5H5xU 21:36.5, qF4GF-vfc8Y 23:58.5, jD7VqaT8VC8
  17:54.5, SN9QFe2kM4Y 26:54.0, pE4XSNi-nZc 40:55.0).
- **The city's blessing.** A player with the city's blessing has a badge of the
  monarch's kind, a dark plate with a gold city, in their designation badges'
  place, after the monarch's and the initiative's when they hold those. It grows
  in as it fades in when the player gets the blessing. Both players can have it
  at once, and each then has a badge of their own, named "Your City's Blessing"
  or "Opponent's City's Blessing". It never changes hands, so it never glides to
  the other half. Arena's recordings show only one player at a time with the
  blessing. When a player gets the city's blessing, a shield-shaped plate with a
  picture of a golden city pops in with a flash at the left edge of the table in
  their half, where the monarch's badge stands, and stays there for the rest of
  the game (uzg_P976qhc 55:27.5, uzg_P976qhc 55:31.0).
- **The hand's fan.** Your hand's cards lie along one circle over the near edge,
  about 14 card widths across, on the desktop and the phone. A card's turn and
  how far it sinks follow its distance from the fan's middle, so a crowded hand
  lies nearly flat and a spread one curves, and no card turns or drops further
  than its neighbors. the client shows the printed cost on the card face.
  Inspecting a card reveals its printed cost when a neighbor covers it. Measured
  from whole-table frames: a card's turn grows by about 0.0275° for each pixel
  it lies from the middle, with cards 180 pixels wide on a table 1920 wide, at
  5, 6, 7, 8, 10 and 18 cards. Its outer cards turn about 11° at 8 cards and 14°
  to 15° at 10 and 18. Cards sit about one card's width apart until the hand
  reaches the turn button, then close up. Each card's mana cost floats above its
  top right corner, over the card beside it, so that every cost shows at 10
  cards (nBj2ikeYCtk 1:07.0, sybcO8S7x6A 24:27.0, FGsR_FGChOU 2:25.0,
  kvVLJ_cS_KE 6:24.0, uzg_P976qhc 17:20.0, \_IBqPx0gcag 12:00.0, sybcO8S7x6A
  51:04.0).
- **The kept opening hand.** When the opening closes, the screen over the table
  goes at once, and the hand it showed drops from there into the hand at the
  near edge in about an eighth of a second, slowing as it lands. On the phone
  the cards drop from the opening's rows. Nothing appears in the hand from
  nowhere (by-qmbe). Arena's opening screen vanishes in one frame, and the hand,
  still fanned in the middle of the screen, falls into the hand at the bottom,
  most of the way in two frames of 30 and at rest after four (3SEgIYXJgdQ
  13:33.95, 2VW6ZzmS8U4 6:56.25, 2VW6ZzmS8U4 14:07.75).
- **The local player's scry.** The shaded table shows Scry, one box holding the
  face-up cards and a card back for the library in one overlapping row, BOTTOM
  under the box's left end and TOP under its right, and Done. The cards left of
  the card back go to the bottom of the library and those right of it stay on
  top, the rightmost on top of all; a card dragged across the card back changes
  pile (SN9QFe2kM4Y 29:18.5, IHPV6yRaFlk 19:58.0, Q-Hlet3WXig 15:53.5,
  FHDdnadkX70 6:24.5, HZqIS7wFshc 34:54.5). Surveil shows Graveyard and Library
  boxes, with a card back behind the face-up cards in the Library box. Done
  closes the tray and returns the cards to their piles at pile size. A scry
  result pill can read “Scry: 1 top, 1 bottom.” (by-8qq, by-2wn7, by-kyig,
  by-1mrh). Surveil has the heading “Surveil” above a line explaining how to
  drag the cards, a Graveyard box on the left, a Library box in the middle, the
  resolving trigger on the right and Done below the boxes. The Library box
  retains a card back when the player moves every viewed card to the Graveyard
  box (SN9QFe2kM4Y 14:50.5, SN9QFe2kM4Y 14:52.7, SN9QFe2kM4Y 13:08.5,
  iRr-GeSF0lI 21:16.5, 3SEgIYXJgdQ 7:04.7, 2VW6ZzmS8U4 12:47.5).
- **The monarch.** The monarch has a badge, a dark plate with a gold crown, in
  its holder's half of the table. On the desktop it stands at the left edge: in
  the viewer's half beside their creatures, in the opponent's half beside their
  lands. On the phone it stands right of the middle of its holder's side of the
  table, under the menu button for the opponent. While the viewer has a prompt,
  their badges move to the left of their life total, because the prompt's button
  at the right end of their strip widens with its label. A first monarch's badge
  grows in as it fades in. When the monarch changes hands, the badge glides to
  the other half in 0.27 s. Hovering the badge, or resting a finger on it, shows
  the card "The Monarch". The monarch's triggered abilities go on the stack as
  the card "The Monarch", each with only its own sentence. The badge moves as
  the ability that makes a new monarch resolves, before anything after it
  happens. A creature Palace Jailer exiles goes to its owner's exile like any
  other exiled card, not under the Jailer. A shield-shaped plate with a crown on
  a cushion stands at the left edge of the table, above the holder's avatar,
  while they are the monarch. A burst plays at the avatar when they take it.
  When the monarch changes hands, the plate glides straight along the edge to
  the other half in about a quarter of a second. Hovering it opens the card "The
  Monarch" with both of its sentences. Each of the monarch's triggers goes on
  the stack as that card with its one sentence (5UHzpVvUkfI 36:19.0, 5UHzpVvUkfI
  36:21.0, gIhJjyoJ0_M 38:23.0, gIhJjyoJ0_M 38:23.95, gIhJjyoJ0_M 38:28.5,
  RwKoGGUmw2k 1:00:11.0).
- **The opponent's turn.** Arena's "Opponent's Turn" label shows in the action
  button's place (exception 9 adds the thinking indicator beneath the opponent's
  orb while the AI is deciding) (by-58n, by-7ih, by-oyx).
- **The order of a cast's steps.** A cast asks its modes first, then the value
  of X, then each target, then the payment. Kozilek's Command asks Choose Two,
  then Select a value for X., then Target a player. (1 of 2). Chalice of the
  Void and Green Sun's Zenith ask X, then pay with Cancel and Auto Pay
  (FHDdnadkX70 6:12.5, GMOLhMTuijg 10:08.5, Qrd11-wXZrk 20:44.5).
- **The result of a game won or lost.** In the Enhanced tier, when the result
  shows for a win or a loss, a thin flare flashes across the dimmed table in the
  first 0.15 s, a spiked emblem (five spikes over a downward point) rises out of
  it by 0.45 s while the title fades in at their middle, and both hold until
  about 1.3 s and are gone by 1.9 s. They are gold for a win and violet for a
  loss. A draw or a stopped game has none, and putting the result aside hides
  it. The Baseline tier draws one flat burst that opens and fades over the same
  time. The emblem is drawn as glowing strokes, not Arena's filled shape, and
  the title does not yet move up as Arena's does after about 2 s. Arena flashes
  a flare, raises a spiked emblem behind the title and fades both as the title
  moves up and the rank panel arrives
  (`Bucket_Prefab.VictoryMatchEndDisplayPrefab`). The defeat display has the
  same shape in violet (UrGalw_f35w 51:13.0, UrGalw_f35w 1:03:20.0, UrGalw_f35w
  38:07.0, XQi0k3X_Zu0 15:11.5, XQi0k3X_Zu0 8:01.5).
- **The Revealed Cards between reveals.** The opponent's reveals appear in a
  small pile at the upper left. The pile lists the effect's revealed library
  cards together, including cards that will move to the graveyard. Opening the
  pile shows a centered viewer headed Revealed Cards. Done closes the viewer and
  leaves the small pile available. The game shows one effect's reveal at a time.
  A card revealed and then put where its face shows (a graveyard, exile, the
  battlefield, the stack) is not held up. A card chosen in secret and put onto
  the battlefield, as Show and Tell does, was never revealed and is not held up.
  The face of a card put into a library leaves the pile as the card goes.
  Nothing clears the pile after a time: it stays, across turns, until the player
  closes it with the cross on its pill or another effect's reveal takes its
  place. An opposing hand the player picks a card from is shown in that chooser
  and is not held up in the pile. The opponent's four revealed cards appear in
  one pile. Done returns from the centered viewer to the same pile. The pile
  stays with no input for over 20 seconds and through the turn's end, and each
  time it leaves, the cursor has just pressed the cross on its pill. A card the
  opponent puts onto the battlefield from their hand with Show and Tell also
  appears in the pile (krskVfn2v5Q 22:36.75, IHPV6yRaFlk 20:23.0, IHPV6yRaFlk
  20:25.5, I3Te0m1bBFw 22:08.8, I3Te0m1bBFw 29:45.5, tovCPHl-gOM 26:30.0,
  AhTcvQ-lQQQ 29:11.4, krskVfn2v5Q 45:42.0, krskVfn2v5Q 46:21.25, IHPV6yRaFlk
  47:19.0).
- **The table's ambient light.** In the Enhanced tier the table always has slow
  ambient motion under the cards. Three soft warm light shafts fan in from past
  the window's top left corner, each swaying and brightening and dimming on its
  own 11 to 17 s period, with faint dust drifting outward along them. They are
  faint: where they are brightest they add about a quarter of a warm white to
  the cloth. Twelve small warm motes drift over the cloth at a third to four
  fifths of a card width a second. Each lives 5 to 8 s, fades in, twinkles
  twice, shrinks to half its size and fades out, and the next one appears
  somewhere else. Cards cover both the shafts and the motes. The Baseline tier
  draws none of this, so a Baseline table at rest needs no new frames. There is
  one default layer, not one per battlefield as in Arena. Each Arena battlefield
  is a lit 3D scene with slow ambient motion under the cards: light shafts
  slanting in from one corner, and particle systems of fireflies or dust motes
  (`Scene_Battlefield_FDN` keeps about 13 alive, each living 5 to 8 s;
  `Scene_Battlefield_DSK` about 10). The default scene,
  `Scene_Battlefield_Fallback`, has lights but no particles (IACoyoys7w8 1:07.0,
  kvVLJ_cS_KE 1:20.0).
- **Tokens.** They appear at their slot; they do not fly out of their source
  (by-kgc, by-81h). Arena's appears whole with a short glow, about 0.1 s after
  its ability leaves the stack; a batch appears as one group (UrGalw_f35w
  17:38.4, WQiYBv23buw 23:57.0, iRr-GeSF0lI 21:58.3, SN9QFe2kM4Y 14:15.0).
- **Two items on the stack.** Only the top item draws its target arrows. Each
  item beneath peeks out to the left of the one over it, and slightly above it,
  by a third of a card's width while the stack is short. All the items beneath
  share a fifth of the window's height of room to the left of the top item (216
  points on a window 1080 points tall), so from five items on the step narrows:
  at nine items each one shows a strip 27 points wide on such a window. From
  four items on, the stack displays its total count at the upper edge. When the
  strips would become too narrow to press, the items stand in rows instead
  (by-i88). A cyan arc runs from the top item to its target. Spell Pierce's arc
  at Mind Twist goes as Force of Will lands on it. The top card sits right of
  the one beneath, which shows about a third of its width beside it. A longer
  stack fans out to the left within a fixed width: each item beneath is turned a
  little further counter-clockwise, and its exposed strip narrows as items
  arrive, about 44 pixels of a 1080-pixel table at five items, 38 at seven, 27
  at nine (3SEgIYXJgdQ 44:58.5) and 25 at ten (tovCPHl-gOM 15:54.0), so the
  items beneath span about 220 pixels. Storm's stack first shows a count at four
  items. It rises as the copies arrive and falls as they resolve (3SEgIYXJgdQ
  44:53.5, 3SEgIYXJgdQ 44:58.5, tovCPHl-gOM 15:54.0, I3Te0m1bBFw 39:49.4,
  IEXcjBn3BXk 51:34.5, IEXcjBn3BXk 51:35.3, MnhyzykajXw 36:19.5, 5UHzpVvUkfI
  58:15, 3sEoP_s4DQE 46:55.5, EyXrltZ1IBE 34:26.5, IHPV6yRaFlk 56:44.3).
- **Whose turn it is and who must decide.** In the Enhanced tier the active
  player's life orb glows for the whole turn: a hot rim round the orb and a
  streak along its arms, orange on the viewer's orb and blue on the opponent's.
  From the beginning of combat to its end the glow's rim brightens, and a band
  of light runs round it once every two seconds, with no spikes (exception 10).
  While a player must decide, pale gold rays fan up from behind their orb,
  flaring as they come on and shimmering until the player acts; the opponent's
  thinking indicator (exception 9) still shows beneath their orb. Each glow
  comes up in 0.18 s and goes in 0.25 s. The Baseline tier keeps the orb's own
  orange flare for the active player and draws a pale gold burst of rays behind
  the orb of whoever must decide, with no combat mark. An extra turn has no mark
  of its own: the turn banner is shown again for the same player, as "OPPONENT'S
  TURN" is when Emrakul, the Aeons Torn's extra turn follows the opponent's
  turn, with no "YOUR TURN" between them. The white "3 >>" at the top right of
  those frames stays the same across the extra turn and is not a count of turns
  to come, so it is not drawn. Arena's avatar frame glows orange for the
  viewer's turn and blue for the opponent's (`Player_TurnFrame`,
  `Opponent_TurnFill`), grows spikes in combat (`Player_CombatFrame`), and fans
  pale gold rays from behind the avatar of the player who must act
  (`Player_DecisionGlow`, the prefab's `DecisionIndicator`). A second
  "OPPONENT'S TURN" banner opens an extra turn with no banner for the player in
  between, and no other mark (UrGalw_f35w 19:24.5, UrGalw_f35w 19:57.5,
  UrGalw_f35w 20:53.5, FGsR_FGChOU 39:29.5).
- **Wording.** Arena's exactly, case and punctuation too: "All Attack", "Choose
  attackers." Every prompt's title and buttons are one table in the session
  (`engine/crates/vellum_session/src/prompt/wording.rs`), each entry beside the
  recording moments that show it. A browser can show a heading above its
  instruction, as Choose Two does above Put two of them into your hand. A pick
  is confirmed by "Submit" and the number picked, an arrangement by "Done", a
  "may" by "Take Action" or "Decline". One mode uses "Choose One" over "Choose
  options." (gIhJjyoJ0_M 25:26.5). Repeated picks use "Choose 3" over "You may
  choose the same option more than once, 3 options remaining", with "Done" and
  "Cancel". Numbered targets say "Target a creature. (1 of 2)" (iRr-GeSF0lI
  1:04:36.83–1:04:38). On the receiving side of the edict, "Sacrifice a nontoken
  creature." appears with a disabled "Submit 0" (IT6nwh6HtYk 14:59.5). An
  annihilator trigger asks the defender "Sacrifice 6 permanents." with the
  digit, not the word, and with no Decline: every permanent is outlined, the
  button reads "Submit" and the number picked so far, and the permanents picked
  leave together (FGsR_FGChOU 39:32–39:37). Settings wording follows Arena where
  Arena's recordings show it: the Options menu names the Gameplay, Graphics and
  Audio tabs (HZqIS7wFshc 19:14), and the Gameplay screen names Auto Tap
  (default on), Auto Order Triggered Abilities (default on), Auto Choose
  Replacement Effects (default on) and Full Control (Ctrl in the shortcuts
  table; HZqIS7wFshc 19:17) (by-u4g, by-a09o). Arena's Options menu lists
  Gameplay, Graphics and Audio; its Gameplay screen checks Auto Tap, Auto Order
  Triggered Abilities and Auto Choose Replacement Effects by default, and lists
  Full Control on Ctrl in the shortcuts table (HZqIS7wFshc 19:14, HZqIS7wFshc
  19:17).
- **Words: connive's discard.** Connive's discard says what a nonland card gets:
  "Discard a card. (If you discard a nonland card, put a +1/+1 counter on the
  conniving creature.)", with Submit 0 until a card is picked. Arena words the
  discard with the reminder of connive, over Submit (\_IBqPx0gcag 7:59.5,
  \_IBqPx0gcag 8:40.5, \_IBqPx0gcag 9:31.5).
- **Words: landcycling's search.** Landcycling searches under "Choose Up To One"
  over "(Generous Ent) Search for a Forest card.", with Decline. Arena names the
  land type of the cycling card, in the opponent's turn too (krskVfn2v5Q
  41:43.0, FGsR_FGChOU 3:48.5, Qy_lGXCxs2w 5:50.0).
- **Words: modular's question.** Modular's dies trigger asks its "may" under its
  source's name: "(Arcbound Ravager) Put +1/+1 counters on target creature?",
  answered Take Action or Decline. Arena asks "(Arcbound Ravager) Put +1/+1
  counters on target creature?" in the opponent's turn, with Decline and Take
  Action (fCpA9w_6hI0 3:26.0, fCpA9w_6hI0 3:40.5, rjPyWNcNT_Y 15:08.5).
- **Words: playing a hidden card.** The play of the card hideaway exiled is
  headed "Select Card to Cast" over "Play the exiled card without paying its
  mana cost?", with Decline beside the card. Arena shows the heading and the
  question over the exiled card, with only Decline, in either player's turn
  (SN9QFe2kM4Y 28:26.0, SN9QFe2kM4Y 39:45.5, jD7VqaT8VC8 41:50.0).

## No Arena equivalent

- **A whole table leaving.** When a subgame begins or ends, or anything else
  takes cards from several zones at once with no event to say why, the cards
  leave zone by zone, and a new game's cards come to their zones the same way.
  The cards of one zone move together, and the next zone's begin 0.3 s later.
- **Ability menus on a manual table.** With Ability menus on, a permanent's
  context menu lists its ability costs and the start of each ability under
  Assists. −X opens the number prompt. Choosing an ability places a marker on
  the stack. The marker shows the source card and the ability text on hover and
  resolves with a click.
- **Assist label.** State nudges put clickable tags on the affected cards and
  life total. Click a tag to apply its suggested action.
- **Chrome.** Round icon buttons; the log toggle top left; the bug button above
  undo with no gap kept for a missing button (by-kib, by-8g4).
- **Command list.** The manual table's command list shows what it acts on and
  filters commands by label as you type. Results are grouped by what they act on
  and show their shortcuts. Up and Down move between results, Return runs the
  selected command, Option+Return captures a new shortcut. The list reports when
  another command loses the key. On desktop, the Table group of the Input tab in
  Settings shows the current shortcuts. Escape closes the list, and Shortcuts in
  the settings menu offers Reset shortcuts. On a phone, the search button opens
  the list full screen with a Close button and without key hints. Typed table
  prompts open at the top so the keyboard leaves the field visible.
- **Context menu.** The manual table's context menu names the card or pile and
  whose it is. It lists commands as plain labeled rows with key hints, check
  marks for active switches and at most one submenu level. A command that needs
  a number opens a prompt when chosen. On a phone, a long press opens a bottom
  sheet with the full card above the actions. A short hold before moving starts
  a drag. Dropping on the lower half of a library puts the card on the bottom.
  Draw arrow waits for a tap on the destination. Submenus replace the rows and
  offer Back. Select opens a bar with the count, Actions and Done while taps
  toggle cards. Play face down is available on the card, and Bottom card makes
  the next drag from that pile take its bottom card.
- **Creating tokens on a manual table.** The token chooser uses the command list
  layout and offers the selected card's tokens first. Typing searches the card
  store by name. Custom token opens a form for the token's name, type line,
  colors, power, toughness and note. Shift while choosing a token creates it
  face down.
- **Guided manual table start.** The step banner shows each player's die in the
  roll for first and shows another round on a tie. The winner, the named player
  or the previous game's loser gets Play or Draw on the opening screen. Both
  seats see their own opening hands and can Keep or Mulligan at the same time.
  They can confirm bottom cards or choose Done with none selected. The table
  moves to the first untap after both seats finish.
- **Library drop halves.** While a dragged card is over a library, the pile
  shows Top and Bottom. The half under the pointer lights up. Dropping multiple
  cards opens the ordering tray before the cards are moved.
- **Lobby.** Host a table, Join a table and Solo table open a manual table
  lobby. Phones can join or play solo. Each player chooses a deck, can change
  its sideboard and sets their own assists. The host shares an invite code. Both
  players see the connection, deck counts and match score. The host sets
  starting life, starting hand size and who plays first, and can start when both
  decks are loaded and the guest is ready. The gear menu opens the lobby as
  read-only information and lets either player record a result or confirm a
  concession. Both players return to the lobby with their decks ready for
  sideboarding. Play against AI opens a local two-seat lobby. Choose opponent
  deck offers the same saved lists as the player’s deck picker. During the game,
  the manual table’s Next and arrow controls let the player confirm attackers
  and block the AI before automatic combat damage.
- **Manual counters and untap flags.** Named counters use the existing counter
  badges with shortened names. Add counter offers six common names above the
  text field. Player counters appear beside the mana pool. A permanent marked as
  skipping untap shows a lock in its corner.
- **Manual table announcements.** The stage uses its existing step banner for a
  manual shuffle, roll, phase, turn, rewind or game start. It reads Shuffled,
  Rolled 4 (d6), Heads, the phase name, the active player's name followed by 's
  turn, Rewound to 41, or Game 2. The banner fades on the stage's clock.
- **Manual table connection.** A dropped connection freezes input on both seats
  under the existing step banner, which names the other player. The guest
  redials automatically and the returning view appears at once. A table that the
  other player left offers Lobby. Multiplayer offers Resume table for saved
  hosted tables and for the last table the guest joined. Quitting keeps the
  guest’s join available, and leaving the table clears it. Join failures appear
  on the join form, and a version mismatch appears for both players. After a
  version mismatch, a player whose app finds a newer version sees Updating
  Vellum… where the error would be, and the app restarts on the new version and
  opens the same table again; if neither player's app finds one, the version
  message stays.
- **Manual table library flows.** When Library flows is on, the player's library
  menu offers Scry and Surveil under Assists. These and Look at top cards ask
  for a count, then open the shared sorting tray. A known card's Assists menu
  offers the library instructions on its visible face with the printed count.
  The other player sees the lifted cards and their destinations. A hidden card's
  identity stays private unless the other player already knew it or the card
  goes to a public zone.
- **Manual table log.** The log shows numbered entries with their actors.
  Rewinding strikes the entries after the chosen line. Cmd+Z and the undo button
  undo the viewer's latest action. Cmd+Shift+D undoes the viewer's latest draw.
  When later entries block an undo, the log opens and highlights them. Either
  player can undo a batch from its line or rewind from any line.
- **Manual table pile viewers.** The existing pile browser can be searched,
  grouped by card type, and sorted by name or mana value. The other player sees
  how many cards are lifted from a library during a look. Closing a full library
  search offers Shuffle and Don't shuffle, with Shuffle highlighted.
- **Manual table prompts.** Numbers, text and power/toughness are entered in the
  lower-right action dock. The field starts selected, and numeric entries have a
  step down and a step up. A sign changes the current value where one exists.
  The button says what it will do, such as Draw 3. Return confirms and Escape
  cancels.
- **Manual table prompts.** A guided choice on the manual table uses the same
  sorting tray or list as an engine game. The seat answering it sees the cards
  or choices. Across the table a library sort lifts only a packet of cards,
  which returns when the tray closes.
- **Manual table turn controls.** The step track lights the current step beside
  the active player's life total. Clicking an icon sets the phase. Clicking the
  lit Untap or Draw icon on your turn also performs that action. Cleanup selects
  End step. The Next button names the following phase and advances to it,
  wrapping to Untap. The Next turn command passes the turn.
- **Manual table: a click acts.** Click to tap or untap a permanent, play a
  card, resolve a stack entry, draw from the library, or open a graveyard or
  exile viewer. Shift-click plays face down. Click a life total to edit it in
  the number prompt. Click a mana symbol or a player counter to add one, or
  right-click to remove one. On phones, the mana total beside the life orb opens
  a sheet. Tap a symbol or counter to add one, or its minus button to remove
  one. The press shows immediately. A refused action shakes what was clicked.
- **Manual table: drawing and removing arrows.** Right-drag from a card to a
  card or life total to draw an arrow. A selected source draws an arrow from
  each selected card. A hand card plays first. A command that asks for a target
  starts the same aim and a click chooses the target. Escape cancels the aim.
  Right-click a drawn arrow to remove it, or use Cmd+R to remove all the arrows
  you drew.
- **Nothing overlaps.** The hand, the stack and their indicators never cover a
  control or each other. No layer of a library, graveyard or exile pile covers a
  card in play, for either seat, however long a row grows. The opponent's piles
  keep the band above their back row to themselves (by-biv, by-krxg).
- **Playground dock.** In a tools build, while a card's playground example is
  played, a button at the table's top edge, right of the log toggle, names the
  card, the example and its place among the card's examples. It opens a list of
  the examples, the one played now selected, with Back last. Choosing one ends
  the game and starts it. On the desktop \] and \[ start the next and the
  previous example, wrapping around, and R starts the current one again.
- **Proposal panel.** Turn upkeep and combat show the suggested changes with one
  checkbox per line and a mark on each affected card. Apply commits the checked
  lines as one undoable batch. The panel shares the log column on desktop and
  has its own strip on the phone.
- **Quitting from a manual table.** On the desktop, the Quit shortcut asks
  whether to leave the table and quit Vellum. Cancel keeps the table open.
- **Selection rectangle.** On a manual table, dragging from empty felt selects
  the cards the rectangle touches. Selected cards wear the gold selection mark.
  A summary beside the selected permanents gives their count, total power and
  total toughness.
- **Suggestions are sensible.** The suggested untap targets and the auto-pay
  sources are the ones a player would pick (by-svq, by-ufmq).
- **The opponent's choice of top or bottom.** When the opponent puts a card on
  the top or the bottom of their library by their own choice (Subtlety's "their
  choice of the top or bottom"), a pill beside that library reads "Top" or
  "Bottom" as the card goes there, and fades as a scry's pill does. Your own
  choice gets none. Arena shows no words: the card only goes to the library
  (iRr-GeSF0lI 1:01:07.5) (by-6dw5).
- **Undo.** Every answer can be undone, across turns and prompts, the cast and
  its payment together (by-2ml, by-96t, by-pwe).
- **Updating the app.** The Amethyst menu and lobby reserve a line inside the
  card for the spinner and "Updating". About shows the running version. A
  failure takes priority over the update line. The original Start and lobby show
  the spinner in the bottom right corner on desktop and in a separate band on
  the phone. The app switches versions when Start has no sheet, game or
  connected table. It then shows "Updated to v412" with the new release number
  for ten seconds. Matches and sheets never show update notices.
- **Why a click is refused.** An illegal click shows its reason at the permanent
  that forbids it (by-l2ez).

## Not seen in Arena

Built from motions and shapes Vellum already has. Arena has these, but the
recordings do not show them.

- **A battlefield row that scrolls.** A row with more cards than fit with a
  strip of each uncovered shows as many as fit and scrolls one group for each
  notch of the wheel or 48 points of a sideways drag. It shows no count of the
  cards off its ends: a row shrinks its cards far enough that it scrolls only on
  a board far larger than any game reaches. On the landscape layout a crowded
  row collapses into one pile instead ("A crowded row on the landscape layout").
- **A card turning face up.** A face-down permanent turning face up enlarges in
  place and flips; one leaving reveals its face during its flight, and one that
  leaves for a hand or a library, where no face shows, joins the Revealed Cards
  as it goes. Nothing turns face up in the recordings, and one face-down card is
  seen leaving (by-5hcb, by-thod). Killed, Arena's face-down card dissolves as a
  card back and a "Revealed Cards" panel then shows its face at the top left
  (I3Te0m1bBFw 29:42.9).
- **A condition that allows an extra mode.** Flame of Anor uses the modal card
  chooser. With a Wizard, the first pick adds a thumbnail of the chosen mode and
  makes Done available. Done advances to targeting with that mode. Picking a
  second mode advances to targeting with both. Without a Wizard, choosing one
  mode advances to targeting.
- **A cost paid as a spell resolves.** Mana streaks from its sources into the
  resolving spell or ability, as into a spell being cast. No such payment is
  seen.
- **A creature put onto the battlefield until the end step.** A creature that
  Sneak Attack puts onto the battlefield, and that is sacrificed at the
  beginning of the next end step, carries no mark of it. It arrives as any
  creature put onto the battlefield from the hand does, and the sacrifice shows
  as any other sacrifice. Living weapon is the same: the Germ arrives and the
  Equipment attaches as "Equipment" says. In the recordings both Sneak Attack
  games ended in concessions before an end step.
- **A crowded row on the landscape layout.** On the landscape layout, a
  battlefield row whose cards do not fit at its smallest size stands as one pile
  where its first card would stand, with its stacked edge, no count, and the
  eligible mark if any card of it is eligible. Pressing the pile opens the
  viewer, headed with the row's name ("Lands", "Opponent's Creatures"), which
  lists the row's cards; pressing one there does what pressing it on the table
  does. The viewer closes when dismissed or when the prompt it was opened under
  ends. Cards fly to the pile and fan back out with the motions a row already
  has. Arena's recordings show no row this crowded.
- **A draw that does not happen.** A draw that a rule stops, such as an
  opponent's second card in a turn under Narset, Parter of Veils, shows nothing:
  only the cards really drawn fly to the hand, and the effect goes on. Arena's
  recordings show Narset's static ability stop no draw.
- **A dungeon.** A dungeon in a player's command zone gets a plate in the place
  of their designation badges, after their emblems. The plate shows the
  dungeon's card and, beside it, the number of the room their venture marker is
  on, from the top, as a Roman numeral on the gold plate a Saga's current
  chapter wears. The plate's tip shows that room's name on the same gold over
  the card at full size. A venture that can enter several dungeons opens "Choose
  a dungeon" in the existing modes chooser, with an option for each dungeon that
  shows its card and is named with how many rooms its venture marker passes
  through to complete it, such as "Tomb of Annihilation (3–4 rooms)". A venture
  into a room that leads to more than one asks "Choose a room" in the same
  chooser, each option the dungeon's card with the room's name over it, as a
  modal spell's tier wears its cost. Where the cards would be too small for the
  room's name at the least readable size, as on a landscape phone, each option
  is instead a line of the room's name and text. A room's ability goes on the
  stack as the dungeon's card wearing a plate with the room's name and text. A
  completed dungeon's plate fades out as the dungeon leaves, and the inspection
  of its owner's life total then lists how many dungeons they have completed and
  their names, such as "1 dungeon completed: Tomb of Annihilation", so a player
  can see whether Acererak the Archlich will still return to hand. No recording
  shows a dungeon, a venture or Caves of Chaos Adventurer.
- **A free mulligan.** In a shared-deck game, when a player's opening hand
  qualifies before a regular mulligan, the mode mulligan prompt shows "Free
  Mulligan" in place of "Mulligan" above the primary "Keep 7" button. Taking it
  reveals the hand to the opponent in the Revealed Cards pile (showcase), and
  the faces leave the pile as the hand goes back into the shared library with
  the mulligan's motion and a new seven-card hand is dealt, so the old hand is
  not left face up beside the new one. While the player who took it waits for
  the other player to declare, the other player's opening shows "Your opponent
  has taken a free mulligan" under the title, where Arena's opening says "Your
  opponent has taken 1 mulligan and may take another", so the revealed hand
  reads as the mulligan's reveal and not as hidden information shown by mistake.
- **A hand ability that puts a land onto the battlefield.** A land with an
  ability that puts it from the hand onto the battlefield, such as Talon Gates
  of Madara's {4}, is pressed in the hand as any card with two legal plays is:
  when Play Land and the ability are both legal, it opens the existing "Choose
  One" chooser listing them, and when only one is legal it is done directly.
  While the ability is on the stack the card stays in its owner's hand, shown
  face up to the other seat as a revealed card, and on resolution it flies from
  the hand onto the battlefield as a land play does. The card's enters ability
  that phases out up to one target creature uses the existing "up to one" target
  prompt and the phased-out look. No recording shows a land with a hand ability.
- **A hand in two rows.** In the client, a hand with more cards than one fan
  across the window holds with a strip of each uncovered, such as 60 cards, is
  laid in two or more fans, one behind and above the other, in hand order from
  the back fan to the front. Each card keeps a strip to press, and raises under
  the pointer as in one fan. Arena's recordings show no hand that large.
- **A land that is always a creature.** A land whose printed types include
  creature, such as Dryad Arbor, stands in the creatures' row from the moment it
  enters, with its power and toughness in its lower-right corner, and shows
  summoning sickness as any creature does. It is placed by the rule for an
  animated land ("A land that is a creature"), with no mark of its own.
- **A land-count cast restriction and a free-spell counter.** An opposing
  noncreature spell that exceeds Lavinia, Azorius Renegade's land limit cannot
  be cast. If the opponent casts a spell without spending mana, both players see
  Lavinia's trigger on the stack and the spell moves to the graveyard when
  countered. The recording \_R14oAqrau4 shows Lavinia at 1:56.5, with neither
  ability in play.
- **A line under the bug report's description.** The bug report sheet shows
  "Sends this report to Vellum's developer." under the description field, in the
  sheet's hint type, because filing the report sends it whatever the analytics
  switches say. Arena's recordings show no bug report sheet.
- **A linked exile returning.** The exiled card returns as its source departs,
  moving with it. No exiling permanent is seen leaving with its card returning
  (by-esr2).
- **A modal blast that can target any color.** Pyroblast uses the modal chooser
  and the usual target prompts. It can target a spell or permanent of any color.
  On resolution it counters a blue spell or destroys a blue permanent with the
  existing animations.
- **A modal blast that targets only blue.** Red Elemental Blast uses the modal
  chooser with the counter and destroy modes available according to which blue
  targets are present. It uses the usual target prompts and counter or destroy
  animations.
- **A monstrous permanent.** A permanent that has become monstrous wears a
  claw-marks badge in its top-left corner, beside the lock when it has one, for
  as long as it stays on the battlefield, even after it loses its abilities. The
  badge is the corner badge the lock, the adventure book and the warp mark use.
  No monstrosity card is in the recordings.
- **A payment for each creature at upkeep.** Where a permanent grants every
  creature "At the beginning of your upkeep, destroy this creature unless you
  pay {1}.", each creature's trigger goes on the stack; the controller's
  triggers that are alike still ask "Order Triggers" as Arena does for alike
  Necropotence triggers. As each resolves, "Pay {1}." answered "Pay {1}" or
  "Decline" is asked with the creature it is for shown in the tray, as other
  questions about a card show it. A creature whose payment is declined or cannot
  be made is destroyed, and the other seat watches the payments and the
  destroyed creatures without being asked. Each creature's inspector adds the
  granted ability's words under its face. Arena's recordings of Static Prison
  ("sacrifice this enchantment unless you pay {E}") show only the opponent's
  trigger resolving, so how Arena asks its controller is not seen.
- **A payment owed at upkeep.** A delayed trigger created as a spell resolves
  waits as its own ability on the stack at the beginning of its controller's
  next upkeep. Its controller is asked "Pay {cost}." with Pay and Decline, and
  the opponent sees the ability and then the result. A player who cannot pay is
  not asked, and the loss shows as any loss does. Arena's recording of an
  opponent's Pact of Negation shows the trigger on the stack but not the payment
  question.
- **A permanent changing sides.** It flies across the battlefield to its new
  controller's row. Seen only before and after its move (0VsYGs88NXA 27:39.5,
  gIhJjyoJ0_M 53:21.5).
- **A permanent's chosen value.** A value chosen as a permanent entered (a
  color, a creature type, a card name) shows on the permanent on one line, as a
  manual card's note does. Its inspection panel says "Chosen:" and the value.
- **A process the player may repeat.** Each revealed card goes to both seats as
  it moves to the hand, and the life total falls with it. Between cards the
  player is asked "Repeat?" with Stop and Repeat, over the table with the
  running life total showing. Arena's repeated processes (Grist, Grindstone)
  repeat on their own with no question, and no recording shows an optional
  repeat.
- **A resolved effect's script cue.** An affect step identifies the permanent
  and the resolving spell or ability. The cue itself takes no time.
- **A saved table that cannot be read.** In Multiplayer, the row explains why
  the table cannot be read in place of the Resume table button.
- **A spell that ends the turn.** When a resolving spell ends the turn, play
  goes on to the cleanup step with no banner of its own: the turn is cut short
  as any turn ends, and the spell goes to its owner's pile (a shared-deck game's
  shared exile pile) in the move it would make at any other time. Arena's
  recordings show no spell that ends the turn.
- **A target that moves.** An arrow or line ends before either of its ends
  moves, and an arrow is not drawn again at a card that changed zones while its
  spell or ability stays on the stack. No target is seen leaving in response
  (by-yfw, by-ad8, by-8uw, by-2wsl).
- **A token that leaves.** It dissolves in place like any permanent. No token
  leaving the battlefield is seen (by-1ug).
- **A trigger whose cost cannot be paid.** A triggered ability that does nothing
  unless its controller pays mana as it resolves ("you may pay {1}{C}. If you
  do, gain control of target creature") asks for no target while that player
  can't pay the cost with the mana they can make. The engine picks a legal
  target, the ability goes on the stack, and it resolves doing nothing, with no
  payment asked. With the mana to pay, the target and then the payment are
  asked. Full control asks for the target, and so does any game with a card that
  reacts to being targeted or to a crime. The recordings show only reflexive
  triggers of this kind ("When you do", such as Guide of Souls and Lich's
  Relic), which choose their target after the payment.
- **A turn-long combat damage prevention.** A creature that Maze of Ith has
  untapped keeps its place in the combat row, and wears a shield badge in its
  corner, the corner badge the lock and the monstrous claw marks use, until the
  turn ends, whichever step the ability was used in, including Combat Damage and
  End of Combat. Maze of Ith, the source, wears the same badge while the
  prevention lasts. No recording shows Maze of Ith.
- **About and Developer Tools.** About shows the build, credits and licenses in
  a scrolling menu page. Developer Tools opens the Gallery, offers Testing when
  recordings are available and exports bug reports when the player asks. A story
  opens in a fitted preview. Testing opens a recording before choosing a seat or
  starting playback. The playground lists examples for the card a player
  chooses. Back restores the previous list and its filter.
- **An ability with no source on the battlefield.** It emerges from the pile its
  source lies in, and appears on the stack when it has no source. No trigger
  from a graveyard is seen.
- **An Aura that takes control.** No Aura that gains control of what it enchants
  is in the recordings. Control Magic resolves as any Aura does: it flies from
  the stack to the creature and settles behind it in the creature's row. Then
  the creature slides, with the Aura, straight to its new controller's creature
  row, as a permanent changing sides does (Coveted Jewel, 0VsYGs88NXA 27:39.5).
  When the Aura leaves, the creature slides back the same way, after the spell
  that removed the Aura has gone.
- **An emblem.** Each emblem name a player has gets a plate in the place of
  their designation badges, after the monarch's when they hold it, running
  toward the middle of the table. The plate shows the emblem's card and "x2"
  when the player has two of that name. The plate's tip shows the card at full
  size, which prints the emblem's text. The abilities that make an emblem
  resolve on Arena's table and leave nothing beside the avatar or along the
  edge. Kaito's, Gideon's and Chandra's emblem abilities resolve from the stack
  and nothing appears on the table; Gideon's emblem shows only in the creatures'
  raised power and toughness (0VsYGs88NXA 57:06.5, UrGalw_f35w 29:49.5,
  SN9QFe2kM4Y 1:06:00.5).
- **An exile cost counted by card types.** A cost that exiles any number of
  cards from a graveyard with a number of card types among them, as Nethergoyf's
  escape, opens the graveyard chooser that Uro's escape opens, titled "Choose
  Cards", with the types counted so far as the line under it, "Card types 3/4",
  as the inspector counts Delirium. "Submit" stays dim until the cards picked
  have the types asked for. Until then a card that adds no type the picked cards
  lack is outlined as one that cannot be picked, because the engine takes the
  cards from the bottom up and offers a card that adds no type only after the
  types are met. Once they are met, any other card above may still be picked,
  and "Cancel" takes the cost back. No recording shows a cost counted by card
  types. Uro's escape opens a chooser of graveyard cards with "Choose 5" and a
  count on Submit, which this one is built from, and Delirium's count in the
  card preview is the model for the line (krskVfn2v5Q 40:37.0, 3SEgIYXJgdQ
  36:25.5).
- **An independent non-targeted choice mark.** The open sacrifice prompt in
  SswBO8aOOgc 46:22–46:37 shows eligibility outlines, but does not distinguish
  an independent looping choice mark from ordinary selection feedback. Vellum
  keeps its chooser marks.
- **An optional mana payment during resolution.** A resolving ability that
  offers a mana payment asks "Pay {cost}?" with "Pay {cost}" and "Decline" in
  the existing yes-or-no prompt. Accepting continues to mana payment when the
  player needs to activate mana abilities.
- **Arranging a melded or merged permanent's cards.** When a melded or merged
  permanent is put into its owner's graveyard or library, the owner picks its
  cards one at a time, the bottom one first, in the ordinary pick prompt:
  "Choose the bottom card." The last card left goes on top. The recordings show
  no such move.
- **Artifact ability restrictions and spell cost modifiers.** Collector Ouphe
  and Null Rod use the usual handling of activated abilities a rule forbids.
  Damping Sphere uses the existing display of the spell’s current cost and the
  usual mana produced during payment.
- **Auto Tap on a manual table.** When Auto Tap is on, holding a single spell
  from your hand over your battlefield or the stack gives its payment sources
  the suggested mark. The casting player sees these marks until the spell is
  released, the drag is canceled, or the pointer leaves the cast area. On
  release the spell flies to the stack and both players see the selected sources
  tap and send their mana into it.
- **Banding.** When an attacker can start or join a band, the choice uses the
  existing option buttons. Attacking bands carry no extra mark on the table.
  Assign Damage uses the number control to assign a share to each creature in
  turn.
- **Batched stack entries.** When a stack entry represents more than one
  identical copy of a spell or triggered ability, its card on the stack wears
  the same `×N` badge as a battlefield pile, and the stack count badge above the
  stack sums the full count across every entry.
- **Cards a look returns.** Cards a look puts back into a library fly straight
  to it. The opponent's look at the top of their library that is not a scry
  lifts nothing: while they choose, their library lies as it was; each card it
  takes drops from the library into the table, deepest half way, and rises into
  their hand; the rest are never seen to move (Arena's Stock Up, 3sEoP_s4DQE
  46:04.0, 0VsYGs88NXA 1:13:06.3, WCknTZNbraE 1:22:28.2). Your own look's cards
  put back are not filmed (by-ubgt, by-o5fn).
- **Cards leaving a graveyard.** A card returned to your hand flies there from
  its pile. That return is not seen in the recordings. A card returned to the
  opponent's hand swings up to a readable apex beside the stack before gliding
  to their hand (jD7VqaT8VC8 46:23.2).
- **Cards moving to and from the shared piles.** A card drawn, milled, put back
  or looked at in a shared-deck game uses the `fly` and `lift` motions a
  per-player game uses, starting or ending at the shared pile. A draw rises off
  the shared library and comes down to where the drawing player's draw ends: the
  viewer's beside the stack, the opponent's into their hand. A milled card
  crosses the table from the shared library to the shared graveyard on the same
  rising path as a per-player mill. The cards a player looks at lie beside the
  shared library, toward the middle of the table and half a card toward that
  player.
- **Cards under a merged permanent.** The other cards of a merged permanent
  (mutate) peek out from under it, as cards a permanent holds in exile do.
  Clicking one opens them all to read.
- **Carrying a card between piles with the keys.** In a split of two piles, such
  as a scry's top and bottom, Return on the focused card picks it up and it
  lifts as a dragged card does. Left and right carry it to the end of another
  pile that is not closed, Return drops it there as letting go of a drag does,
  and Escape puts it back. A change to the prompt puts it back too. On the
  manual table, Return on a holdable card picks it up the same way, moves carry
  it among the zones the table lets it land in, Return drops it there, and
  Escape puts it back. On a card in your hand on the game screen, Return plays
  it as a click does.
- **Casting free by a rule.** A spell cast without paying its mana cost because
  a rule allows it, as Omniscience does for the spells in its controller's hand,
  is cast from the same click as any other: the click on the card casts it, and
  the spell goes on the stack with no payment step, where paying could change
  nothing because its cost has no {X} and it reads nothing about the mana spent
  on it (converge). Where paying could matter, the card opens the chooser of
  "Choosing how to cast", and the free way has "Cast With" over "Alternate
  Cost", as an alternative cost of the card does. The opponent sees an ordinary
  cast: Arena's recording of Omniscience shows the free spells on the stack like
  any other (hLEgbzXzmhM 22:13, 22:32), with no prompt and no cost on the card,
  and does not show the casting player's own prompt.
- **Casting while searching a library.** When a library search offers a spell to
  cast, the candidate buttons offer the cast alongside the cards the search can
  find and Done. After the cast, the search continues.
- **Choosing a companion before the game.** Before the opening hands are drawn,
  a player whose deck fulfills a sideboard card's companion condition gets the
  sideboard catalog titled Choose Companion, listing each card they may reveal.
  Done reveals none. Arena reveals a companion without asking.
- **Choosing a replacement effect.** When a draw could be replaced by dredge,
  the player picks the card to dredge, or declines and draws, with the pick
  prompt Vellum uses for choosing up to a number of cards. The title reads
  Choose an effect to apply, and its Decline button lets the draw happen. No
  card on Arena has dredge (by-bajq.3.2).
- **Choosing a sideboard card during a game.** The catalog shows eligible card
  names to the player making the choice. Done leaves every card in the
  sideboard. The chosen card is revealed and appears in its owner's hand.
- **Choosing among cards drawn this turn.** Sylvan Library's choice of two cards
  in your hand drawn this turn opens over the hand under "Choose Two": the cards
  drawn this turn are outlined as eligible and "Submit" counts the picks. Then
  each chosen card in turn is held up over the shaded table under "Pay 4 life?",
  answered "Pay 4 Life", which keeps it, or "Put on Top", which puts it back on
  top of your library. The other player sees the trigger on the stack with its
  line to its controller, the drawn cards arrive in their hand face down, a card
  put back flies face down to their library, and their life total falls by what
  they paid. Arena's recordings show only the opponent's Sylvan Library, whose
  questions are not on the other player's screen. The opponent's Sylvan Library
  trigger stands at the right edge with a line curving to its controller's
  avatar; the streamer sees no question while the opponent answers (pE4XSNi-nZc
  46:22.5, pE4XSNi-nZc 47:47.0, pE4XSNi-nZc 50:06.0).
- **Choosing cards to splice.** As a spell is cast, the caster picks cards to
  splice onto it from their hand in the pick prompt, headed "Splice" over
  "Choose cards to splice", with "Done" to cast with those picked or none. Each
  card picked is revealed to the opponent with the existing reveal. The
  recordings show splice only as text and Through the Breach cast without a
  splice.
- **Choosing the deck.** The New Game screen chooses each player's deck from a
  dropdown: Your Deck on the left and Opponent's Deck on the right, each a
  button showing the chosen deck that opens the list of decks under it, with the
  menu's look and a check mark on the chosen one. Both lists start with Random,
  a constructed deck the game's seed picks, so a seed replays the same decks.
  The opponent's list has only constructed decks and starts on Random. The
  Dandân deck is one library both players draw from, so choosing it hides the
  opponent's dropdown and leaves its place empty. The subtitle names the decks,
  as "Dimir Hogaak vs. Random", or the shared deck's own subtitle. On a phone
  the dropdowns stand side by side in the row of the sound button. A press
  outside an open list, or Escape, closes it. Arena's play screen has no
  equivalent.
- **Choosing what an entering attacker attacks.** A creature that enters
  attacking a player or planeswalker its controller chooses gets an explicit
  choice of what it attacks, and its line stays drawn throughout (by-l26,
  by-y3sp).
- **Colourblind indicators.** Colourblind indicators are off by default so the
  default look matches Arena. When on, the table switches to a colourblind-safe
  palette that uses blue where the default uses green for a friendly target and
  orange where it uses red for an opposing target. A target arrow from you is a
  solid line and one from the opponent is dashed with a double-chevron head; a
  targeted card's outline matches its arrow, solid for your target and dashed
  for the opponent's. A selected card or life orb has two concentric outlines,
  while a creature that can attack and a card that can be played each have one
  outline. The number on a +1/+1 counter's disc has a plus sign and the number
  on a -1/-1 counter's disc a minus sign. On a creature's power/toughness
  plaque, a raised number has a bar above it and a lowered or damaged number has
  a bar below it.
- **Commander format and opponent count in Single Player.** Single Player offers
  Constructed and Commander. Commander lists the available decks in one
  dropdown. The Opponents buttons let you choose one to five opponents, with
  three selected by default. Start seats you and that many AI players, each
  playing another Commander deck. Arena has no free-for-all multiplayer, so the
  recordings show no such controls.
- **Compact formatting for large quantities.** Quantities below 10,000 are shown
  as exact integers. Larger values on battlefield pile badges, batched stack
  badges, power/toughness plaques, counter discs, life totals, life-change
  callouts, floating mana pools, and the stack count badge use compact `K`, `M`,
  `B`, `T`, and `Q` suffixes (such as `10K`, `1.2M`, `3.4B`, `5.6T`, `9.2Q`) so
  64-bit numbers stay legible without clipping.
- **Controller play.** Desktop hosts support game controllers using a snapping
  focus highlight rather than a stick-driven cursor. The d-pad and left stick
  move focus, the bottom face button confirms, the right face button cancels,
  the left face button inspects, the top face button triggers the primary
  action, the shoulders cycle groups, the right stick scrolls, the left trigger
  undoes, the right trigger holds full control while held, and Start opens
  Settings. Button prompts use Xbox positional names in the Input tab and are
  not drawn on the table. Arena has a few keyboard shortcuts and no controller
  support.
- **Controlling another player.** While the viewer controls the opponent's turn,
  each decision they make for the opponent says "For opponent" before what it
  asks; a priority says only that.
- **Copies.** A permanent that is a copy shows the copied card's face with a
  "Copy" label where a token shows "Token" (the phone, which shows neither
  label, shows the copied card's scan). Its inspection panel names the card it
  really is. Reflection of Kiki-Jiki copies a Goblin Shaman token. The new token
  is drawn like the original; the dark overlay and curved arrow icon are on the
  tapped Reflection (Jid9FrYiQSs 12:39.5).
- **Creating X tokens and becoming the monarch.** Forth Eorlingas! uses the X
  control and the existing token creation animation. The monarch badge glides to
  its new holder using the same animation as other monarch changes. Both players
  see the change.
- **Cumulative upkeep.** At the controller's upkeep the permanent gets an age
  counter, shown by the counter badge with its number, and one question asks for
  the whole cost: "Pay {count} life?" answered "Pay {count} Life" or "Decline"
  for a life cost, "Pay {cost}." for mana, with the permanent shown in the tray.
  The count is the cost multiplied by the age counters, so a second upkeep of
  Glacial Chasm asks for 4 life. A decline sacrifices the permanent with the
  sacrifice animation. Arena's recordings have no cumulative upkeep.
- **Cycling by sacrificing a land.** Edge of Autumn cycles from the hand. When
  several lands can pay the cycling cost, the sacrifice prompt highlights the
  eligible lands. The land and the discarded card go to the graveyard as the
  cycling ability goes onto the stack. The draw follows when the ability
  resolves.
- **Cycling for life and Swampwalk.** Cycling Street Wraith from the hand pays 2
  life and discards it before the ability resolves and draws a card. On the
  battlefield its inspector shows Swampwalk. If the defender controls a Swamp,
  creatures are ineligible to block Street Wraith.
- **Cycling while a land play is available.** A land that can either be played
  or cycled opens "Choose One". In the recordings Triomes cycle straight to the
  stack. Whether the land could still be played is unknown (by-lzl, by-9fb).
  Arena shows no chooser before these cycles (RwKoGGUmw2k 19:23.5, WQiYBv23buw
  45:29.5).
- **Dealing a fair game.** In Single Player, Advanced shows Seed and Fair deal.
  If the seed is invalid, Advanced stays open and Start stays disabled until the
  player corrects or clears the field. With Fair deal checked, Single Player
  shows "Dealing…" while the session judges candidate deals. The game opens when
  its first view arrives. Arena has no fair deal.
- **Delve and convoke when mana cannot be spent.** Hogaak, Arisen Necropolis
  appears at the right end of the hand fan with the castable graveyard effect.
  Casting it opens Delve for the generic cost, then Tap creatures to Convoke for
  any remaining cost. The player selects eligible creatures and the last
  required pick completes payment. The prompt has no Auto Pay button because the
  spell cannot be paid with mana.
- **Exiling a red or black permanent.** Celestial Purge uses the standard
  battlefield targeting prompt. Only eligible red and black permanents can be
  picked. Both players see the target move to exile on resolution.
- **Flashback with a cost that is not mana.** A card with flashback in the
  graveyard lies at the right end of the hand fan as a castable graveyard card.
  When a cast chooser opens, its caption says "Cast With" over "Flashback" and
  the cost in words when it is not mana. After targets are chosen, the sacrifice
  cost opens "Sacrifice a creature." or "Sacrifice three creatures." with
  "Cancel" and a counting "Submit". As the spell resolves, it is exiled from the
  stack.
- **Focus highlight.** While keyboard or controller navigation is active, one
  focus highlight is shown on the current target: a focused card uses its
  existing focused state, and every flat control (text buttons, sliders,
  toggles, tabs, list rows, icon buttons, and menu rows) uses the same focus
  ring. Moving the mouse hides the focus highlight and returns hover behavior to
  the pointer. Arena has a few keyboard shortcuts and no controller support.
- **Focus highlight on table targets.** While keyboard or controller navigation
  is in use, the focused card, stack ability or pile wears the hover-colored
  outline ring, and a focused player wears the hover-colored highlight on their
  life orb. Moving the mouse or touching the screen hides the highlight.
- **Font scale.** Font scale offers 100%, 115%, 130% and 150% (100% by default).
  It scales interface text and lets rows, buttons and press targets grow with
  their text, while the text on cards that Vellum draws itself stays unscaled.
- **FPS monitor.** Settings can show a read-only panel at the top left of the
  native client. It reports current FPS, the lowest frame rate implied by a
  frame gap in the last minute, the app’s target, the display link’s rate when
  available, and the graphics tier being drawn, Enhanced or Baseline, in the
  settings sheet’s words. When the renderer cannot draw Enhanced, Settings
  disables the choice and shows "Enhanced unavailable".
- **Hand cards put on the bottom.** The split prompt is headed "Put cards on the
  bottom." The player orders any cards they put on the bottom and can press Done
  with all their cards in hand. The opponent resolves the spell and draws cards.
  Their choice is hidden (kvVLJ_cS_KE 21:54.5).
- **Input tab.** The Settings sheet includes an Input tab listing every action
  in two columns, Keyboard and Controller. Choosing a cell waits for the next
  key chord or controller button and stores the override, warns before taking
  over a binding already used in the same context, and offers Reset to restore
  defaults. Arena has a few keyboard shortcuts and no controller support.
- **Inspecting a face-down manual card.** The table shows a card back. Pointing
  at the card opens a face preview only if the viewer knows the card's identity.
- **Jumping between groups.** Tab and Shift+Tab (or the controller shoulder
  buttons) cycle focus between groups on the table and at the screen edge, and
  keys 1 through 5 jump directly to the player's hand, the player's battlefield,
  the stack, the opponent's battlefield, and the players. Arena has a few
  keyboard shortcuts and no controller support.
- **Keep one permanent by type.** Choose on the battlefield, one category at a
  time. The prompt names the types, as in "Choose an artifact to keep." and
  "Choose a creature or a planeswalker to keep." Confirm each pick with "Submit
  1".
- **Known cards in a library.** A known top card shows face up on its library.
  Clicking a library opens its browser, headed "Library" (or "Opponent's
  Library") and "N Cards": every card in library order, top first, each known
  card face up at its place and the rest as backs. No known card in the
  opponent's library is seen (by-nva, by-9es, by-dxx4). The player's own library
  stays a card back after their tutor puts a card on top, and after a look. Its
  "Library" browser ("9 Cards") lists the cards top first in a row, three
  unknown ones as backs and then the known ones face up (SN9QFe2kM4Y 38:16.5,
  gIhJjyoJ0_M 29:48, SswBO8aOOgc 20:15, TbrYIs2juCw 35:43.0).
- **Looking at the table during a prompt on a phone.** The browser toggle sits
  beside the menu in the opponent's strip, with a 40-point touch target. The
  desktop recordings do not show where the phone puts it or how a browser's
  existing picks look on the exposed table. Vellum keeps the picks in the
  browser.
- **Mana from a card in hand.** A card in hand that can be exiled for mana, such
  as Simian Spirit Guide, is a payment source marked as Auto Pay marks any
  source. As its mana pays, the card flies to exile as a card exiled from hand
  as a cost does, and the mana streaks to the spell as a land's does. No
  recording shows a card paying mana from hand.
- **Miracle.** The first card a player draws in a turn, if it has miracle, is
  held up in the tray as it is drawn, over the yes-or-no "Reveal for miracle?"
  answered "Take Action" or "Decline". On yes it is revealed to both seats, as
  "The Revealed Cards between reveals" shows a revealed card, and its trigger
  goes on the stack. As the trigger resolves, "Cast that card?" shows the card
  as the ways chooser does, with "Cast With" over "Miracle" and its cost, and
  "Decline" in the bar. On no it joins the hand as any drawn card does, and the
  opponent sees an ordinary draw.
- **Mutating over or under.** As a mutating creature spell resolves, its
  controller is asked as a top-or-bottom choice is, under the spell's name:
  "Over or Under?" with OVER and UNDER. The recordings show only the opponent
  mutating, never the choice. A card under a merged permanent is in the merged
  zone and is not drawn on the table.
- **Notes on manual cards.** A card shows its table note on one line, with an
  ellipsis when it runs out of room. Its inspection panel shows the full note.
- **Opponents on a phone in a game of more than two.** The bottom half of the
  table is your board and the top half one opponent's. A strip of badges above
  it holds one badge per opponent in turn order, with their life, their hand
  size and the commander damage they have dealt you. The shown opponent's badge
  is highlighted, and the active player's has a gold ring. Tapping a badge, or
  swiping across the top half, shows another opponent. The top half moves by
  itself to an opponent who begins their turn, attacks you, or puts a spell or
  ability that targets you or your permanents on the stack. It stays put while
  you answer a prompt, and for the rest of a turn in which you chose an opponent
  yourself. An arrow to a card of an opponent not shown ends at their badge, and
  a badge is a player target.
- **Paying both distinct kicker costs.** When the caster can pay both kickers,
  the fourth face in the casting chooser puts both Kicker captions and their own
  mana costs under one Cast With heading. On the stack the spell has one Kicker
  marker.
- **Paying from a large counter balance.** Above 128 counters, the counter
  payment stepper also offers five-counter steps. The single steps can reach
  every amount up to the balance.
- **Paying with permanents.** For crew, the question is "Tap any number of other
  creatures you control with total power {count} or more." Cancel takes back the
  activation. Submit counts the selected creatures' power. Waterbend, convoke
  and crew share the rest of the payment controls. Start with no payment
  highlights. Hover over Auto Pay on desktop or long-press it on mobile to see
  which permanents Vellum would use. Click or tap the button to accept. To pay
  manually, click or tap each permanent you want to contribute. For a
  three-creature Convoke, pick A, B and D directly even if Auto Pay would use A,
  B and C. After each manual pick, recalculate the proposal for the remaining
  cost and keep the player's picks. Let the player finish manually or accept
  Auto Pay for the remainder, and stop taking picks once the cost is covered. A
  question whose yes pays a cost at once (pay {1}, or the spell is countered)
  shows what that button would tap the same way, on hover or a long press, and
  nothing before. Arena documents the preview and acceptance gestures in its
  [May 23, 2019 patch notes](https://devtrackers.gg/magic-arena/p/3e5941f1-may-23-0-15-00-00-patch-notes).
  A selected permanent turns and carries a tap mark, and an outline means one
  thing at a time: at rest every permanent that can pay wears the outline of
  what may be picked, and while Auto Pay shows its proposal those it would tap
  alone show, in their ring. Once a pick has paid part of the cost, the prompt
  says after what it asks how much is still to pay (by-1y4, by-uld, by-4hjm,
  by-z973, by-szrn, by-uq8, by-x45, by-hmfq, by-tyf). Crew shows Cancel and
  Submit. Selecting one 2/2 changes Submit 0 to Submit 2. Selecting a second
  changes it to Submit 4. The heading stays fixed. The chosen creature gains an
  outline and taps when submitted (bJQDi6NIrZA 54:40.0, RwKoGGUmw2k 23:09.0,
  RwKoGGUmw2k 23:09.5).
- **Permanents entering together.** When permanents a player controls enter the
  battlefield at the same time and the order of their timestamps could change
  what their abilities do, the player picks them one at a time, earliest first,
  in the ordinary pick prompt: "Choose which enters first." Arena orders them
  without asking, as far as the recordings show.
- **Phased-out permanents.** A phased-out permanent stays where it lay, faded.
  It is never offered as a candidate, and its inspection panel says "Phased
  out".
- **Pick-up mode.** Pressing Confirm on a card or item that must be dragged to a
  destination picks it up, lifting it as a drag does; directional moves then
  step only among valid drop targets, Confirm drops it, and Cancel puts it back.
  When arranging cards inside one pile or row, Confirm picks a card up, Left and
  Right move it one place, and Confirm sets it down. Arena has a few keyboard
  shortcuts and no controller support.
- **Playing a Plains Mountain.** Plateau enters through the ordinary land play
  animation. Its white and red mana abilities use the normal mana controls and
  payment animation.
- **Reduced motion.** Reduce motion offers System (the default), On and Off,
  where System follows the operating system's reduce-motion preference. When
  reduced motion is on, looping and ambient effects hold still, one-shot effects
  (bursts, flares and particles) are not played while their sounds still play,
  and moving objects travel at the faster reduced script clock rate. Sheets,
  menus and screens appear and go with no transition, hover and press easing
  completes at once, and camera moves cut to their end.
- **Restricted mana.** Mana that may be spent only on some things, such as
  Eldrazi Temple's second ability, shows nothing apart from other mana: the land
  bursts and streaks as any land does, and Auto Pay and the payment never offer
  it for a spell it may not pay for. No recording shows restricted mana in a
  pool or a payment.
- **Revealing a search result put on top.** Personal Tutor uses the filtered
  library browser. The chosen sorcery is revealed to the opponent and becomes
  the known top card after the library is shuffled.
- **Settings explanations.** A settings row with an explanation has an
  information button. Pressing it shows or hides a short line beneath the row;
  the button accepts pointer, touch and keyboard input.
- **Settings input bindings.** The Input tab groups actions by where they apply
  and shows each action's current keyboard and controller bindings in a
  scrolling list. Each binding has its own button, and Reset is at the end.
- **Settings sheet.** The tab row (Gameplay, Graphics, Audio, Input), the (i)
  explanation line under a setting and the Input tab are Vellum's own. Arena's
  Graphics, Audio and Account screens are never opened in the recordings, so the
  remaining settings and their defaults are composed from Vellum's controls:
  Language, Send crash reports and Send gameplay logs on Gameplay; Quality Level
  (Automatic, Baseline, Enhanced), FPS Limit (Display, 60, 30), Full Screen
  (Full screen, Windowed), Resolution, Font Scale, Reduce Motion, Colourblind
  indicators and FPS monitor on Graphics; Master, Music, Effects, Mute and Mute
  in background on Audio.
- **Shadow in combat.** When a creature with shadow attacks, the blocker prompt
  highlights eligible creatures with shadow. Inspecting a creature with shadow
  shows its reminder text in the card inspector. Arena shows the Shadow reminder
  when inspecting Dauthi Voidwalker. The recorded hover does not show a blocker
  declaration (RwKoGGUmw2k 32:07.0).
- **Shared piles.** A shared-deck table draws one shared library, one shared
  graveyard and one shared exile pile with the same card look, tilt and scale as
  per-player piles, placed from each profile's `shared_piles` data in one column
  at the table's left edge on every layout: the library on the seam between the
  two players' creature rows, the graveyard above it and the exile pile below
  it. The battlefield rows beside the column start right of it, and the phone's
  prompt pill keeps clear of it. The per-player pile places stay empty.
- **Special actions from the hand.** Pressing a hand card with plot, foretell or
  suspend opens the choice of ways to use it, as a card with two ways to cast
  does: its cast face as a card, dimmed when it cannot be cast now, beside one
  card for each special action captioned "Plot", "Foretell" or "Suspend" as
  Boseiju's ability is captioned "Channel". Choosing one pays its cost, exiles
  the card at once and leaves priority with its player. No recording shows a
  special action taken from the hand.
- **Taking back one mode.** The recordings only show cancelling the whole cast.
  Cancel discards the picks and returns the spell to hand.
- **Text-changed cards.** A spell or permanent whose text or type line was
  changed by a text-changing effect keeps its printed card's scan, unchanged, on
  the table and in the zoom view, and is never redrawn. It shows a "Text
  changed" tag on the table. Its new type line and rules text are shown outside
  the card: in the lines under the card in the inspector, and on the ability
  plate of any ability it puts on the stack.
- **Thassa's Oracle's look.** A look at the top cards of a library that may put
  one back on top and sends the rest to the bottom in a random order uses the
  look-and-take screen Vellum has: the cards fanned over the shaded table under
  "Put one of them on top of your library?", answered by "Submit" with the count
  or "Decline". The random order of the rest asks nothing. The recordings show
  Thassa's Oracle only when it wins at once, with no look on screen (XQi0k3X_Zu0
  15:08.0, Qrd11-wXZrk 26:57.5).
- **The Analytics prompt.** Before the opening hand of the first match an
  install plays, a panel over the shaded table asks "Is it ok if we collect
  anonymized crash reports and gameplay logs in order to help with debugging?
  You can change this at any time in the Settings." under the title "Analytics",
  with No and Yes side by side. The opening hand and mulligan controls appear
  after either answer, and the panel never opens again. The words are the
  owner's. It is built from the settings panel and its buttons.
- **The build at the Settings sheet's foot.** The foot of the Settings sheet
  ends with one line of small, dim text holding the first seven characters of
  the commit the app was built from, with no label. A build whose commit is
  unknown shows nothing.
- **The companion action button.** The player's companion line shows the
  three-mana cost. Press the line to inspect the card and open the action when
  the player can pay. The card flies from the line into the hand, then the line
  goes away. The player's companion also sits face up to the right of their hand
  with a three-mana badge. The player uses that card to take the action, then
  the card joins their hand. The companion line gives way to the player's
  ordinary title (\_IBqPx0gcag 5:05.0, \_IBqPx0gcag 5:07.0, WCknTZNbraE
  22:32.5).
- **The failure notice.** A failure stays visible until a player dismisses it or
  another failure replaces it. The Amethyst menu reserves space inside the card,
  where the player can press the message or its close button. During play a dark
  panel with a red rim sits at the top edge and has its own band on the phone.
  "The game stopped." offers Resume. Other messages include "A saved game could
  not be restored.", "Could not save. Check disk space.", "The game could not
  start." and "Settings were reset." The player can still use the rest of the
  screen.
- **The graphics device lost on the desktop.** When the GPU device is lost or
  fails, the desktop app stops drawing, shows the system's alert titled "Vellum"
  with "The graphics device was lost. Vellum will close; your game is saved."
  and one OK button, and closes. The game resumes from its save at the next
  start. A phone app stays open without drawing.
- **The initiative.** The player who has the initiative gets a badge of the
  monarch's kind, with a gold banner on it, in the place of their designation
  badges, after the monarch's when they hold both. It glides to the other
  player's half when the initiative changes hands, and its tip shows the card
  "The Initiative" at full size. No recording shows the initiative.
- **The opponent's draws and discards.** A card the opponent draws flies face
  down from their library to their hand, as long as any card flies and never
  spinning round on the way. One they discard flies to their graveyard and turns
  face up on the way, as their spells do. Only the player's own are seen.
- **The opponent's opening hand actions.** While the opponent chooses their
  opening hand actions, the other player sees the table with their own hand at
  its foot. A card the opponent puts onto the battlefield then flies there from
  their hand, as a card put onto the battlefield from a hand does at any time.
  Arena's opponent seat is filmed only for a revealed Devourer of Destiny, which
  stands in the Revealed Cards pile.
- **The owner's madness offer.** When a card with madness is discarded and its
  trigger resolves, its owner is asked "Cast <card> for its madness cost?",
  answered "Take Action" or "Decline", over the card in exile. On yes the spell
  is cast for its madness cost and the opponent sees it cast from exile, as
  Fiery Temper's trigger and cast are seen from the opponent's side. The
  recordings show only the opponent's side.
- **The phone.** It plays what the desktop plays; its layout and gestures are
  Vellum's own. Every motion is one of the desktop's verbs between the phone's
  places. A card flies between your hand's fan, the stack at the right of the
  middle band and its row; the opponent's leaves and joins the card backs at the
  top edge. A draw leaves the library's pile in its player's strip, and a card
  put into a graveyard lands on that pile. An ability lifts out of its source to
  the stack, and a token appears in its row. The rows make room as the middle
  band grows for the stack, so a source glides aside while its ability lifts. An
  exiled card rests unseen under its owner's graveyard and is listed in that
  graveyard's sheet under exile's name, while one held by a permanent remains
  tucked under it. An emblem stands after its controller's other permanents, and
  its ability lifts from that card. Each player's permanents stand in three rows
  across the screen: creatures nearest the middle, then other permanents, then
  lands. Crowded rows shrink their cards to fit, as the desktop's do, and
  overlap only past that. Lands are at most 40px wide, less where a short phone
  has no room for them, and are read by pressing them. Every other card stays at
  least 40px square to press, and shrinks no further. A hand too large for one
  row takes further rows above it. Hand rows are centered. An upper row that
  would cover the viewer's own piles moves beside them so the piles can still be
  opened. The phone centers a board at most 430px wide and scales a 375px board
  to fit narrower screens. Sounds follow the same steps. What the desktop shows
  around its table is composed for the phone from the same pieces. On a phone,
  Home and its pages fit the same upright card within the safe area. Single
  Player keeps the deck choices, AI effort and Start in one scrolling column.
  Advanced reveals Seed and Fair deal. When the keyboard opens, the focused
  field stays visible. The game result shows over the board with its reason and
  any culprit card centered, and the full-width result buttons stay above the
  bottom safe area when the result is shown or put aside. The opening shows the
  coin above two centered rows of cards, with bottom picks in slots beneath the
  hand and full-width actions above the bottom safe area. The menu button opens
  the settings with the log and the bug report in them. Full control's mark
  stands at the end of the middle band. The phase icon stands under the menu
  button, unlit; a touch on it opens both players' stops in a panel under it. A
  touch outside the panel or on the phase icon closes it. Unspent mana lies
  beside its player's life total, and the combat damage on its way on the
  total's rim. A touch on a graveyard, or on a library with a known card, lists
  its cards; a touch on a card shows it whole, and a touch beside it puts it
  away. A finger resting on any card shows it whole until the finger lifts or
  carries the card away. The turn's banner crosses the middle band, a combat
  step's lies under the opponent's strip and stands down while it would cover
  what a prompt asks, and a scry's pill beside its player's lands, past the end
  of their row; a coin is tossed just above the middle band. A prompt picked on
  the table is the desktop's: the button it puts forward stands in the player's
  strip where the turn button is, with the one that passes on beside it; what it
  asks is a pill on the middle band's line, as Arena writes it across the middle
  of the table, or at the nearest height clear of every card where the stack
  lies on that line, and over the strip while the table is shaded under cards
  the prompt holds up; its other buttons are stacked over the turn button. A
  touch on a card the prompt can use uses it, and one it has no use for shows
  the card whole; a card in your hand is read by a touch and played by carrying
  it out of the hand. The Revealed Cards lie in the opponent's strip beside
  their graveyard, at a pile's size with no pill, and a touch opens them as it
  opens a pile. The bug reporter freezes the whole page and saves both that
  frame and the region the player selects. On a phone, the reporter opens from
  the menu, a touch selects the whole screen or a drag selects a region, the
  description stays above the keyboard, and a saved report offers Share and
  Done. Android's Back closes the open sheet or bug reporter and otherwise
  leaves a game in place. The phone keeps dark system chrome in either system
  appearance. The bottom actions clear the gesture bar, and the seed and game
  buttons rise above the numeric keyboard.
- **Tiered modes.** Fire Magic uses the modal card chooser, as Spree does in
  Arena (see Costed modes). The heading reads Tiered and the player selects
  exactly one tier, so choosing another tier replaces the first. The player can
  change the tier before confirming with Submit 1. Arena shows no Tiered card.
  The watching player sees the cast spell and its chosen mode on the stack.
- **Why a creature can't attack.** During Choose attackers, clicking or tapping
  a creature you control that cannot attack plays the refusal sound and opens
  the inspector with the reason under its face: "Tapped", "Summoning sickness",
  "Defender needs <subtype>" (reflecting text-changing effects), or "Can't
  attack".
- **Words: prompts the recordings lack.** Each is composed from the nearest
  prompt Arena shows. One other card to exile as a cost: "Exile another card."
  For a return-to-hand cost, "Return a permanent you control to its owner's
  hand.", "Return {what} you control to their owners' hands.", and "Return
  {most:words} permanents you control to their owners' hands." use the Island
  prompt's wording. The subtitle for several distinct modes: "{most} options
  remaining". A discard to hand size: "Discard {most} cards." A mulligan of more
  than one card: "Return {most} Cards". Manifest dread: "Manifest one of them."
  Looked-at cards put on top of or on the bottom of a library, where Arena says
  the cards go into your library whichever end they go to: "Put {most:words} of
  them on top of your library.", "Put {most:words} of them on the bottom of your
  library." A wish's choice from outside the game: "Choose a Card". A venture
  into a room that leads to more than one: "Choose a room", each option a room's
  name and text. Learn's actions, in the chooser a modal spell's modes use:
  "Learn" over "Lesson", "Discard, draw" and "Nothing". Prompts that entries of
  their own describe: "Choose which enters first.", "Choose the bottom card.",
  "Choose an effect to apply.", "Choose Companion", "Put cards on the bottom.",
  and "Over or Under?" answered "OVER" or "UNDER". Cards put back from a hand:
  "Put a card on top.", "Put {most:words} cards on top." A card with miracle,
  the first its owner drew this turn: "Reveal for miracle?", A commander its
  owner may put into the command zone: "Put {card} into the command zone?" and,
  where its name is unknown, "Put your commander into the command zone?", and
  the caption over its cast, "Miracle". The caption over a flashback cast:
  "Flashback". A process its player may repeat: "Repeat?", answered "Repeat" or
  "Stop". A fateseal: "Top of Library", answered "BOTTOM" or "TOP" as a scry's
  piles are named. A card that goes on top or bottom with no asker to name: "Top
  or Bottom?". Looked-at cards sent to a graveyard or the battlefield: "Put
  {most:words} of them into your graveyard.", "Put {most:words} of them onto the
  battlefield." One card a filter names, looked at and sent somewhere Arena's
  recordings do not show: "Put {what} into your hand.", "Put {what} into your
  hand?", "Exile {what}.", "Put {what} on top of your library.", "Put {what} on
  the bottom of your library.", "Put {what} on top of your library?", "Put
  {what} on the bottom of your library?", "Put {what} into your graveyard.",
  "Put {what} into your graveyard?", "Put {what} onto the battlefield." A look
  at a graveyard that may return a card, where the filter has no words: "Return
  a card to your hand?" An optional move of a card anywhere but to exile: "Put
  that card into your hand{from}?", "Put that card into your graveyard{from}?",
  "Put that card onto the battlefield{from}?", "Put that card on top of your
  library{from}?", "Put that card on the bottom of your library{from}?", "Move
  that card{from}?". A cost of no mana: "Pay {0}." A companion: "Put {name} into
  your hand". Optional energy: "Pay {cost}." with "Pay {cost}" and "Decline".
  Mana and life paid together so that an effect does not happen, as a ward of
  both asks: "Pay {cost} and {count} life?" answered Auto Pay or Decline. Life
  paid so that an effect does not happen, as cumulative upkeep asks: the land's
  question with Decline for its no, "Pay {count} life?" answered "Pay {count}
  Life". Where the no puts the card the question is about on an end of its
  library, as Sylvan Library's does, the no says so as the land's "Enters
  Tapped" does: "Put on Top", "Put on Bottom". The opening choices: "Play or
  draw?", answered Play or Draw, and "Keep or mulligan?" over Arena's own
  buttons. Catalogs: "Choose Creature Type", "Choose Word to Replace", "Choose
  New Word". Waterbend: "Tap permanents to Waterbend". Convoke: "Tap creatures
  to Convoke". Improvise: "Tap artifacts to Improvise". An artifact sacrificed
  for its mana while improvising: "Sacrifice: Add {mana}.". An exile cost
  counted by card types: "Choose Cards" over "Card types {have}/{need}". A
  sacrifice whose filter has no name: "Sacrifice a permanent.", "Sacrifice
  {most} permanents.", and, where it may be declined, "Sacrifice a permanent?"
  Exploit's pick of at most one creature: "Sacrifice a creature?", and devour's
  picks: "Sacrifice any number of creatures", "Sacrifice any number of
  artifacts", "Sacrifice any number of permanents", each ended by Submit 0.
  Fabricate's answers under Arena's "Fabricate {most}": "+1/+1 Counter" or
  "Servo", and for more than one, "+1/+1 Counters" or "Servos". What a declared
  creature is aimed at: "Choose attack target", "Choose what to block". Piles of
  a split: "Hand", "Exile", "Battlefield". The pass button's captions for where
  Arena shows none: "To Untap", "To Upkeep", "To Main 1", "To Main 2", "To
  Cleanup", "Nothing to play" under a halt "To Opponent's Turn" under the
  player's own End Turn, "To My Turn" under their own End Turn before an extra
  turn of theirs, and "Pass" over "To Opponent's Turn" before an opponent's
  extra turn. The own-target warning (exception 7) asks Arena's question less
  its end, "Do you want to target {name}?", and a spell picked on the stack
  reads "Target {name}", or the warning's question where it is the player's own.
  Only the opponent's manifest dread, fateseal and put-back are seen, and games
  begin with the first player chosen (pE4XSNi-nZc 28:43.5, pE4XSNi-nZc 34:55.0,
  pE4XSNi-nZc 27:18.0, 0VsYGs88NXA 16:58.0).
- **Words: prompts Vellum folds.** Where Arena asks before a choice, Vellum
  opens the choice (exception 3) and words it from both screens. One discard in
  place of several: "Discard a basic land card or {most:words} cards." A look
  that may take nothing is its sentence as a question, with "Decline": "Put
  {most:words} of them into your hand?", "Exile {most:words} of them?", "Put
  {most:words} of them on top of your library?", "Put {most:words} of them on
  the bottom of your library?", "Put {most:words} of them into your graveyard?",
  "Put {most:words} of them onto the battlefield?". The other way about, Arena
  opens a payment that may be declined and Vellum asks first: "Pay {cost}." is
  answered "Pay {cost}" or "Decline". A card offered to cast is cast by its
  button, "Cast". Arena asks Discard a basic land card? and then Discard two
  cards.; a look that may take nothing is headed Choose One over a question,
  with Submit and Decline; a payment that may be declined has Decline beside
  Auto Pay (UrGalw_f35w 21:13.5, 5UHzpVvUkfI 27:36.5, IHPV6yRaFlk 28:19.5,
  0VsYGs88NXA 56:48.5).
- **Words: Tiered.** The Tiered chooser uses "Tiered" over "Choose one
  additional cost".
- **Words: what a card's text would say.** Arena words many prompts from the
  text of the card that asks, which a prompt's record does not carry. A look, a
  search or an optional search whose cards a filter of the asking spell or
  ability chose names one of them as the card does, as Arena does: "Search for
  {what}.", "Search your library for {what}?", where {what} reads, for example,
  an artifact card with mana value 1 or less, or, with X announced, a green
  creature card with mana value 3 or less for a card whose filter says mana
  value X or less. A choice of what to copy whose source cannot be named says
  "Select object to copy.". Otherwise Vellum says what Arena says of any card,
  or the same sentence less the card's part: "Choose a target.", "Search for a
  card.", "Search your library?", "Exile a card.", "Exile {most:words} cards.",
  "Distribute damage.", "Distribute counters.", "Choose One" over a card chosen
  for an effect, and an optional effect under its asker's name ("{source}", or
  "Take Action?" with none). Braces are the table's holes. Arena names the
  card's own: Target a creature., Search for a basic land card., Exile a blue
  card., Draw a card? (0VsYGs88NXA 25:33.5, I3Te0m1bBFw 36:34.0, TbrYIs2juCw
  32:00.5, XYkigNjhINU 1:17:11.0, Qrd11-wXZrk 20:44.5).
- **Your own batch of cards discarded at random.** Your cards fly face up from
  your hand to your graveyard at the same interval as the opponent's random
  discard.
- **Your own spell returned to hand.** It glides from the stack to the hand,
  turning as it goes. Only the opponent's spells are seen returned (by-e0l).

## Verbs

Every change on the table is shown by one of these, applied to a card, an
ability or a player by a step of the script the session sends
(`engine/crates/vellum_protocol/src/script`, K23). The list is closed: what
Arena does not show is composed from these. A verb's duration, delay, stagger
and curve, and each case's, are the values below. The session reads them to time
each step of the script (`vellum_protocol/src/script/timing.rs`). the client
plays that timing. `just client check` checks the motion in a recording, and
`data/arena-motion.json` holds Arena's measured instances (K27).

- **fly.** A card travels from where it is to its new place, and flashes as it
  lands on the battlefield, unless it is a land played from a hand: a land
  played, a spell cast, a permanent spell resolving, a draw, a discard, an aura
  onto its permanent. One whose face changes turns over on the way, top over
  bottom and seen in depth: a spell begins to tip away as it clears the hand, is
  edge-on about two fifths of the way along, leaning a little off level, lies
  flat with its face up about a sixth of a second after it began to tip, and
  flies the rest of its way face up, a drawn card turns over as it leaves the
  library and flies face up, and one that lay the other way up the table never
  spins round besides. A card you draw flies from the library across the table
  to a place beside the stack, where one drawn alone is held up large to be
  read, sinking a little, and then drops into the right end of the hand; each of
  several drawn together sweeps past that place without stopping and comes down
  into the hand, which has made room for them all as the first left. A card that
  comes to a hand joins its right end, and keeps its place there. The cards that
  stay in a hand as one joins or leaves it move to their new places in about a
  sixth of a second, slowing into them, as the change happens: as a drawn card
  leaves the library, and as a card cast or played leaves the hand. A card that
  lands face down the other way up the table, as the opponent's draw does,
  leaves the way up it will lie. A spell cast leaves the straight line in a
  shallow arc that bows toward its controller's edge of the table. A permanent
  resolving, either player's, is thrown up off the stack: it is smaller in its
  first frame, rises up the screen at once, crosses most of the way to its place
  at that height, half way across after a quarter of its time, and then drops
  onto its place, shrinking as it comes down. The player's own land glides
  straight to its place. The opponent's land leaves its slot face up, leans as
  it swings down and right past their life badge, then levels out and glides
  back into the land row. Its shadow separates during the swing and fades as the
  card settles. A permanent waits on the stack until the flare of the mana that
  paid for it has gone, and then leaves. A played land glides from where it is
  released to its slot in about 0.3 s, gathering speed, and lands with no flash.
  The opponent's land leaves their hand face up, leans as it moves down and
  right, and reaches about two thirds of the table's width and three tenths of
  its height after a quarter second. It levels out, and glides left and up into
  its slot about 0.6 s after it left, with no flash. The opponent's spell leaves
  their hand as a card back and is face up when it reaches the stack, about 0.4
  s; the player's own flies from where it is released in about 0.35 s. A
  resolving permanent, either player's, is the smaller battlefield card one
  frame after it leaves the stack, rises up the screen by about a fifth of the
  table's height within 0.1 s, crosses to above its slot at that height and
  drops onto it, about 0.5 s in all, and the slot flashes. A drawn card leaves
  the library at the lower left leaning a little, turns face up within about 0.2
  s at the size it had there, flies right across the table to a place beside the
  stack growing as it comes, holds there about 0.2 s and drops into the right
  end of the hand, about 1.1 s in all; three drawn by one spell leave a quarter
  second apart and fly the same way with no hold, about 0.7 s each. A discard
  drops to the graveyard at hand size in about 0.2 s (UrGalw_f35w 16:14.8,
  UrGalw_f35w 16:35.37, UrGalw_f35w 16:46.1, pE4XSNi-nZc 20:13.2, AhTcvQ-lQQQ
  23:51.50, UrGalw_f35w 16:46.3, UrGalw_f35w 16:47.15, pE4XSNi-nZc 22:00.0,
  pE4XSNi-nZc 23:23.5, UrGalw_f35w 17:01.3, UrGalw_f35w 16:15.8, WQiYBv23buw
  29:14.3, vPdoSA5H5xU 17:46.2, 3sEoP_s4DQE 39:04.3, 5UHzpVvUkfI 1:01:50.3,
  UrGalw_f35w 17:01.03). Vellum: 475 ms, 326 ms apart, ease-out. Effects: settle
  as it ends (into the battlefield) (but not land played, opponent land played,
  attachment returns to row), mill as it begins (mill) (on the library),
  mill-end as it ends (mill) (on the library), stack-enter as it ends (own spell
  cast), stack-enter as it ends (opponent spell cast), stack-enter as it ends
  (exile to stack), settle as it ends (permanent resolves) (into the
  battlefield), stack-exit as it begins (permanent resolves), escape as it
  begins (escape).
- **appear.** A card comes to be at its place with no flight: a token, the
  opening hand, a card a look put in the graveyard, a permanent put into a
  library. Its row makes room in its delay, so it shows at a place already open.
  A token appears whole with a short glow, a batch as one group. The opening
  hand and a mulligan's new hand are there at once. A permanent put into a
  library is on the library face up within a frame, with nothing left where it
  was, and slips in 70 to 130 ms later (UrGalw_f35w 17:38.4, WQiYBv23buw
  23:57.0, UrGalw_f35w 15:48, 0VsYGs88NXA 54:16.6, iRr-GeSF0lI 21:23.9,
  TbrYIs2juCw 1:09:04.55, jD7VqaT8VC8 23:05.50). Vellum: 66 ms, 135 ms after its
  cause, 33 ms apart, in place. Effects: glow as it begins (token), storm-pulse
  as it begins (spell copy).
- **vanish.** A card or an ability goes from where it is with no flight, and a
  card is at its new place as it is gone: destroyed, exiled, sacrificed,
  countered, returned to a hand, or done resolving. Its step is its going alone;
  what it left room for closes up after, as one move even where the going is a
  cut, and where nothing does the next thing follows at once. A permanent that a
  resolving spell or ability targets and destroys is first struck by a bolt in
  that spell's colors, which flashes as it leaves the spell, flies to the
  permanent on a low arc with a trail of sparks, and flashes on it as it lands;
  the permanent then goes as a destroyed one does. A sweep dissolves the
  affected permanents in place together. A destroyed permanent falls to ash in
  about 1 s, an exiled one becomes a vortex, a sacrificed one flashes, and a
  returned one glows and is gone; none flies to a pile or a hand. A countered
  spell crumbles on the stack. A resolved instant darkens and dissolves there,
  or shrinks into its graveyard. A finished ability is gone between two frames.
  A spell that targets and destroys a permanent first fires a bolt in its colors
  from the stack: a flash on the spell, about 0.28 s of flight, and a white
  flash with sparks and licks of light on the permanent, which then breaks up.
  Wrath of the Skies clears the affected cards together after the energy payment
  (RwKoGGUmw2k 27:36.4, IEXcjBn3BXk 22:25.4, 5UHzpVvUkfI 26:06.7, UrGalw_f35w
  19:28.5, 3sEoP_s4DQE 24:49.4, I3Te0m1bBFw 39:50.0, WQiYBv23buw 29:15.67,
  pE4XSNi-nZc 22:01.3, IHPV6yRaFlk 39:46.9, TbrYIs2juCw 20:07.67, Ho50lkx10Zc
  40:50.3). Vellum: 395 ms, 260 ms after its cause, in place. Effects: dissolve
  as it begins (but not mulligan), dissolve as it begins (countered), death as
  it begins (countered), dissolve as it begins (destroyed), death as it begins
  (destroyed), dissolve as it begins (sacrificed), death as it begins
  (sacrificed), dim as it begins (resolved instant or sorcery), blanch as it
  begins (exiled), warp as it begins (warped), glow as it begins (bounced),
  bounce as it begins (bounced), stack-exit as it begins (countered), stack-exit
  as it begins (resolved instant or sorcery), crew as it begins (crew resolves),
  bolt-birth as it begins (destroyed by spell) (on the spell or ability it comes
  from), bolt-hit as its bolt lands (destroyed by spell) (in the colors of the
  spell or ability it comes from), dissolve as its bolt lands (destroyed by
  spell), death as its bolt lands (destroyed by spell).
- **emerge.** An ability lifts out of its source and goes on the stack: a small
  copy appears in the middle of its source and travels all but straight to the
  stack, sagging a little toward the middle of the table, and grows as it goes.
  The source stays as it is. A triggered ability shoots a beam of light toward
  the middle of the table about 0.1 s after it comes to rest, and the line to
  its source appears whole once the beam has gone. A small copy of the card
  appears in the middle of the source, about a quarter of its size on the stack,
  and travels to the stack, growing evenly with the way it has come, in 0.25 to
  0.35 s; an activated ability does the same. Filmed whole, the way is all but
  straight: it sags at most 0.025 of its length, toward the middle of the table,
  from either seat. A triggered ability flares white at the stack about 0.1 s
  after it comes to rest, for about 0.27 s, while gold sparks hang along the way
  it came. Two triggers of one event leave 0.3 s apart. A dies trigger leaves
  before its source breaks up (IEXcjBn3BXk 20:39.3, 5UHzpVvUkfI 19:48.5,
  5UHzpVvUkfI 19:58.25, krskVfn2v5Q 46:07.2, WQiYBv23buw 49:08.0, I3Te0m1bBFw
  26:56.75, 0VsYGs88NXA 19:39.5, 2VW6ZzmS8U4 32:15.3). Vellum: 300 ms, 190 ms
  after its cause, 300 ms apart, ease-in. Effects: beam as it ends (triggered
  ability) 100 ms later.
- **flip.** A card turns over where it lies: a double-faced card transforms, a
  face-down permanent turns face up (not seen: built as "A card turning face up"
  says). A transforming card is covered by an effect (a lava slab, a cocoon) for
  about 1.1 s and shows its new face as the effect clears; it neither turns nor
  grows (WCknTZNbraE 35:49.2, WCknTZNbraE 1:23:36.8, UrGalw_f35w 49:06.5).
  Vellum: 1130 ms, in place. Effects: cover as it begins.
- **tap.** A permanent turns a quarter as it taps or untaps, its whole card
  about its own middle where it lies. Its row then closes up or makes room, the
  tapped apart from the untapped. Arena tilts a tapped permanent's art crop 7 to
  8 degrees in about 0.2 s and dims it; an untap restores it in about 0.1 s
  (IEXcjBn3BXk 19:35.3, UrGalw_f35w 19:49.1, 0VsYGs88NXA 31:13.15). Exempt:
  exception 2.
- **strike.** A creature rears back, grows a little toward the eye and leans
  toward the side of what it deals combat damage to, hangs there a moment, then
  dashes onto it; what it strikes flashes and the whole table shakes as the blow
  lands; it stays on it a moment and drifts back, fast at first and slowing,
  leaning less as it goes. How it lunges depends on its power: a creature of 1
  or less barely rears and swoops on in a third of a second, one of 2 or 3 rears
  a little and dashes in 0.4 s, one of 4 to 7 rears about half a card, hangs and
  slams in half a second and drifts back over about 1.7 s, and one of 8 or more
  winds up and drifts back slower still. A player's life total changes on that
  blow. Two creatures that strike each other meet half way, at one time, in the
  attacker's band. A strike that would pass over a creature of an earlier strike
  still on its way out or back waits until that one is home. On something much
  smaller than itself it lands whole, shrinking as it goes. Each attacker rears
  back about half a card and leans about 15 degrees in about 0.1 s, hangs there
  about 0.3 s, dashes onto the player's avatar or its blocker in about 0.07 s,
  the table shakes for about 0.17 s, and it stays a moment and drifts back, 1.2
  to 1.4 s in all. A blocked attacker strikes about 0.4 s before an unblocked
  one. First strike is a strike of its own, seconds earlier. Arena picks the
  attack spline and its return by the attacker's power, in bands of 1 or less, 2
  to 3, 4 to 7 and 8 or more (ALT_Combat Spline and SplineReturn): the lunge
  takes 0.33, 0.4, 0.5 and 0.67 s and the return 0.67, 0.8, 1.67 and 2 s, and a
  creature of 4 or more rears back and rises about four times as far as one of 1
  and hangs before it slams (IEXcjBn3BXk 22:24.9, IEXcjBn3BXk 22:25.4,
  IEXcjBn3BXk 25:55.6, IEXcjBn3BXk 35:35.5, sMpAJ0HKDdg 54:54.0, sMpAJ0HKDdg
  54:57.5). Vellum: 285 ms apart, 1130 ms at power 1 or less, 1330 ms at power 2
  to 3, 2297 ms at power 4 to 7, 2797 ms at power 8 or more. Effects: impact as
  its blow lands (on what it strikes), shake as its blow lands (on what it
  strikes), trail as it dashes (on what it leaves).
- **streak.** A streak of light leaves one thing and lands on another, which
  flashes: mana from its source into the spell or ability it pays for, and
  damage from a spell or ability to what it hits. It rises out of its source's
  row toward the middle of the table on a low arc, a bright head with a tail
  behind it, a hot core down its middle and sparks shed behind its head,
  gathering as it leaves and quickening all the way, and its tail is drawn in as
  it lands. Energy streaks between the stack and the player counter badge in the
  direction of the transfer. Mana leaves as its source begins to turn, several
  into one spell together, and has left the row before the row closes up; the
  mana of a pile of lands fans out to either side. A source with no place left
  on the table sends none: what its mana pays for only flashes. Each tapped land
  sends one streak of its color to the spell on the stack in about 0.3 s. A burn
  spell or ability glows, and a streak of fire crosses to its target in about
  0.25 s, with a burst where it lands; the spell leaves after (TbrYIs2juCw
  33:32.45, 3sEoP_s4DQE 45:30.85, pE4XSNi-nZc 22:00.6, IEXcjBn3BXk 20:40.88,
  IEXcjBn3BXk 38:36.7, I3Te0m1bBFw 31:37.8). Vellum: 250 ms, 100 ms after its
  cause, ease-in. Effects: energy as it ends (energy) (on what it strikes),
  mana-birth as it begins (mana) (on what it leaves), mana-hit as it ends (mana)
  (on what it strikes), glow as it begins (damage) (on what it leaves), impact
  as it ends (damage) (on what it strikes).
- **count.** A number changes and shows that it did: a life total, a permanent
  or player counter, a power and toughness, a mana pool. A life total jumps to
  its new value in a burst of about 0.4 s; a loss's red number drifts down from
  the opponent's avatar, and a gain's green one rises for about 0.5 s. A
  counter's badge settles onto its permanent after a flash. A planeswalker's
  loyalty changes about a second after its ability reaches the stack
  (IEXcjBn3BXk 22:25.7, IEXcjBn3BXk 25:55.6, sMpAJ0HKDdg 54:54.5, 0VsYGs88NXA
  31:13.25, 5UHzpVvUkfI 19:59.25). Vellum: 400 ms, 125 ms after its cause,
  ease-out. Effects: pulse as it begins (but not life loss, life gain, amass,
  counter add, counter add negative, counter remove, shield counter add, shield
  counter remove, creature row changes, stats change), pt-plump as it begins
  (stats change), counter-add as it begins (counter add), amass as it begins
  (amass), counter-add-neg as it begins (counter add negative), counter-remove
  as it begins (counter remove), shield-add as it begins (shield counter add),
  shield-remove as it begins (shield counter remove), pulse as it begins
  (loyalty up), loyalty-up as it begins (loyalty up), pulse as it begins
  (loyalty down), loyalty-down as it begins (loyalty down), loss as it begins
  (life loss), gain as it begins (life gain).
- **set.** The table changes and nothing moves: a step of the turn begins, a
  library is shuffled, a permanent's characteristics change. Nothing animates as
  a step begins; a library that is shuffled releases a dark puff of dust over
  the pile for about 0.7 s (IEXcjBn3BXk 19:36.5, IEXcjBn3BXk 28:10.5,
  XQi0k3X_Zu0 17:14.0, 3SEgIYXJgdQ 15:34.0, TbrYIs2juCw 1:01:49.0). Vellum: 25
  ms, in place. Effects: shuffle as it begins (library shuffled) (on the
  library).
- **showcase.** A card an effect reveals is held up for both players to read:
  its face joins the "Revealed Cards" pile at the top left, growing into its
  place there, and the card itself lies where it was. The face it holds up is on
  screen beside its card: the duplicate audit allows it. Revealed cards gather
  under a "Revealed Cards" pill at the top left, each growing into place in
  about 0.2 s. A click on the pile opens a browser of them under the same words,
  with a Done button, and the pile stays afterward until the cross on its pill
  puts it away (I3Te0m1bBFw 22:08.5, I3Te0m1bBFw 22:09.3, I3Te0m1bBFw 29:42.9,
  I3Te0m1bBFw 29:46.5). Vellum: 200 ms, ease-out.
- **dwell.** Nothing moves while something is read: the opponent's spell or
  ability, before it resolves unanswered, and the table as the game ends, before
  the result covers it, with the spell or ability that ended the game still on
  the stack and the loser's orb going dark. The opponent's spell sits on the
  stack for 0.7 to 1.9 s before it resolves. After the play that ends a game the
  table stays in view about 3 s, the loser's avatar bursting for the first half
  of it, before the result covers it (pE4XSNi-nZc 22:00.4, pE4XSNi-nZc 23:22.5,
  IEXcjBn3BXk 38:37.0). Vellum: 800 ms, in place. Effects: defeat as it begins
  (game's end), defeat-library as it begins (game's end).
- **announce.** A notice passes over the table: the turn banner, the pill that
  says what a scry did, the pill beside a library that names the end of it the
  opponent chose for a card, a coin tossed. Play goes on under the banner and
  the pill, which are drawn over the cards in flight and fade in, stand and fade
  out, the banner sinking toward its player as it goes. A coin is waited for,
  and has the table to itself: it is thrown only once the turn's banner has
  gone, mid-table, rises a diameter and a half toward the viewer turning fast,
  falls back onto its plate quickening, lands with a swell and a flare, and only
  then says who won, which stands for the rest of its step. "Your Turn" or
  "Opponent's Turn" glows at the centre for about a second while cards move
  under it. A pill above an avatar reads "Scry: 1 top, 1 bottom." for about 3 s.
  A coin a card flips is tossed mid-table and lands in about 1.2 s (IEXcjBn3BXk
  19:35.7, WCknTZNbraE 16:39.7, 0VsYGs88NXA 41:27.3, IHPV6yRaFlk 52:54.6,
  SN9QFe2kM4Y 14:52.7, WCknTZNbraE 16:42.0). Vellum: 1200 ms, 116 ms after its
  cause, in place.
- **point.** An arrow or line between two things, from the step that begins it
  to the step that ends it: to a target, from an ability to its source, from an
  attacker to the planeswalker it attacks, from a blocker to its attacker. An
  attacker at a player has no line, only its wedge. The wedge has a lit glow
  along the top edge of its card, brightest at the middle and fading toward the
  corners, with plasma scrolling along it. A blocker has a flat golden crescent
  floating a little past the edge of its card that faces its attacker, about a
  ninth wider than the card: a thin bright crest along its top, and under it
  gold smoke that is thickest in the middle, tapers to points at both ends and
  curls slowly sideways. Baseline draws the crescent as one flat gold sprite.
  Each is drawn as light, a ribbon with a hot core. An arrow at a target is a
  bowed arc, a thread at its spell that swells to a spear head, whole in the
  frame it begins once its spell or ability has landed on the stack, which lands
  with a flash and sparks and has light run along it toward its target while it
  stands. It comes onto a card from the open table in front of it, never along
  its row, and its head lies on the card's face; at a player it goes over the
  top onto their life total; between two things that all but touch it goes round
  their side. One at the stack item its own lies over leaves the side of its own
  item and comes round into the end of the other's strip, its head on the table
  beside the stack, pointing at that item's name. The line to a source has no
  head and appears whole in a frame, about 0.45 s after its ability leaves its
  source: it leaves the bottom of the source as a hairline, hangs low over the
  table, where it is widest, and comes up toward the bottom of its ability,
  fading out before it reaches it, from either seat. It hangs to about 0.9 of
  the table's height between ends far apart across it, and only a little below
  the lower end between ends close together across it, about a third as far
  below it as they lie apart (by-olby); to a source that lies right under its
  ability it goes down from the bottom of the ability into the top of the
  source, and to one above it whose hanging line would cross the ability (a
  planeswalker on the opponent's row over the stack) it goes up from the top of
  the ability into the bottom of the source, never over the ability's face
  (by-52mf); a phone's arcs across between them. A line of combat is a straight
  beam that narrows to a dart, from the middle of its creature to the middle of
  what it points at, over both. Each is one line for as long as it lasts, drawn
  every moment from where its two ends are, and each is cut whole in a frame as
  the step that ends it ends, never drained away from its tail, which left a
  stub of arrow on its target (by-2e5a), which waits until it has stood whole
  for its end's delay, so that one whose spell resolves at once is still read,
  and which what follows waits for, so that neither end moves under it. An
  ability and the line to its source stay a moment after what the ability did,
  and go in one tick. Every arrow and line is over everything at rest and under
  what flies. A browser with no WebGL draws each as a path instead. In the
  Enhanced tier a target arrow's body is layered as Arena's intention-line
  material is: a noise layer and a finer one drifting slowly at different speeds
  and directions along the line, over a static core, and its spear head is
  crowned with a slowly turning sunburst of thin rays at the tip. Attack, block
  and source lines have no sunburst. A cyan arc runs from a spell or ability to
  its target until it resolves. A thin line joins an ability to its source from
  the frame it lifts. A thin gold line runs from a blocker to its attacker until
  combat damage is done. An attacker has no line to the player, only its
  chevron, with a lit glow along the card's top edge. A blocker has a flat gold
  crescent floating just past its card on the attacker's side, a bright crest
  over curling gold smoke, a little wider than the card (UrGalw_f35w 20:55.8,
  I3Te0m1bBFw 31:35.05, bJQDi6NIrZA 55:08.5, IEXcjBn3BXk 20:39.3, IEXcjBn3BXk
  22:21.5, sMpAJ0HKDdg 54:50, IEXcjBn3BXk 25:52.5, UrGalw_f35w 19:13,
  UrGalw_f35w 19:16.5). Vellum: 66 ms, 0 ms after its cause, in place.
- **mark.** A mark from the list below on a card, an ability or a player, from
  the step that begins it to the step that ends it. The light of what may be
  picked comes up over a moment, on all of it at once. Every other mark is there
  in the tick its step begins, so that one which takes another's place on a card
  swaps with it, and each is gone as the step that ends it begins. Vellum: 0 ms,
  0 ms after its cause, 0 ms apart, in place.
- **lift.** Cards the opponent is handling come away from their pile, face down,
  from the step that begins the look to the step that ends it. Cards the
  player's own prompt holds up come away from where they lie into its tray, face
  up, as the prompt opens; lie as each click sorts them; and go back to where
  the table has them as the first steps of what the answer did begin. Cards the
  opponent scries come off their library face down at its size and lie beside it
  (IHPV6yRaFlk 52:54.6, qF4GF-vfc8Y 52:59.9). Vellum: 433 ms, 500 ms apart,
  ease-out.
- **affect.** A script identifies a permanent chosen or modified by a resolving
  spell or ability and gives the cue a helpful or harmful tone. Vellum: 0 ms, in
  place. Effects: choice-helpful as it begins (helpful), choice-harmful as it
  begins (harmful), cycle as it begins (cycling) (on the library).

## Effects

An effect is light or a change of surface on one card or one player's life
total, begun by a step of a verb as it starts, as it ends or as its blow lands
and played on the client's script clock. Effects leave card placement and script
timing alone. The list is closed. Each effect has one look defined under
`data/client/effects/`, and a verb names the effects its steps begin. A mark
says what a player may do; an effect says what just happened, and is gone.

- **glow.** A halo of warm light around a card, bright at once, that spreads and
  fades: the card is new here, is leaving whole, or sends a streak. On the
  stack, where the spell that acts on a card lies over it, the light is a rim
  inside the card's own frame. Drawn under its card. Vellum: 300 ms, ease-out.
- **settle.** A permanent that lands flashes warm yellow-white with starburst
  rays (`MAT_CollisionFlash`), spreads a soft warm dust cloud and a wispy
  shockwave ring outward from under the card, and casts a dark ground shadow
  beneath it, scaled up for higher mana values (small up to 3, medium 4–5, large
  6+ with scrolling cloud and polar-distorted shockwave); flying creatures add
  wind-swirl wisps, and mythic rares add a wide soft glow, sharp starburst
  diamond flare, smoldering edge residue, and dual expanding rings tinted by
  `subject_colors` (`VFX_ETB_Mythic_Tier2_LUT`, `AhTcvQ-lQQQ` 29:13.5,
  `UrGalw_f35w` 17:34). Drawn over its card. Vellum: 470 ms, linear.
- **death.** Over a card that dissolves because it is destroyed, sacrificed or
  countered, for as long as its step: a white-hot flash with rays of energy is
  up at once and gone by about 0.25 s, two shockwave rings leave its outline,
  seven wisps in the card's colors curl round it over a dark blue-black flicker,
  and as it breaks up its edge burns with a char band and a hot rim in its
  colors while smoke, dark flakes and embers fly off it. In Baseline, a white
  flash, a burst and a ring in the card's colors. Drawn over its card. A
  destroyed card flashes white with rays, darkens and burns away in about 0.7 s
  along a noisy edge that glows as it eats in, while wisps in its colors curl
  round it and smoke, dark flakes and embers fly off (VFX_Death_Card_Remastered)
  (6aai5sMxV1o 17:24.0). Vellum: linear.
- **dissolve.** A card darkens, holds dark, and then breaks up along a stippled
  edge from the top down, for as long as its step: it is destroyed, countered or
  sacrificed. Drawn over its card. Vellum: linear.
- **dim.** A card darkens whole and fades where it lies, for as long as its
  step: a spell that has resolved is done. Drawn over its card. Vellum: linear.
- **blanch.** A card going to exile fades amid blue motes and pale wisps around
  a spinning blue-black wave, ending in a small ring and flash where it
  disappears (Arena 0VsYGs88NXA 19:45.3). Drawn over its card. Vellum: linear.
- **warp.** A warped permanent exiled by its end-step trigger opens a horizontal
  magenta-purple tear with jagged lightning cracks across the card and a dark
  cosmic vortex in the center, then pinches into a glowing horizontal slit and
  snaps shut in a white-violet flash over 1.0 s. Baseline uses a purple ring and
  white-violet burst. Drawn over its card. At the end step, a horizontal
  purple-magenta rift with jagged lightning cracks tears open across Quantum
  Riddler as a dark vortex pulls it inward, then collapses into a bright
  white-violet horizontal flash in about one second (EyXrltZ1IBE 5:48.83).
  Vellum: linear.
- **cover.** A dark cover lights up along warm cracks as a card changes faces.
  An orange border flares, a blue-violet ring expands, and sparks scatter as the
  cover clears. Baseline uses a light veil, a warm burst, and a violet ring.
  Drawn over its card. A dark red, cracked cover brightens to orange over
  Concealing Curtains and clears to reveal Revealing Eye in about one second
  (WCknTZNbraE 35:49.2). Vellum: linear.
- **impact.** Where a creature's blow or a streak of damage lands, on a card or
  a player's life total, a flash that is bigger the more damage it deals, gone
  in about a second. With no damage, a pale warm glow, faint shock rings and a
  few chips. With 1 to 5 damage, an orange glow about one and a half card widths
  across, a white-hot core with short rays for about 0.15 s, two gold shock
  rings and a blue soft ring that run out in about 0.25 s, and chips thrown
  outward. With 6 or more, a deeper glow, a brighter core, wider orange rings, a
  violet soft ring, an orange dome glow, four red-orange streaks of light and
  drifting embers. In Baseline, a glow, a ring and a white-hot burst with rays,
  each larger as the damage rises. Drawn over its card. Where a blow lands, a
  white-hot flash with rays and a blue-violet ring flashes over the card, about
  one and a half card widths across, gone in about 0.3 s, with chips thrown out.
  Arena picks a no, low or high damage hit from the attacker's power (0 or less,
  1 to 5, 6 or more) (IEXcjBn3BXk 22:25.4). Vellum: 1000 ms, linear.
- **shake.** The whole table jolts side to side and a little up and down, twice,
  each swing smaller than the last, as a creature's blow lands. The cards in
  both hands jolt too, each on its own: at once each card moves a little away
  from the middle of its hand, drops toward the window's edge, more at the
  middle of the fan, and tilts a few degrees away from the middle, then slides
  straight back as the shake ends. Seen in Arena recording 2VW6ZzmS8U4 at about
  33:48.8. The same in Baseline and Enhanced. Drawn over its card. Vellum: 170
  ms, linear.
- **trail.** A streak of energy behind a creature as it dashes at what it
  strikes: a wide amber glow, a paler gold streak inside it and a thin white-hot
  core inside that, widest at the card and thinning behind it, trailing about as
  far as the card goes in a few frames, gone as the blow lands. Seen in Arena
  recording UrGalw_f35w at about 22:55.5. In both Baseline and Enhanced, built
  from three streaks. Drawn over its card. Vellum: 150 ms, linear.
- **flash.** A flare of white light with rays over a spell or ability as the
  mana that pays for it lands, brightest at once, that spreads to about twice
  the card's width and is gone. Drawn over its card. Vellum: 330 ms, linear.
- **mana-birth.** As mana leaves a tapped land or other source, light in the
  mana's color swirls round a hot white point over it, with a dark glow under
  it, a thin ring that runs outward and white sparks thrown out from the middle,
  and is gone in about 0.6 s. A land of two colors glows in the color of the
  mana it gives. In Baseline, a glow in the mana's color with a white middle and
  a ring that spreads. Drawn over its card. Each tapped land bursts into a swirl
  of its mana's color round the tap symbol, with sparks and a dark under-glow,
  as its streak rises out of it (3sEoP_s4DQE 45:30.85, TbrYIs2juCw 33:32.45).
  Vellum: 600 ms, linear.
- **energy.** Energy leaves a spell or ability on a curved streak and flashes at
  the player's badge as it lands. A payment reverses the direction. The streak
  and flash use the colorless palette. Enhanced draws a procedural head and
  flash. Baseline uses the streak, sparks and a soft flash. Drawn over its card.
  An electric blue streak curls between the stack and a seat's lightning badge.
  It starts with a bright point and scatters sparks in a flash at the
  destination (g_Oit-lEcs4 12:28.5, 2VW6ZzmS8U4 28:49.2, bJQDi6NIrZA 20:46.5).
  Vellum: 320 ms, linear.
- **mana-hit.** As mana lands on the spell or ability it pays for, a white
  four-point flare with long side rays flashes over it, light and wisps in the
  mana's color spread across it, and sparks of that color scatter outward, all
  gone in about 0.45 s. In Baseline, a white flare with rays and a glow in the
  mana's color. Drawn over its card. Where a land's streak meets the spell on
  the stack, a white star flare with side rays flashes and colored glints
  scatter over the card (3sEoP_s4DQE 45:31.2, TbrYIs2juCw 33:32.85). Vellum: 450
  ms, linear.
- **stack-enter.** As a spell lands on the stack, a gold flash fills the card's
  own outline, brightest at once and gone by the half, with soft smoke round it,
  10 gold sparks thrown outward from its edge, a few flecks of dark debris and a
  white glitter that builds over the card, all gone in about 0.9 s. In Baseline,
  a gold flare that spreads and fades. Drawn over its card. A card arriving on
  the stack flashes gold in its own outline for about 0.4 s with soft smoke,
  gold sparks, dark debris and white glitter (vfx_stack_flare_enter)
  (TbrYIs2juCw 19:11.5, 0VsYGs88NXA 19:44.5). Vellum: 900 ms, linear.
- **stack-exit.** As a card leaves the stack, a smaller puff of smoke over it, 5
  wisps that curl away from the middle, a ghost outline of the card that thins
  away and a few pale spores that drift up, all gone in about 0.7 s. In
  Baseline, a pale halo that spreads and fades. Drawn over its card. A card
  leaving the stack puffs into smoke with wisps, a ghost outline and spores
  (vfx_stack_flare_exit) (TbrYIs2juCw 19:11.5, 0VsYGs88NXA 19:44.5). Vellum: 700
  ms, linear.
- **bounce.** As a permanent is returned to its owner's hand, a wide horizontal
  lens flare is up at once and gone by the half, with a few soft bokeh discs,
  two rings of fire-colored waves with radial spokes spreading from the card,
  wispy lines that rise as it lifts away, warm motes and a thin fog, all gone in
  about 1.2 s. In Baseline, an orange burst and ring. Drawn over its card. A
  permanent returned to its owner's hand pops with bokeh, a lens flare, motes
  and a ring of fire-like waves as it lifts away for about 1 to 3 s
  (vfx_bounce_card) (TbrYIs2juCw 20:19.5, 3sEoP_s4DQE 45:30.5). Vellum: 1200 ms,
  linear.
- **bolt-birth.** As a spell or ability that destroys a permanent fires its
  bolt, a flash in the spell's colors on it: a hot white core with a front and a
  back glow, a ring that runs outward and 12 sparks thrown out, all gone in
  about 0.35 s. In Baseline, a glow and a ring in the spell's colors. Drawn over
  its card. A destroying spell flashes in its color as its bolt leaves it, with
  sparks (Bucket_Projectile BirthVFX: a front and a back flash and 12 sparks)
  (TbrYIs2juCw 20:07.67). Vellum: 350 ms, linear.
- **bolt-hit.** As a bolt lands on the permanent it destroys, a white star flash
  with rays over it, a glow behind it and licks of light in the spell's colors
  that curl round it, and 18 sparks scattered outward, all gone in about 0.6 s
  while the permanent breaks up under it. In Baseline, a white flare and a ring
  in the spell's colors. Drawn over its card. Where the bolt lands, a white
  flash with spikes, then a violet glow, circular licks of light and sparks
  round the creature as it breaks up (Bucket_Projectile HitVFX: 18 sparks,
  flashes, a back glow, circular licks and a white flash) (TbrYIs2juCw 20:08.0).
  Vellum: 600 ms, linear.
- **beam.** A cone of white and yellow light shoots from the side of a triggered
  ability that has come to rest on the stack, toward the middle of the table,
  from a little above its middle: it reaches nearly two cards' widths in a
  quarter of its time, narrows to a streak and fades, with a bloom on the card's
  edge where it leaves and gold sparks hanging along the way behind it. Drawn
  over its card. Vellum: 300 ms, linear.
- **pulse.** A ring of light while a number swells and settles: a counter on a
  player, or a card's counters, loyalty, power and toughness. Drawn over its
  card. Vellum: 320 ms, ease-out.
- **loss.** A life total drops: a dark red flare throws a hot white-gold core, a
  four-pointed star flare, sharp rays and sparks outward from the avatar, then
  fades, while the number that says how much it lost sinks away from it and
  fades, for as long as its step (UrGalw_f35w 18:31.0;
  Bucket_LifeChange.LifeLossVfx). Baseline draws a red ring and a soft burst
  instead. Drawn over its card. Vellum: linear.
- **gain.** The amount gained rises in green from the life total. In the
  Enhanced tier a bright green pulse at the total sends light upward through the
  avatar, then an expanding ring, mist and sparks fade. Arena shows the pulse
  and rising number at UrGalw_f35w 37:05.88 (2 life) and 21:43.50 (3 life), at
  5UHzpVvUkfI 59:43.75 (6 life from lifelink), and at Q-Hlet3WXig 16:53.70 (10
  life). The effect grows with the gain: small for 1 to 4, medium for 5 to 9 and
  large for 10 or more. Baseline draws a ring and the rising number. Drawn over
  its card. Vellum: linear.
- **counter-add.** A white-cyan vertical flare and hot core flash on the counter
  badge, followed by an expanding shockwave ring and wispy energy smoke across
  the card when a positive or standard counter is added (2VW6ZzmS8U4 20:29;
  PS_Counter_Spawn_Sm_KH). Drawn over its card. Vellum: 520 ms, linear.
- **amass.** A magenta-violet flash and vertical flare on the Army creature as
  its counters arrive, with cyan-violet radial rays, an expanding dark-indigo
  smoky shroud, and outward magenta sparks (6aai5sMxV1o 32:43.0;
  vfx_LTR_amassorc_counter). Baseline draws an expanding magenta-violet ring.
  Drawn over its card. Vellum: 800 ms, linear.
- **crew.** A warm ring and a pale flash follow the Vehicle into the creature
  row when crew resolves (UrGalw_f35w 57:14.0, 5UHzpVvUkfI 17:53.0). Enhanced
  adds a brief pale flash after the slide. Baseline draws an expanding ring.
  Drawn over its card. Vellum: 790 ms, linear.
- **storm-pulse.** A brief golden flare pulses on the original spell's storm
  count as each copy arrives (3SEgIYXJgdQ 44:51.7-44:52.0, 44:54.5-44:55.5;
  G-0349Izc0U 10:59.5-10:59.7; vfx_stormcount_pulse). Enhanced draws a
  four-point golden flare with wisps and sparks over the exposed storm count.
  Baseline briefly brightens the source spell. Drawn over its card. Vellum: 420
  ms, linear.
- **pt-plump.** The power and toughness box flashes with a pale outline as its
  numbers change, and a thin, wispy ring expands around it and fades over about
  a second (IEXcjBn3BXk 42:34.4; FGsR_FGChOU 11:50.9). Baseline plays a single
  soft ring. Drawn over its card. Vellum: 1000 ms, linear.
- **counter-add-neg.** A harsher crimson-violet cross-flare, tight shockwave
  ring, and dark smoky wisps across the card when a harmful (-1/-1 style)
  counter is added (vfx_counter_spawn_neg). Moonshadow's red counter disc
  flashes violet after it lands with six counters (6aai5sMxV1o 25:00.55). Drawn
  over its card. Vellum: 500 ms, linear.
- **counter-remove.** A flash and expanding shockwave ring on the counter badge
  with outward sparks, wispy smoke, and tumbling shatter pieces when a counter
  is removed (vfx_counter_removal). In Arena, Walking Ballista loses counters
  with a visible burst at its badge (gIhJjyoJ0_M 48:12.5 and 48:15.0);
  Moonshadow's disc flashes as its first -1/-1 counter is removed (6aai5sMxV1o
  25:06.90). Drawn over its card. Vellum: 560 ms, linear.
- **shield-add.** A white-cyan flash and shield graphic appear over the card,
  followed by an expanding ring when a shield counter is added (2poKH9LyehA
  45:05.60–45:06.40; VFX_SNC_Shield_Counter_Add). The scry overlay obscures the
  end of the effect. Drawn over its card. Vellum: 620 ms, linear.
- **loyalty-up.** Five gold-white glow bits rise from the loyalty shield on a
  planeswalker's bottom-right corner along a thin vertical beam, with the
  shield's glow pulsing twice, when its loyalty goes up (0VsYGs88NXA 31:09.5;
  VFX_Planeswalker_Loyalty_Increase). Drawn over its card. Vellum: 600 ms,
  linear.
- **loyalty-down.** Five violet glow bits fall from the loyalty shield along a
  longer vertical beam, with the shield's glow pulsing twice, when a
  planeswalker's loyalty goes down (0VsYGs88NXA 31:09.5;
  VFX_Planeswalker_Loyalty_Decrease). Drawn over its card. Vellum: 600 ms,
  linear.
- **shield-remove.** A dark blue shield over the card cracks and splits in a
  bright cyan flash with flying shards when a shield counter is removed
  (2poKH9LyehA 08:24.35–08:25.10; VFX_SNC_Shield_Counter_Break). Other creatures
  die at the same time. Drawn over its card. Vellum: 600 ms, linear.
- **choice-helpful.** A blue-white flash and curling wisps mark each permanent
  affected by a resolving effect. The group flashes together (FGsR_FGChOU
  11:50.87–11:52.12); sacrifice overlaps the departure (WMK0KcVqdS8
  12:46.3–12:47.8). Baseline uses a burst. Drawn over its card. Vellum: 750 ms,
  linear.
- **choice-harmful.** A red flash and curling wisps mark each permanent affected
  by a resolving effect. The group flashes together (FGsR_FGChOU
  11:50.87–11:52.12); sacrifice overlaps the departure (WMK0KcVqdS8
  12:46.3–12:47.8). Baseline uses a burst. Drawn over its card. Vellum: 750 ms,
  linear.
- **mill.** A blue glow and circling sparks rise over the library beside the
  milled cards. One glow spans the whole group. Baseline draws one blue ring.
  Drawn over its card. The blue library effect runs from the first milled card
  until the last settles, then contracts and fades (6aai5sMxV1o 4:28.07,
  EyXrltZ1IBE 3:03.13). Vellum: linear.
- **mill-end.** A flash, spreading ring and sparks finish the glow after the
  last card lands. Baseline draws one fading burst. Drawn over its card. The
  blue library effect runs from the first milled card until the last settles,
  then contracts and fades (6aai5sMxV1o 4:28.07, EyXrltZ1IBE 3:03.13). Vellum:
  450 ms, linear.
- **cycle.** A pale flash and spiraling light appear over the library as cycling
  resolves. Baseline draws a fading ring. Drawn over its card. The cycling
  ability resolves before the search opens or the card is drawn (9-iWvWANENU
  42:53.0, RwKoGGUmw2k 19:25.0). Vellum: 600 ms, linear.
- **shuffle.** A dark swirling dust puff with faint pale specks expands over a
  shuffled library and fades out. Baseline draws an expanding dark ring. Drawn
  over its card. A dark smoky dust puff with pale specks expands over the
  library pile for about 0.7 s (XQi0k3X_Zu0 17:14.0, 3SEgIYXJgdQ 15:34.0,
  TbrYIs2juCw 1:01:49.0). Vellum: 700 ms, linear.
- **defeat-library.** Blue sparks burst over the empty library when its player
  loses after a failed draw. Baseline uses a blue burst. Drawn over its card. A
  blue-white glow remains over the emptied library as its player loses on the
  draw step (IT6nwh6HtYk 15:08.0). Vellum: 1500 ms, linear.
- **defeat.** As a player loses the game, a red flash at their avatar sends a
  shock front and tapered sparks outward. The burst clears during the
  game-ending dwell. A failed draw from an empty library flashes blue-white at
  the avatar and over the library. Baseline uses a red burst and ring, or blue
  bursts at the avatar and library for a failed draw. Drawn over its card. The
  avatar flashes red and throws fragments outward before the result overlay.
  After a failed draw, it flashes white and blue and scatters dark fragments
  instead (UrGalw_f35w 38:03.7, IT6nwh6HtYk 15:08.25). Vellum: 1500 ms, linear.
- **escape.** A chain falls away as a card is cast with escape, with a brief
  pale flash. Enhanced draws the breaking chain; Baseline draws a fading ring
  (XYkigNjhINU 1:17:46.7). Drawn over its card. Vellum: 500 ms, linear.

## Marks

A mark is the only highlight a card, an ability or a player carries, in a script
or in a prompt (K26). The list is closed, and each mark has one look. What a
card's own state says (tapped, summoning sick, counters, attacking) is its face,
not a mark.

- **eligible.** The player may pick or use it now: a card to play, a permanent
  with an ability, a legal target, an attacker or blocker to declare, an option.
  A cyan outline that shimmers with a slow scrolling flare and pops outward once
  over 0.4 s when it first appears (Enhanced procedural shimmer and pop;
  Baseline animated outline tint). Under a desktop mouse pointer the card it
  points at plays the same pop again, with the shimmer in cyan-blue (Enhanced
  only; Baseline keeps the outline). Arena outlines all of these in one
  shimmering cyan-mint outline with a one-shot 0.4 s outward pop on appear, and
  neither dims nor outlines what cannot be picked. Pointing at one of them plays
  the highlight's pop again with a cyan-blue palette (highlight type Hover;
  IEXcjBn3BXk 17:59) (IEXcjBn3BXk 17:59.5, IEXcjBn3BXk 19:43.5, UrGalw_f35w
  26:55.0, IEXcjBn3BXk 22:20.5, UrGalw_f35w 19:51.0).
- **selected.** The player has picked it in the open prompt. A gold outline, the
  brightest frame on the table, that shimmers like the eligible one. When it
  first appears it throws a flash, 16 dust motes and three blue smoke wisps over
  1.1 s (Enhanced procedural burst; Baseline animated outline tint). A clicked
  attacker and a chosen blocker turn gold, with a burst of dust motes and blue
  smoke wisps as they are picked (SswBO8aOOgc 33:30.5, UrGalw_f35w 42:50.0).
- **blocked.** The cards already picked leave this card without a distinct type
  it can contribute to the open prompt. The eligible outline goes away. A press
  gives the refusal sound. The selected card gains a yellow-to-red outline. The
  other cards that can no longer be picked lose their cyan outlines (krskVfn2v5Q
  23:46.5).
- **suggested.** The offered default would use it: a permanent Auto Pay would
  tap, the blocker the session would deal lethal damage to next. An ember ring.
  Not seen in Arena.
- **paying.** Picked to pay a cost. The permanent turns and carries a tap mark,
  with no outline. Not seen in Arena.
- **friendly-target.** A target its chooser controls. A green outline, by
  exception 4.
- **hostile-target.** A target its chooser does not control. A red outline, by
  exception 4.
