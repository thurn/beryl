### The game log.
###
### Rules for every file in this folder (the build script of vellum_messages reads them all):
### - Each message id is lowercase words joined by hyphens and starts with its area.
### - The English text is the old text, character for character. A comment directly above
###   a message cites the MTG Arena recording and time its wording comes from, or says it is
###   composed.
### - A count that changes a word uses a plural selector on the number: { $count -> ... }.
### - Mana and tap symbols are written as quoted text, { "{T}" }, so the output is unchanged.
### - A variable that the client adds when it formats is declared directly above the message
###   with "# client: picked, of"; the constructor takes every other variable.
### - An English fragment passed as a hole is a nested message with its own id, written
###   { other-message-id }. Lists and possessives come from the formatter's functions.
### - Text that is data (a card's name, a player's name) is a variable, never a message.

# Composed.
log-dealt = Dealt opening hands. { log-plays-first }

# Composed.
log-plays-first = { $player } plays first

## The game log's lines, from a view's events.
## Composed: Arena's log is not a list of sentences, so these follow the wording the client has
## always shown, which the sentences of the web interface's log gave it.

# Composed: a player as the subject of a line.
log-who-you = You
# Composed: the opponent as the subject of a line.
log-who-opponent = Opponent
# Composed: a player as the object of a line.
log-whom-you = you
# Composed: the opponent as the object of a line.
log-whom-opponent = Opponent
# Composed: whose turn or card, for the viewer.
log-whose-you = your
# Composed: whose turn or card, for the opponent.
log-whose-opponent = { POSSESSIVE("Opponent") }
# Composed: whose library a card went to, for the viewer, where the opponent's is "their".
log-their-you = your
# Composed: whose library a card went to, for the opponent.
log-their-opponent = their

# Composed: a card the viewer never saw named.
log-a-card = a card
# Composed: an ability on the stack that is not found.
log-an-ability = an ability
# Composed: an ability named by the card it is printed on.
log-ability-of = { $name }'s ability

# Composed: the turn's heading.
log-turn = Turn { $number }: { $whose } turn

# Composed: `$aimed` is `log-targeting`, or empty.
log-cast = { $who } cast { $card }{ $aimed }
# Composed: the targets of a spell or ability, after its name.
log-targeting = { " " }targeting { $targets }

log-scry = { $who } put { $top } on top and { $bottom } on bottom
log-scry-choice = Scry · { $top } top · { $bottom } bottom
log-surveil = { $who } put { $top } on top and { $graveyard } into the graveyard
log-surveil-choice = Surveil · { $top } top · { $graveyard } graveyard

log-drew =
    { $who } drew { $count ->
        [one] a card
       *[other] { $count } cards
    }

log-damage = { $source } dealt { $amount } damage to { $target }
log-life-gain = { $who } gained { $amount } life
log-life-loss = { $who } lost { $amount } life

# Composed: a kind of counter and how many.
log-counters =
    { $count ->
        [one] a { $name } counter
       *[other] { $count } { $name } counters
    }
log-counters-got = { $card } got { $counters }
log-counters-lost = { $card } lost { $counters }

log-attacked = { $who } attacked with { $attackers }
log-gained-control = { $who } gained control of { $card }
# Composed: `$card`'s own name is followed by 's whatever it ends with.
log-coin-won = { $who } won { $card }'s coin flip
log-coin-lost = { $who } lost { $card }'s coin flip
log-chose = { $who } chose { $value }
# Composed: a die a spell or ability had a player roll, as "You rolled 14 on a d20".
log-rolled = { $who } rolled { $result } on a d{ $sides }

log-lost-game = { $who } lost the game
log-lost-game-life = { $who } lost the game at { $life } life
log-lost-game-library = { $who } lost the game drawing from an empty library
log-lost-game-effect = { $who } lost the game to a card's effect
log-lost-game-concede = { $who } lost the game by conceding
log-won-game = { $who } won the game
# A combo shortcut's run: the card whose loop the session repeated, and how many times.
log-loop = { $card } loop: { $count } times

# Composed: one kind of token created, with how many of it.
log-token =
    { $count ->
        [one] a { $name }
       *[other] { $count } { $name }s
    }
log-created = { $who } created { $tokens }

log-triggered = { $name } triggered{ $aimed }
log-activated = { $who } activated { $name }{ $cost }{ $aimed }
# Composed: a loyalty ability's cost, after its name.
log-loyalty-cost = { " " }{ $cost }

log-played = { $who } played { $card }
log-resolved = { $card } resolved
log-countered = { $card } was countered
log-destroyed = { $card } was destroyed
log-sacrificed = { $who } sacrificed { $card }
log-discarded = { $who } discarded { $card }
log-returned-to-hand = { $card } returned to { $whose } hand
log-put-into-hand = { $card } was put into { $whose } hand
log-entered = { $card } entered the battlefield
log-to-graveyard = { $card } went to the graveyard
log-put-into-graveyard = { $card } was put into { $whose } graveyard
log-exiled = { $card } was exiled
log-put-into-library = { $card } was put into { $whose } library
log-put-top = { $who } put { $card } on the top of { $their } library
log-put-bottom = { $who } put { $card } on the bottom of { $their } library
log-choice-top = Top of Library
log-choice-bottom = Bottom of Library
