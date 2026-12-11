# Incident: Elvish Reclaimer fetches Taiga (2026-12-11)

## Summary

In a human game, on turn 6 the agent (player 1, `turnbudget72`)
activated, during the human's declare-attackers step, Elvish Reclaimer (`{2}, {T}`, sacrifice a land: search for a land
card and put it onto the battlefield), sacrificed Karakas and fetched Taiga.
The player's report asked why it did not fetch The Tabernacle at Pendrell Vale
or Glacial Chasm.

- Both lands were in the agent's library: the choice offered 14 lands, among
  them Wasteland, Urza's Saga, Dark Depths, Thespian's Stage, Tabernacle,
  Glacial Chasm and Maze of Ith.
- The human had Wastescape Battlemage (2/2) attacking, It That Heralds the End
  in play, two Thought-Knot Seer in hand, and only two lands under a Chalice of
  the Void. Tabernacle makes each creature cost the human `{1}` every upkeep,
  which that mana base cannot afford; Glacial Chasm stops the Battlemage's
  damage.
- Taiga gives the agent nothing a Forest did not. It also dies to Wasteland or
  a kicked Wastescape Battlemage.

The activation itself was reasonable: it cost the agent's idle mana and left it
with the same number of lands. The blunder is the land chosen.

## What the search shows

`searches.json` has no search for the choice (`ms: 0`, `search: null`):
the "choose up to" answer was taken from the default policy, not from rollouts.
The same activation's earlier decisions were searched (decision 18 chose the
activation at means 0.0019, decision 19 chose Karakas to sacrifice).

## Reproducing

```bash
just review docs/incidents/2026-12-11-reclaimer-fetches-taiga.replay.json --turn 6
```

The entry `reclaimer-fetches-taiga` in `data/blunders.json` forbids Taiga and
declining the search. This report asks for cataloging only: the AI is unchanged.
