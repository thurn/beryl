# Incident: agent mulligans down to a hand of zero cards

In a game against a human (build `3e985b6`, seed 9932921559655143609), the agent
(`turnbudget72` with `anchor`, `guard`, `hold`, `waste`, `combat`, `sure`,
`paired`, `walker`, `bonus`, `cede`, playing a Doomsday deck) chose Mulligan on
every keep-or-mulligan decision, from 7 cards down to 1, and then mulliganed the
1-card hand too. On turn 2 it had no hand and no permanents. The human reported
it from the app's bug button ("my AI opponent mulliganed to 0???").

**Verdict: a blunder, at least for the last decision.** A hand of 1 card is
never worse than a hand of zero cards. The final mulligan throws away that card
for nothing: the player then draws the same cards either way.

## What the search knew

Each decision was a search of 15,000 to 20,000 rollouts. Mean reward of Keep
against Mulligan (higher is better for the agent):

```
Keep 7   0.419   Mulligan 0.497
Keep 6   0.555   Mulligan 0.581
Keep 5   0.518   Mulligan 0.596
Keep 4   0.576   Mulligan 0.605
Keep 3   0.577   Mulligan 0.624
Keep 2   0.529   Mulligan 0.663
Keep 1   0.547   Mulligan 0.649
```

Mulligan was valued higher every time, by a wider margin as the hand shrank.
Valuing "Mulligan" at 0.649 when it leads to a hand of zero implies the rollouts
do not count the card lost, or that a fresh hand is sampled as a new seven-card
hand inside the rollout.

This incident records the observation only. No change was made to the AI.

## Reproduction

```bash
just review docs/incidents/2026-12-12-mulligan-to-zero.replay.json --turn 1
just review docs/incidents/2026-12-12-mulligan-to-zero.replay.json --agent recorded --turn 1
```

## Suite entries

`mulligan-to-zero` (the agent's 8th decision of turn 0, Keep 1 or Mulligan)
forbids `mulligan`.
