### The manual table's assists: the proposals offered at the start of a turn and after combat,
### the state nudge labels, and the summary a library flow writes to the log.
###
### The rules at the top of table.ftl hold here. Arena has no manual table, so every message in
### this file is composed in the wording the assists have always used. Card names are variables.

# Composed: the title of the proposal the turn upkeep assist offers.
table-assist-title-upkeep = Turn upkeep

# Composed: the title of the proposal the combat assist offers.
table-assist-title-combat = Combat

# Composed: the proposal line that untaps a card the viewer knows.
table-assist-untap = Untap { $name }

# Composed: the proposal line that untaps a card the viewer does not know.
table-assist-untap-a-card = Untap a card

# Composed: the proposal line that draws the turn's card.
table-assist-draw = Draw a card

# Composed: the last proposal line of the turn upkeep.
table-assist-first-main = Go to first main

# Composed: the combat proposal line for a planeswalker that is attacked.
table-assist-loses-loyalty = { $name } loses { $lost } loyalty

# Composed: the combat proposal line for a creature that dies.
table-assist-dies = { $name } dies

# Composed: the combat proposal line for a creature that is dealt damage and survives.
table-assist-takes = { $name } takes { $damage }

# Composed: the combat proposal line for a player who loses life.
table-assist-seat-loses = Seat { $seat } loses { $amount }

# Composed: the combat proposal line for a player who gains life.
table-assist-seat-gains = Seat { $seat } gains { $amount }

# Composed: the last proposal line of combat.
table-assist-end-of-combat = Go to end of combat

# Composed: the name of a card in a combat line when the card has no name.
table-assist-a-card = A card

# Composed: the nudge on a creature that has lethal damage or no toughness.
table-assist-label-graveyard = Move to graveyard

# Composed: the nudge on a planeswalker with no loyalty.
table-assist-label-no-loyalty = No loyalty

# Composed: the nudge on each of two legendary permanents of one name under one controller.
table-assist-label-legend-rule = Legend rule

# Composed: the nudge on a player's life total when it is zero or less.
table-assist-label-concede = Concede

# Composed: the log line of a scry that was sorted.
table-assist-scried = Scried { $count }: { $top } on top, { $bottom } on the bottom

# Composed: the log line of a surveil that was sorted.
table-assist-surveilled = Surveilled { $count }: { $top } on top, { $bottom } in the graveyard

# Composed: the log line of a look at the top cards that was sorted.
table-assist-looked = Looked at { $count }: { $top } on top
