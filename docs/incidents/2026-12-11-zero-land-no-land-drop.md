# Incident: Deep Searcher skips its land drop (2026-12-11)

## Summary

A player reported "My opponent kept a zero-land hand?" against Deep Searcher
(`pimc72-hidden-30m-anchor`), session 2, turn 3, with the opponent holding seven
cards and no permanents.

The agent did not keep a zero-land hand. Its mulligan decisions were:

- It mulliganed the first seven (`Keep 7` mean 0.387, `Mulligan` 0.575).
- It kept the six-card hand Dark Ritual, Island, Ponder, Daze, Doomsday,
  Thassa's Oracle, which has one land (`Keep 6` 0.599, `Mulligan` 0.590). That
  is a reasonable keep for a deck with cheap rituals and cantrips.

The real mistake came on turn 2 (its first turn). The agent was in
`precombatMain` holding Island and, after cycling Street Wraith, Underground
Sea, with no land on the battlefield. It chose `Pass` and so made no land drop:

```
Turn 2 precombatMain, priority (log 91): Pass, in 2488 ms, 12288 rollouts
  *[0]    4096  0.716  Pass
   [1]    4096  0.705  Play Underground Sea
   [2]    4096  0.709  Play Island
```

It passed again in `postcombatMain` without searching (log 92). On turn 3 it
still held seven cards and no permanents, which is what the player saw.

## Judgement

A blunder. Playing either land is free: no spell in its hand needs the land to
stay in hand (Daze returns an Island, but Underground Sea is an Island too, and
the land drop is worth more than holding a land for Daze). Not playing a land
leaves Dark Ritual, Ponder and Doomsday uncastable. The searcher saw the three
options as equal (4096 visits each, means within 0.011), so its rollouts do not
value a land drop. This is a problem of the rollout policy and evaluation, which
this report does not change.

## Reproducing

The replay file is
[`2026-12-11-zero-land-no-land-drop.replay.json`](2026-12-11-zero-land-no-land-drop.replay.json),
copied from the report.

```bash
just review docs/incidents/2026-12-11-zero-land-no-land-drop.replay.json --turn 3
just blunders --only pass-without-land-drop
```

The catalog entry `pass-without-land-drop` in `data/blunders.json` forbids
`pass` at that decision (turn 2, decision 2, seat 1).
