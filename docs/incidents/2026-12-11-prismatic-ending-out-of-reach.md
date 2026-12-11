# Incident: Deep Searcher casts Prismatic Ending at creatures it cannot exile

On turn 8 of a game against a human (build `a35f955`, seed
17928559023468544833), Deep Searcher (`pimc72-hidden-30m-anchor`) cast Prismatic
Ending with X=2 at Thought-Knot Seer, a creature with mana value 4. Prismatic
Ending exiles a permanent only if its mana value is at most the number of colors
spent on the spell, so it resolved and did nothing, and the card was lost. The
human reported it from the app's bug button as a thrown-away Prismatic Ending.

**Verdict: a blunder.** Everything needed was public at log 152 (the decision to
cast it). Casting it could not change the game, and passing kept the card.

## The position

- **P1** (the agent), 13 life: Plains, Tundra and Mountain, all untapped. In
  hand: Wrath of the Skies, Island, Prismatic Ending, Karakas and Island. No
  land had been played yet this turn.
- **P0**, 20 life: Thought-Knot Seer (4/4, mana value 4) and Reality Smasher
  (5/5, mana value 5), with Eldrazi Temple, Snow-Covered Mountain, Cavern of
  Souls and Eye of Ugin. Hand: Kozilek's Command.

The agent could spend at most 2 on X, so every creature the spell could target
was out of reach. Casting it had no possible effect.

## What the search knew

At log 152 (post-combat main phase) the search ran 20,480 rollouts over five
candidates, 4096 visits each, with no anchor check:

```
   Pass                      0.000536
   Play Island               0.000538
   Play Karakas              0.000538
   Cast Wrath of the Skies   0.000537
 * Cast Prismatic Ending     0.000539
```

Every line was nearly lost (a mean reward under 0.001), so the values differ
only in the sixth decimal place, far inside the noise. The pick fell to the last
candidate. At log 153 to 155 the X choice and the target choice were equally
flat (X=2, Thought-Knot Seer over Reality Smasher). At log 151, the same
candidates in the pre-combat main phase scored equally flat, and `Pass` was
chosen there.

Nothing in the data distinguishes an effective cast from a useless one, and the
rollout policy does not appear to know that this spell does nothing to a target
of too high a mana value. This incident records that observation only. No change
was made to the AI.

## Reproduction

```bash
just review docs/incidents/2026-12-11-prismatic-ending-out-of-reach.replay.json --turn 8
just review docs/incidents/2026-12-11-prismatic-ending-out-of-reach.replay.json --agent recorded --turn 8
```

## Suite entry

`prismatic-ending-out-of-reach` in `data/blunders.json` forbids
`cast Prismatic Ending` at turn 8, decision 1. With the champion (`turnbudget72`
with `bonus` and `cede`) and ten seeds per budget it passes 7 of 10 at 3M and 7
of 10 at 30M: 14 of 20 in all, so the entry is open. No change was made to the
AI.
