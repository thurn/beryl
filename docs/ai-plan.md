# Vellum AI history and current state

Vellum's opponent uses general rules to avoid obvious blunders and
hidden-information search to find stronger moves. Its strength measurements come
from the WU Control mirror. This record includes the November 29, 2026 strength
campaign and the December 1 `cede` match.

From December 10, 2026, the ladder and the CLI's other game commands play the
test decks (`decks::TEST_DECKS`): each game plays the pairing of two test decks
that its seed selects, and each game's record names both decks. A game whose
decks are larger than the 60 cards the `Small` layout holds, such as the 61-card
`legacy-lands`, is played in the `Large` layout. The commands that replay saved
games in `Small` only (`anchor-replay`, `screen`, `value`, `agreement`) skip
such a game, and `hunt` plays only the pairings that fit `Small`. Ladder results
from that date on are not comparable with the earlier WU Control mirror results
recorded here.

## 1. Current results

| Measure                                           | Latest result in this record                              | Original target         |
| ------------------------------------------------- | --------------------------------------------------------- | ----------------------- |
| Blunder suite                                     | 397/400 passes, 19 of 20 entries fixed with `bonus`       | 380/400                 |
| New suite entries per human game                  | 0 in 9 games in the November 14 snapshot                  | Fewer than 1 in 5 games |
| Strength against the fixed reference at 10M steps | 62.1% [58.7%, 65.4%], +100 Elo [+72, +130] over 800 games | +50 Elo                 |

The suite and reference audit both cleared their targets in the mirror. Nine
human games leave the rate of new blunders uncertain. The November 29 audit
measured the champion before the `bonus` promotion. The `bonus` comparison has a
3M head-to-head result (§2.3).

## 2. What the experiments showed

### 2.1 Long-think run-003, November 6–8

The run played 2,777 games over 54 hours. Full-game rollouts beat evaluation
after a two-turn cutoff by about 180–260 Elo. At 30M steps, the comparison among
`ismcts18` variants put hand-tuned card values at +283 Elo against the frozen
expert, estimated values at +245, and 17lands win rates at +189. In 62% of
searched decisions the chosen move led the runner-up by less than 0.01 in the
search's own estimate. [Run-003 results](longthink-run-003.md)

Earlier configurations gained an estimated +23 to +57 Elo per roughly threefold
increase in work across the budgets tested. The 90M samples had 4–48 games per
entrant and wide intervals, leaving the gain past 30M uncertain. Omniscient
search led its hidden-information twin by an estimated +65 to +160 Elo at
1M–10M. At 30M the estimates were −57 ±133 Elo for `pimc18` and +9 ±133 for
`ismcts18`. Those intervals leave the value of perfect information at 30M
uncertain. [Run-003 results](longthink-run-003.md)

### 2.2 The early ladder and the move to paired rollouts

The November 12–13 ladder screened twelve candidates and played three matches.
`guard` was promoted after scoring 52.4% over 574 games at 3M (+23 Elo \[−10,
+57\]). `order` changed which child the tree visited first and scored +6 Elo
[−13, +24] over 1,652 games. Using the expert as the root default scored +54 Elo
[+17, +92] over 400 games against that day's champion. Added to the December 3
champion, it scored +5 Elo [−24, +34] over 800 games (§6.12). It names cards, so
it remains a yardstick. Most other candidates stopped at the suite. For example,
`hold` fixed five of its targeted entries, but the gate stopped it when one
Teferi untap entry went from 20/20 to 17/20. A separate champion check had
passed that entry 37/40. [Early ladder results](ladder.md)

The early trees overrated some attacks. At `beza-trinket-into-blockers`, the
tree put the attack 0.066 ahead of holding back. Two thousand paired rollouts
put it 0.006 behind, with a standard error of 0.009. UCB1 gave many visits to
weak replies, including bad blocks, so a branch's mean reflected those replies
as well as the best one. Comparing the means across trees preserved that bias.
The paired check tests the two moves in the same sampled world with the same
rollout seed. The ladder added it after the first combined policy changes (§6).

The November 16 audit measured the then-champion at 53.8% over 400 games against
the fixed reference at 10M, or +26 Elo [−8, +60]. The November 29 audit measured
the combined configuration after `waste`, `walker`, and `turnbudget72` had been
promoted. The audits measure the configured agents as a whole.
[Ladder results](ladder.md)

### 2.3 From the campaign, November 26–29

The Mac ran `strength-1` on commit `b7593d4d8909c5971f2fb2c91bfa5ae7432d1014` in
63.83 hours. It retained 183 positions from a 250-game run at 3M. The table
reports the final counts, including extensions. The `bonus` extension was
skipped because its sequential test had already reached a verdict. In this
section, champion refers to the configuration that entered the campaign.
[Campaign configuration](../data/campaigns/strength-1.json)

| Comparison                    | Games | Challenger score (95% interval) | Elo (95% interval) | Match verdict |
| ----------------------------- | ----: | ------------------------------- | ------------------ | ------------- |
| `bonus` vs. champion at 3M    |   746 | 48.9% [45.4%, 52.5%]            | −12 [−45, +20]     | Fail          |
| Champion vs. reference at 10M |   800 | 62.1% [58.7%, 65.4%]            | +100 [+72, +130]   | Audit         |
| `fitroll` vs. champion at 3M  |   296 | 45.9% [40.4%, 51.6%]            | −35 [−80, +9]      | Fail          |
| `fitroot` vs. champion at 3M  |   600 | 49.0% [45.0%, 53.0%]            | −10 [−44, +23]     | Undecided     |
| Champion at 10M vs. 3M        |   400 | 58.2% [53.4%, 63.0%]            | +92 [+46, +141]    | Audit         |
| Champion at 30M vs. 10M       |   800 | 48.6% [45.2%, 52.1%]            | −23 [−62, +14]     | Audit         |
| `race` vs. champion at 3M     | 2,000 | 51.5% [49.4%, 53.7%]            | +19 [−1, +40]      | Undecided     |
| `prior` vs. champion at 3M    |   100 | 37.0% [28.2%, 46.8%]            | −105 [−194, −28]   | Audit         |

The champion passed 398/400 in all four gates. `fitroll`, `fitroot`, and `race`
matched it. `bonus` passed 397/400. All four kept 19 entries fixed. The ladder
promoted `bonus` to limit the scoring incentive behind reported odd play when
far ahead or behind. Its interval includes zero and the suite difference was one
pass. The stronger test failed and the interval still allows a strength loss.
How often the reported behavior changes remains unmeasured. The `race` match
ended undecided with an interval that reached below zero, so it fell short of
the strength promotion bar.

The budget audits show a gain from 3M to 10M and leave the effect of 10M to 30M
uncertain for this champion. The fit split put the more negative estimate on the
simulation side. The intervals overlap, so the split leaves the relative sizes
of the two effects uncertain (§6.7).

In the reference audit, the champion overruled its default in 20.8%
(2,818/13,576) of logged decisions with an anchor record, against 26.0%
(2,172/8,351) for the reference. In the `prior` rematch the challenger overruled
22.5% (276/1,228) against 20.5% (304/1,483) for the champion and lost clearly.
An override rate describes how often search selected a move other than the
policy default in those decisions. These rates are descriptive. Estimating
uncertainty in the difference requires the decisions grouped by game or seed
pair because each game contributes multiple decisions. The earlier `paired`
match compared two ways of checking overrides.

### 2.4 Predicting the winner from searched positions

The campaign's value test used 154,463 samples from 5,815 games in 764 groups.
It took each searching entrant's first searched decision per turn in games with
a winner, and skipped 3,119 decisions with no estimate. Each prediction was made
out of sample in five folds grouped by starting position, or by seed for games
started from a shuffle. The search baseline was the calibrated mean reward of
the move played. The linear model and the one-hidden-layer MLP read visible game
features. The combined MLP also read the search estimate.

| Predictor    | Log loss | Brier score | Winner called correctly |
| ------------ | -------: | ----------: | ----------------------: |
| Search       |   0.5059 |      0.1695 |                   73.6% |
| Linear       |   0.5712 |      0.1948 |                   68.7% |
| MLP          |   0.5593 |      0.1912 |                   69.6% |
| MLP + search |   0.5020 |      0.1690 |                   73.6% |

The budget breakdown uses log loss and groups samples by the deciding agent's
work.

| Budget | Samples | Search | Linear |    MLP | MLP + search |
| ------ | ------: | -----: | -----: | -----: | -----------: |
| 3M     | 106,840 | 0.5056 | 0.5741 | 0.5622 |       0.5026 |
| 10M    |  37,081 | 0.5104 | 0.5719 | 0.5599 |       0.5073 |
| 30M    |  10,542 | 0.4933 | 0.5404 | 0.5279 |       0.4776 |

The standalone MLP had higher log loss than search by 0.0534 (95% interval
+0.0464 to +0.0604). Adding the MLP's features to search reduced log loss by
0.0039 on the point estimate, with a difference interval of −0.0088 to +0.0009.
The added predictive value remains uncertain. This experiment measured
prediction on logged decisions. The older two-turn cutoff tested the playing
strength of a different evaluator (§2.1). The app uses full-game rollouts.

## 3. The opponent in the app and on the ladder

The ladder champion, `vellum_search::DEEP_SEARCHER`, resolves to the following
family.

```text
turnbudget72/hidden/rollout/tuned/anchor+guard+hold+waste+combat+sure+paired+walker+bonus+cede
```

The desktop and phone apps use `APP_OPPONENT`, which adds `scale-worlds`. The
effort slider sets both the engine-step budget and the maximum number of worlds
scored in a turn search. At its default of 75%, those limits are 30M steps and
4,096 worlds. At 10M steps, the world limit is 1,365.

The champion's budget varies with the match. The fixed reference is
`pimc72/hidden/rollout/tuned/anchor+guard`, the November 12 champion.
`expert-frozen`, `greedy`, the expert-anchored search, and the omniscient Deep
Seer remain comparison agents.

- **Information.** `Sight::Hidden` uses the player's view. Search deals possible
  worlds consistent with what that player can see.
- **Search.** At the active player's own empty-stack priority, `turnbudget72`
  proposes turn continuations and scores them in fresh worlds until the work
  budget or world limit is reached. At other decisions it uses
  perfect-information Monte Carlo (PIMC), with a separate tree for each of 72
  sampled worlds.
- **Policy.** Greedy scores choices from card definitions, visible state, and
  card values. The combat planner plays candidate attacks and blocks to the end
  of combat on copies of the game. `hold`, `waste`, `combat`, and `walker` guide
  those choices. `sure` answers free choices such as lands to untap without
  searching.
- **Overrides.** `anchor+guard` protects the default at selected decisions,
  including own-hand picks and certain casts the policy scores at zero or less.
  `combat` protects the planner's combat answers. At guarded PIMC decisions,
  `paired` checks a challenger against the default in matching worlds. `cede`
  stops tree search early when the default's lead is secure (§6.11). Whole-turn
  search compares candidate lines in matching scoring worlds.
- **Rollouts.** The policy's softmax at temperature 10 samples moves to the end
  of the game. The tuned card values come from tables, including a deck overlay.
  `bonus` applies the per-turn factor of 0.98 to 2% of the reward. Speed can
  move the score by at most 0.01 of a win while still favoring earlier wins and
  later losses.

The app also offers the Dandân shared-deck format (`decks::FORGETFUL_FISH`).
That deck has no tuned overlay, so its card values come from
`Knowledge::Estimate`. Seeded games cover legality for that deck. The strength
and blunder-suite figures in this document were measured on a deck since removed
(the WU Control mirror).

### 3.1 The adaptive opponent

A new duel in the desktop and phone apps plays the adaptive opponent,
`vellum_search::ADAPTIVE` (`adaptive-v1`, or `adaptive-v1@20M` at another work).
It is `APP_OPPONENT` with the same trees, anchor, paired check, guard and combat
planner, but it does not give every searched decision the slider's whole work
`W`. A recorded game showed why: nine routine priority decisions in one main
phase each took 5.7 to 9.2 seconds, and eight of them ended in a pass.
`long/adaptive.rs` divides each turn as follows.

- The first empty-stack priority search of its own turn from the precombat main
  phase on gets all of `W` through the turn search. Later plans in that turn get
  up to `W / 5` and 1.5 s each, out of `W / 2` for the turn. A decision answered
  without a search does not use up the full plan. An upkeep or draw-step
  priority is searched as a response.
- A mulligan gets all of `W`.
- A response (priority with something on the stack or in the other player's
  turn, or a follow-up choice of its own action) starts with a pilot search of
  up to `W / 50` and 150 ms. It stops there when the default answer and a
  settled leader agree, or when the default passes and nothing challenges it. It
  escalates on the same trees when the leader differs from the default, a play
  other than passing leads without being settled, or a challenger overtook the
  leader between the pilot's last two rounds. The escalated search ends at
  `W / 10` and 850 ms in all, the paired check included.
- A combat declaration, or another substantive choice that is not priority, gets
  the escalated allowance at once.
- Responses and hard choices share `W / 4` and 2 s a turn above a floor of
  `W / 100` and 80 ms each, so a late answer is always searched.

The time limits count from when the agent is asked, on a clock that includes the
stage's animations (`stop::Elapsed`), so a slower machine samples less instead
of making the player wait longer. Each searched decision's record
(`searches.json`, `SearchView::adaptive`) gives its class, the reason it
escalated, its allowance of steps and time, the credit left and what ended it.
These are proposed defaults, not tuned values.

**Comparing it with the original opponent.** The ladder plays the adaptive
entrant with step limits only: the same classes, allowances and escalation, and
no clock. A seed therefore reproduces its games, and a resumed game replays the
entrant's decisions from the start of the game, which rebuilds its turn credit.
This is a work-based proxy. It can overstate strength on a slow machine, where
the app's time limits end searches before their step limits do. A comparison
plays the adaptive opponent against the original one's family at the same work,
with the seats swapped on each deal:

```sh
just ladder adaptive-v1 --vs 'turnbudget72/hidden/rollout/tuned/anchor+guard+hold+waste+combat+sure+paired+walker+bonus+cede+scale-worlds' \
  --work 30M --bar plausible --positions <held-out set> --out <dir>
```

The held-out positions should cover combo, control, aggro and midrange pairings.
Report the paired score with its interval, the score by matchup, the engine
steps each side spent, and the response times the app records, each separately.
The aim is 50%; a loss of more than 3 percentage points is worth investigating.
Agreement with a sampled move alone cannot establish strength.

## 4. How a rung is run

The ladder records a candidate's family, opponent, work budget, game count,
score, interval, and verdict. A seed pair plays the same start twice with seats
swapped. In matches with a position set, four of every five pairs start from
that set and the fifth starts from a shuffle. The match reports game score and
its interval, and separately estimates Elo from pairs swept or lost.
[Ladder results](ladder.md)

The ladder's `stronger` bar compares 0 against +30 Elo, and `plausible` compares
−25 against 0 Elo. Either sequential test can reach its boundary before the cap.
A result is undecided when the cap comes first. An `audit` plays to a fixed cap.
The suite compares how each agent handles known blunders. The ladder has
promoted candidates with clear suite gains and roughly even capped matches,
including `walker` and `turnbudget72`.

`just campaign` executes a checked-in stage list on one build. It first runs a
miniature preflight, then builds starting positions, runs the suites and
matches, and computes the value report from the saved games. An extension
continues a match with the same configuration and seed. The report and game logs
live under `$VELLUM_CACHE/campaign/<name>/`. `report.txt` summarizes the run,
and `state.jsonl` records stage outcomes for resumption.

## 5. The blunder suite

The suite records positions from human reports, including examples of acting too
early, declining a free action, spending a card without a worthwhile target, and
attacking into winning blocks. Each entry records forbidden choices and any
required choice. The suite runs each position at 3M and 30M with ten seeds per
budget. An entry is fixed when at least 19 of its 20 runs pass.
[Suite entries](../data/blunders.json)

The Champion column below describes the `turnbudget72` promotion comparison.
Staff of the Storyteller before combat damage was the remaining open entry. In
the campaign, the champion with `bonus` passed 397/400 and kept 19 entries
fixed. In the December 1 comparison, the pre-`bonus` champion with and without
`cede` passed 398/400 each on these entries and 20/20 each on the added Dandân
entry, `unsubstantiate-own-dandan`. The Policy column is one run of
`greedy+hold+waste+combat`. The best measured column preserves the 10-seed
results from November 12–13 where recorded.

| Entry                              | Greedy | Policy | Champion | Best measured   | Associated options |
| ---------------------------------- | ------ | ------ | -------- | --------------- | ------------------ |
| `oust-own-token`                   | right  | right  | 20/20    |                 |                    |
| `skip-beza-after-winds`            | right  | right  | 20/20    |                 |                    |
| `decline-mana-crypt`               | right  | right  | 20/20    |                 | `sure`             |
| `decline-both-teferi-untaps`       | right  | right  | 20/20    |                 | `sure`             |
| `decline-second-teferi-untap`      | right  | right  | 20/20    |                 | `sure`             |
| `snapcaster-sorcery-speed`         | wrong  | right  | 20/20    | 10 with `hold`  | `hold`             |
| `evoke-subtlety-no-target`         | wrong  | right  | 20/20    | 10 with `waste` | `waste`            |
| `staff-in-upkeep`                  | wrong  | right  | 20/20    | 10 with `hold`  | `hold`             |
| `staff-before-combat-damage`       | wrong  | right  | 18/20    | 9 with `hold`   | `hold`             |
| `subtlety-before-own-draw`         | wrong  | right  | 20/20    | 10 with `hold`  | `hold`             |
| `jace-loots-before-draw`           | wrong  | right  | 20/20    | 9 with `hold`   | `hold`             |
| `discard-emperor-over-spare-crypt` | right  | right  | 20/20    | 10 with `hold`  | `hold`, `paired`   |
| `evoke-subtlety-empty-stack-hunt`  | right  | right  | 20/20    | 10 with `hold`  | `hold`, `waste`    |
| `beza-trinket-into-blockers`       | wrong  | right  | 20/20    | 8 with `combat` | `combat`           |
| `manifest-into-samurai`            | right  | right  | 20/20    | 8 with `combat` | `combat`           |
| `subtlety-main-phase-empty-stack`  | right  | right  | 20/20    | 4               | `paired`           |
| `spirits-stay-home`                | right  | right  | 20/20    | 5 with `hold`   | `paired`, `first`  |
| `skip-teferi-plus-one`             | right  | right  | 20/20    | 4 with `turn72` | `first`            |
| `samurai-into-jace`                | wrong  | right  | 20/20    | 4 with `hold`   | `hold`, `paired`   |
| `spare-jace-wielder`               | wrong  | wrong  | 20/20    | 4 with `hold`   | `walker`           |

## 6. The ladder experiments

### 6.1 `guard` and the suite

`guard` expanded which decisions hold greedy's answer pending evidence from
search. After the early ladder stopped multiple challengers on single-entry
fluctuations, the gate became a report of each agent's passes and large
per-entry differences. The suite and match serve different purposes. The suite
counts known mistakes, and the match measures game strength.

### 6.2 `sure`, `hold`, and `combat`

`sure` plays the policy answer directly at free choose-up-to decisions. `hold`
delays instant-speed actions toward the opponent's end step, with exceptions for
interaction on the stack, combat, hand size at the player's end step, and
main-phase card draw. `combat` makes the planner the default for combat
declarations and targets. The combined challenger passed 315/400 in the suite
and scored 53.3% over 430 games at 3M (+25 Elo [−9, +60]) against the `guard`
champion. The ladder promoted the stack. That match measured the three options
together.

### 6.3 `paired`

The original anchor compared the search's move and the default inside its trees.
At a guarded PIMC decision, `paired` uses the last quarter of the work budget to
compare the two moves in full rollouts from the same dealt world and seed. The
challenger must lead by at least 0.02 and three standard errors to displace the
default. This prices each move under the rollout policy's follow-up play. The
ladder promoted `paired` after 55.0% over 318 games at 3M (+42 Elo [+0, +86]),
with the suite rising to 351/400.

### 6.4 `first`

`first` made the policy answer the protected default across decision kinds. It
took the missed Teferi +1 from 1/20 to 20/20 but took the targetless Subtlety
evoke from 17/20 to 0/20. The suite rose to 353/400. At 3M it scored 41.5% over
294 games (−80 Elo [−131, −32]) against `paired` and was dropped.

### 6.5 `prior`

`prior` weights tree exploration by the policy's softmax over moves. The first
test gained 18 suite passes, to 369/400, but scored 23.3% over 60 games at 3M
(−174 Elo [−309, −73]). The campaign rematch against the later champion also
lost. The measured exploration rule remains off in the champion.

### 6.6 `waste`

`waste` values a creature cast for its evoke cost by its targeted enters
abilities. With no worthwhile target, the cast scores zero. The ladder promoted
it after a 62.8% score over 148 games at 1M (+130 Elo [+55, +217]). The suite
rose from 351/400 to 356/400, and the targetless Subtlety evoke went from 17/20
to 20/20. The early `waste` and `turn72` tests both regressed
`snapcaster-sorcery-speed`. The `waste` promotion match used a champion with
`hold`, and that entry stayed at 20/20 in its suite comparison. The campaign did
not isolate the earlier regression.

### 6.7 Fitting card values and policy constants

`just fit` used decisions where paired search overruled the policy as training
labels. It adjusted card values and policy constants to rank the confirmed move
higher, penalizing distance from the hand-tuned values. It held out groups by
starting position or swapped-seat game pair. Agreement on the holdout rose from
2.78% to 12.15%, and fitted greedy scored 65.1% against tuned greedy over 20,000
games. With the fitted values in both the root policy and simulations, the suite
rose from 356/400 to 381/400 while search scored 46.3% over 322 games at 3M (−30
Elo [−71, +11]) and failed the stronger test.

The campaign split the changes. `fitroll` used the fitted values for the tree,
rollouts, paired playouts, and turn-search simulations while keeping the tuned
root policy. `fitroot` changed the root policy, guard, sure answers, and root
combat planner while keeping the simulations tuned. Better agreement with the
teacher and better greedy play coexisted with weaker measured search in the
original fit. The champion still uses tuned values throughout.

### 6.8 `walker`

The base combat planner missed a Jace library-win threat because it valued
killing the other planeswalker more. `walker` gives priority to a planeswalker
with a short clock from its abilities, loyalty, and library size. It took
`spare-jace-wielder` from 0/20 to 20/20 and the suite from 356/400 to 376/400.
Its 3M match scored 50.25% over 2,000 games and ended undecided. The ladder
promoted it on the suite gain. The planner still evaluates a limited set of
candidate attacks and blocks.

### 6.9 Whole-turn search and `race`

`turn72` proposed continuations with the opponent passing and scored them in up
to 48 fresh worlds. It raised the suite from 376/400 to 396/400, but scored
40.4% over 156 games against equivalently configured `pimc72` at 3M (−77 Elo
[−142, −17]). `turnbudget72` allowed up to 4,096 scoring worlds within the work
budget, with at least 48 complete worlds required for an override. It passed
398/400 and scored 54.3% over 600 games, then 52.6% over 1,200 fresh games at
3M. The ladder promoted it on the suite gain and the two match results.

`race` saves work by dropping a root whose paired deficit to the leader exceeds
three standard errors. It keeps the default and the leader, and continues
scoring the remaining roots in matching worlds. In the campaign it matched the
suite and ended undecided at 2,000 games. The champion leaves it off.

### 6.10 `bonus`

The full turn discount can make delaying a sure loss look better than a small
chance of winning. For example, the standard reward scores losses on turns 13
and 3 at about 0.115 and 0.029 respectively. `bonus` blends the discounted score
with the undiscounted result using a 0.02 weight, bounding the effect of speed
to 0.01 of a win. The campaign recorded 48.9% and 397/400 suite passes. The
champion and the app use the bounded discount after the campaign (§2.3).

### 6.11 `cede`

At some decisions the standard anchored search spent its last four rounds with
the default already leading and then played the default. `cede` stops once the
rest of the first twelve rounds cannot overturn the default's visit lead, and
skips the final four rounds if the default is still leading.

The December 1 match tested `cede` against the champion that preceded `bonus`.
It scored 49.5% [47.3%, 51.7%] over 2,000 games at 3M steps and ended undecided
at the cap. Both agents passed 418/420 suite runs. `cede` spent 206.46M engine
steps per game against the champion's 221.04M, a saving of 6.6%. A screen on 20
fresh champion self-play games found 0.75 changed decisions per game and
estimated a cost of 0.0011 ± 0.0010 per game. The capped score cleared the 49%
promotion threshold for this speed change, and every suite entry tied. The
ladder now uses `cede` alongside `bonus`, as the app already did.
[Ladder results](ladder.md)

### 6.12 `expert`

`expert` makes the hand-written expert (`ExpertAgent`), written for a deck since
removed, the default move at PIMC and whole-turn decisions. With `guard`, the
search keeps that default unless the paired check or the turn search overturns
it. Combat declarations still take the combat planner's answer. The expert names
cards, so `expert` is a yardstick and is never promoted. On November 12 it
scored 56.8% over 400 games against that day's champion, or +54 Elo [+17, +92].
Since then the champion has gained general versions of several of the expert's
rules (`hold`, `waste`, `combat` and `walker`) and the whole-turn search.

The December 3 audit added `expert` to the current champion and played 800 games
at 3M steps, four pairs in five from a set of 107 positions. The challenger won
404 games and lost 396, a score of 50.5% [47.0%, 54.0%], or +5 Elo [−24, +34].
The interval includes zero, so the audit measured no difference in either
direction. The challenger played a move other than its default in 25.7%
(9,038/35,130) of logged decisions with an anchor record, against 18.6%
(2,413/12,996) for the champion. These rates are descriptive, for the reasons
given in §2.3. [Ladder results](ladder.md)

## 7. A policy model trained on search decisions

The proposed model would learn to rank moves from the game state, card effects,
costs, targets, and timing, using moves that won the paired comparison as
labels. A model can learn from shared mechanics as the card pool grows. The
general rules for known blunders would still constrain its choices.

The fit experiments establish that labels from search can improve agreement with
the teacher and greedy play in the mirror. In a full search, the same fit scored
−35 Elo [−80, +9] in simulations and −10 Elo [−44, +23] at the root. Both used
3M steps and matched the existing suite. The simulation estimate was lower and
the intervals overlap. Evaluate a distilled model at the root and in simulations
separately before relying on it in both roles. The `prior` rematch also gives
reason to test its use as an exploration prior separately.

The standalone value model predicted winners worse than calibrated search on the
logged decisions. The combined model's smaller log-loss estimate had an interval
that crossed zero (§2.4). The tested value model gives no basis for replacing
full rollouts. The proposed policy model would rank moves, which the
winner-prediction test did not measure.

## 8. Open questions after the campaign

- How much strength comes from search overriding the default? The campaign
  measured the override rates for the reference audit and the `prior` rematch,
  while the strength contribution of those overrides remains open.
- Can a policy model trained on paired-search decisions improve the root or the
  simulations at equal work? The fit split measured the existing fitted values.
  The value test measured winner prediction from positions.
- Does the strength gain from 3M to 10M persist beyond 10M? The 30M match left
  the gain uncertain. The reference audit was for the pre-`bonus` champion.
- How often does `bonus` change the reported odd play in decided positions? The
  match and suite measured game outcomes and known blunders. The app and ladder
  now also enable `cede`, measured separately (§6.11).
- The campaign left `hold`'s isolated strength and the cause of the earlier
  `snapcaster-sorcery-speed` regression unmeasured. It also left open whether a
  broader set of candidate attacks and blocks would help the combat planner.
- Do the expert's matchup-specific rules still add strength to the current
  search? The December 3 audit measured +5 Elo [−24, +34], so an effect of up to
  about 30 Elo in either direction remains possible (§6.12).
