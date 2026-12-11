### The names of the choices the engine session offers: each candidate answer of a decision, as
### a button, a hover choice or the agent's report names it.
###
### The rules at the top of prompts.ftl hold here. A card's name is the variable `$card`, as text;
### where the viewer cannot see the card the session passes `prompt-candidate-hidden-card`
### instead. Mana symbols (`{W}`, `{2}{U}`) and loyalty costs (`+1`, `−2`) are passed as text.

# Composed: a card the viewer cannot see, named where a choice names a card.
prompt-candidate-hidden-card = a hidden card

# Composed: the recordings' games begin with the choice made.
prompt-candidate-play = Play
# Composed: as `prompt-candidate-play`.
prompt-candidate-draw = Draw

# Arena: 0VsYGs88NXA 16:58.0, UrGalw_f35w 16:04.5 ("Keep 7"). The number is how many cards the
# hand keeps.
prompt-candidate-keep = Keep { $count }
# Arena: 0VsYGs88NXA 16:58.0, UrGalw_f35w 16:04.5.
prompt-candidate-mulligan = Mulligan
# Composed: from Arena's "Mulligan" (0VsYGs88NXA 16:58.0).
prompt-candidate-free-mulligan = Free Mulligan

# Composed: the answers to a question that the prompt words as "Yes" or "No" where it has no
# words of its own.
prompt-candidate-yes = Yes
# Composed: as `prompt-candidate-yes`.
prompt-candidate-no = No

# Composed: playing a land.
prompt-candidate-play-card = Play { $card }
# Composed: casting a spell.
prompt-candidate-cast = Cast { $card }
# Composed: casting a spell in one of its ways, which `$options` says, as " with kicker {2}".
prompt-candidate-cast-with = Cast { $card }{ $options }

# Composed: two parts of a choice's name written one after the other, as two ways of casting
# (" with kicker {1} with overload {4}").
prompt-candidate-joined = { $first }{ $rest }
# Composed: two parts of a cost, as Oracle text writes a cost: "{2}, exile a blue card".
prompt-candidate-cost-and = { $first }, { $rest }

# Composed: a way of casting, after the spell's name. The words begin with a space, which the
# quoted text keeps.
prompt-candidate-face-down = { " face down" }
# Composed: as `prompt-candidate-face-down`.
prompt-candidate-with-flashback = { " with flashback" }
# Composed: as `prompt-candidate-face-down`.
prompt-candidate-with-escape = { " with escape" }
# Composed: as `prompt-candidate-face-down`.
prompt-candidate-prototyped = { " prototyped" }
# Composed: as `prompt-candidate-face-down`; `$options` is the other ways, or nothing.
prompt-candidate-without-paying = { $options } without paying its mana cost
# Composed: as `prompt-candidate-face-down`, with the way's mana cost.
prompt-candidate-with-kicker = { " with kicker " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-offspring = { " with offspring " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-dash = { " with dash " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-warp = { " with warp " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-miracle = { " with miracle " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-overload = { " with overload " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-mutate = { " with mutate " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`.
prompt-candidate-with-buyback = { " with buyback " }{ $cost }
# Composed: as `prompt-candidate-with-kicker`, with the number of time counters first.
prompt-candidate-with-impending = { " with impending " }{ $count }, { $cost }
# Composed: as `prompt-candidate-face-down`, with the parts of the evoke cost.
prompt-candidate-with-evoke = { " with evoke, " }{ $costs }
# Composed: as `prompt-candidate-face-down`, with the parts of an alternative cost.
prompt-candidate-for = { " for " }{ $costs }

# Composed: paying life as part of a cost, as Oracle text writes it.
prompt-candidate-life = { $count } life
# Composed: exiling a card as part of a cost, as Oracle text writes it.
prompt-candidate-exile-card = exile a card
# Composed: as `prompt-candidate-exile-card`, where the card must be one of some colors. The
# colors are `prompt-candidate-colors`.
prompt-candidate-exile-colored = exile a { $colors } card
# Composed: up to five colors joined as a list with "or" ("white or blue"). The session passes
# an empty text for each color it does not name, and the list leaves it out.
prompt-candidate-colors = { LIST($first, $second, $third, $fourth, $fifth, type: "or") }
# Composed: a color as card text names it.
prompt-candidate-white = white
# Composed: as `prompt-candidate-white`.
prompt-candidate-blue = blue
# Composed: as `prompt-candidate-white`.
prompt-candidate-black = black
# Composed: as `prompt-candidate-white`.
prompt-candidate-red = red
# Composed: as `prompt-candidate-white`.
prompt-candidate-green = green

# Composed: an activated ability, by its card and its cost as Oracle text writes it.
prompt-candidate-activate-cost = { $card }: { $cost }
# Composed: an activated ability whose cost the viewer cannot see.
prompt-candidate-activate = Activate { $card }
# Composed: the cost of an activated ability with no cost to write.
prompt-candidate-activate-free = Activate
# Arena: 0VsYGs88NXA 27:51.75 ("Ninjutsu" over the ability's frame in the card's Choose One).
prompt-candidate-ninjutsu = Ninjutsu
# Composed: a crew cost, as Oracle text writes it.
prompt-candidate-crew = Crew { $power }
# Composed: a waterbend cost, as Oracle text writes it.
prompt-candidate-waterbend = Waterbend { $mana }
# Composed: a cost that sacrifices the permanent, as Oracle text writes it.
prompt-candidate-sacrifice-this = Sacrifice this
# Composed: a cost that discards the card, as Oracle text writes it.
prompt-candidate-discard-this = Discard this card
# Composed: a cost that removes a counter, as Oracle text writes it. `$counter` is the
# counter's name ("story").
prompt-candidate-remove-counter = Remove a { $counter } counter
# Composed: a cost that removes two or more counters of one kind, as Oracle text writes it.
# `$count` is how many and `$counter` the counter's name ("+1/+1").
prompt-candidate-remove-counters = Remove { $count } { $counter } counters

# Composed: a mana ability that taps its permanent, with the mana it makes.
prompt-candidate-tap-for = Tap { $card } for { $mana }
# Composed: a mana ability that sacrifices its permanent, with the mana it makes.
prompt-candidate-sacrifice-for = Sacrifice { $card } for { $mana }
# Composed: spending mana from the pool.
prompt-candidate-spend = Spend { $mana }

# Composed: a number chosen from a list of numbers.
prompt-candidate-number = { $number }

# Composed: turning a manifested card with morph face up by paying its mana cost.
prompt-candidate-pay-mana-cost = Pay mana cost
# Composed: as `prompt-candidate-pay-mana-cost`, by paying its morph cost.
prompt-candidate-pay-morph-cost = Pay morph cost
# Composed: one of several ways to pay, counted from 1.
prompt-candidate-payment = Payment { $number }

# Composed: the viewer, chosen as a player.
prompt-candidate-you = You
# Composed: the viewer's opponent, chosen as a player.
prompt-candidate-your-opponent = Your opponent

# Composed: attacking with a creature.
prompt-candidate-attack-with = Attack with { $card }
# Composed: attacking with every creature that has the same name.
prompt-candidate-attack-with-every = Attack with every { $card }
# Composed: attacking with the first creature of a band.
prompt-candidate-start-band = Start a band with { $card }
# Composed: attacking with a creature in the band that `$leader` started.
prompt-candidate-attack-in-band = Attack with { $card } in { POSSESSIVE($leader, "’") } band
# Composed: attacking the viewer.
prompt-candidate-attack-you = Attack you
# Composed: attacking the viewer's opponent.
prompt-candidate-attack-opponent = Attack your opponent
# Composed: attacking a planeswalker.
prompt-candidate-attack = Attack { $card }
# Composed: blocking with a creature.
prompt-candidate-block-with = Block with { $card }
# Composed: assigning lethal damage to a creature, in damage assignment order.
prompt-candidate-lethal = Assign lethal damage to { $card }

# Composed: an ability on the stack, chosen as a target, by its source.
prompt-candidate-ability-of = { POSSESSIVE($card) } ability
# Composed: an ability on the stack whose source is not known.
prompt-candidate-ability = Ability
# Composed: putting a waiting triggered ability on the stack.
prompt-candidate-trigger = Put { POSSESSIVE($card) } trigger on the stack
# Composed: turning a face-down permanent face up.
prompt-candidate-turn-face-up = Turn { $card } face up
# Composed: from "Pay {1} to put into hand" on Arena's companion button (_IBqPx0gcag 5:05).
# `$card` is the companion's name, or `prompt-candidate-companion-unnamed`.
prompt-candidate-companion = Put { $card } into your hand
# Composed: a companion whose name is not known.
prompt-candidate-companion-unnamed = companion
