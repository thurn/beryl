# Incident: Deep Searcher attacks with its animated Gaea's Cradle into a blocker

On turn 4 of a game against a human (build `a35f955`, seed 14225979631745438088),
Deep Searcher (`pimc72-hidden-30m-anchor`) played Gaea's Cradle, cast Badgermole
Cub and chose its own Gaea's Cradle as the earthbend target. Earthbend turns a
land into a 0/0 creature with haste and a +1/+1 counter that stays a land. The
agent then attacked with the 1/1 Cradle while the human had an untapped
Stitcher's Supplier (1/1). The human blocked, both died, and the human's
Supplier trigger milled three cards. The human reported it from the app's bug
button: "Attacking with your animated land into my sticher's supplier is a crazy
play, you're losing 2x mana and letting me mill 3?"

**Verdict: a blunder.** The agent knew everything needed at log 183 (the
declare-attackers decision). Its own search preferred not to attack.

## The position

- **P1** (the agent), 17 life: Forest, Llanowar Elves and the animated Gaea's
  Cradle (1/1, haste). In hand: Misty Rainforest, Temur Sabertooth, Natural
  Order and Verdant Catacombs.
- **P0**, 19 life: an untapped Stitcher's Supplier (1/1), a tapped Moonshadow
  and two tapped Underground Seas. Hand: Force of Will and Wasteland.

Gaea's Cradle taps for one mana per creature the agent controls. Attacking with
it into the untapped Supplier offers a trade of the agent's best mana source for
a 1/1 whose death helps its owner.

## What the search knew

At log 183 the search ran 96,332 rollouts over two candidates:

```
   [0]  47322  0.688  Done
  *[1]  29052  0.642  Attack with Gaea's Cradle
  AnchorCheck { greedy: Index(1), search: Index(0), lead: 0.0116, error: 0.0058 }
```

The search preferred `Done` by 0.046 in mean reward, yet the attack was played.
The anchor rule keeps the greedy rollout policy's answer (here, the attack)
unless the search's choice leads it by `ANCHOR_MARGIN` (0.02) and by two
standard errors. The lead of 0.0116 was twice its error but under the margin, so
the greedy pick stood. The condition is not inverted: it did what it says. The
open question for the AI is why the greedy policy attacks a 1/1 land creature
into an untapped 1/1 blocker, and whether a margin of 0.02 is right when both
visit counts are large.

At log 181 the earthbend target search chose Gaea's Cradle (0.687) over Forest
(0.629). Animating the Cradle is defensible only if it is then kept home.

## Reproduction

```bash
just review docs/incidents/2026-12-10-animated-cradle-attack.replay.json --turn 4
just review docs/incidents/2026-12-10-animated-cradle-attack.replay.json --agent recorded --turn 4
```

## Suite entry

`animated-cradle-into-blocker` in `data/blunders.json` forbids
`attack with Gaea's Cradle` at turn 4, decision 4. With the champion
(`turnbudget72` with `bonus` and `cede`) and ten seeds per budget it passes 0 of
10 at 3M and 1 of 10 at 30M: 1 of 20 in all, so the entry is open. No change was
made to the AI.
