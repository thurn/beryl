# Incident: Loam deck casts two one-drops into Chalice of the Void on 1

On turn 3 of a game against a human (build `2e5469e`, seed 1796999832408855000),
the agent (`turnbudget72` with `anchor`, `guard`, `hold`, `waste`, `combat`,
`sure`, `paired`, `walker`, `bonus`, `cede` at 10M, playing the Loam deck) cast
Elvish Reclaimer and then Exploration. The human's Chalice of the Void had one
charge counter, so Chalice countered each spell (both have mana value 1). The
human reported it from the app's bug button, asking whether holding them (for
example for Boseiju) was better.

**Verdict: a blunder, for both casts.** Everything needed was public: Chalice
and its counter were face up, and a spell with mana value 1 cannot resolve.

## The position

- **P1** (the agent), 20 life: Forest and Mox Diamond (2 mana), and Elvish
  Reclaimer on the battlefield. In hand: Disruptor Flute, Exploration and a
  second Elvish Reclaimer (it had just discarded Wasteland to Mox Diamond).
- **P0**, 20 life: Wasteland and Chalice of the Void with 1 counter. Hand:
  Wastescape Battlemage x2, Chalice of the Void, Thought-Knot Seer x2.

## Judging the casts

- Boseiju, Who Endures was not in hand (it is in the library), so the report's
  reason does not apply to this hand. The general reason does: a countered card
  is gone, while a held one can be cast once Chalice leaves, or discarded to Mox
  Diamond or Loam later.
- Neither cast could have any effect. Exploration's extra land drop and
  Reclaimer's body never arrive when the spell is countered, so no line gains
  from them.
- Other plays existed: Disruptor Flute (mana value 2, not countered),
  Reclaimer's `{2}, {T}` ability, or passing.

## What the search knew

Log 46, five candidates, 6,825 rollouts, 1,365 visits each:

```
   Pass                       0.0192
   Cast Disruptor Flute       0.0236
   Cast Exploration           0.0199
 * Cast Elvish Reclaimer      0.0185
   Elvish Reclaimer ability   0.0243
```

The anchor check picked the greedy move (`Cast Elvish Reclaimer`, the lowest
mean) over the search's own best (the ability). Log 47: `Pass` 0.0206,
`Cast Exploration` 0.0214, 1,365 visits each, inside the noise. The rollout
policy does not appear to know that a Chalice counter counters a spell for sure.
This incident records that observation only. No change was made to the AI.

## Reproduction

```bash
just review docs/incidents/2026-12-11-two-one-drops-into-chalice.replay.json --turn 3
just review docs/incidents/2026-12-11-two-one-drops-into-chalice.replay.json --agent recorded --turn 3
```

## Suite entries

`reclaimer-into-chalice` (decision 2 of turn 3) forbids `cast Elvish Reclaimer`;
`exploration-into-chalice` (decision 3) forbids `cast Exploration`.
