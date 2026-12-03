### The manual table's log: one line per entry in a seat's history, and the lines for a player
### joining or leaving.
###
### The rules at the top of table.ftl hold here. Arena has no manual table, so every message in
### this file is composed. Card names are variables: a name the viewer may not know is replaced by
### `table-log-a-card` in the copy of the line shown once that card is hidden again.

## Shared fragments.

# Composed: a whole line, the sentence (or sentences) of `$text` with the closing period.
table-log-line = { $text }.

# Composed: a sentence about cards the acting player looked at, before its period.
table-log-seen = { $text } (seen)

# Composed: the line of an undo, which wraps the undone line's sentence.
table-log-undid = Undid: { $line }

# Composed: two sentences of one line, as in "Kept the opening hand. Moved to untap".
table-log-then = { $first }. { $then }

# Composed: a card the viewer does not know, in place of its name.
table-log-a-card = a card

# Composed: an ability on the stack the viewer does not know.
table-log-an-ability = an ability

# Composed: how many cards, where the cards are not named.
table-log-cards =
    { $count ->
        [one] { $count } card
       *[other] { $count } cards
    }

# Composed: the viewer, in the middle of a sentence.
table-log-you = you

# Composed: a player other than the viewer, by seat number.
table-log-seat = Seat { $seat }

# Composed: the viewer's zones.
table-log-your-hand = your hand
# Composed.
table-log-your-library = your library
# Composed.
table-log-your-graveyard = your graveyard
# Composed.
table-log-your-exile = your exile
# Composed.
table-log-your-sideboard = your sideboard

# Composed: another player's zones; `$owner` is `table-log-seat`.
table-log-hand-of = { POSSESSIVE($owner) } hand
# Composed.
table-log-library-of = { POSSESSIVE($owner) } library
# Composed.
table-log-graveyard-of = { POSSESSIVE($owner) } graveyard
# Composed.
table-log-exile-of = { POSSESSIVE($owner) } exile
# Composed.
table-log-sideboard-of = { POSSESSIVE($owner) } sideboard

# Composed.
table-log-the-stack = the stack
# Composed.
table-log-the-battlefield = the battlefield

# Composed: the phases and steps, as `table-log-moved-to` names them.
table-log-phase-untap = untap
# Composed.
table-log-phase-upkeep = upkeep
# Composed.
table-log-phase-draw = draw
# Composed.
table-log-phase-first-main = first main
# Composed.
table-log-phase-beginning-of-combat = beginning of combat
# Composed.
table-log-phase-declare-attackers = declare attackers
# Composed.
table-log-phase-declare-blockers = declare blockers
# Composed.
table-log-phase-combat-damage = combat damage
# Composed.
table-log-phase-end-of-combat = end of combat
# Composed.
table-log-phase-second-main = second main
# Composed.
table-log-phase-end = end step

## Moving cards.

# Composed.
table-log-cast = Cast { $card }
# Composed.
table-log-played = Played { $card } from { $from }
# Composed.
table-log-resolved = Resolved { $card } from { $from }
# Composed: `$to` is one of the four destinations below.
table-log-put = Put { $card } from { $from } { $to }
# Composed: `$cards` is `table-log-cards`.
table-log-face-down-cards = { $cards } face down
# Composed.
table-log-on-top = on top of { $pile }
# Composed.
table-log-on-bottom = on the bottom of { $pile }
# Composed: the depth is not a plural, as it never was.
table-log-from-top = { $depth } cards from the top of { $pile }
# Composed.
table-log-into = into { $pile }

## Changing cards.

# Composed.
table-log-mana-payment = Requested a mana payment
# Composed.
table-log-reordered = Reordered { $cards } in { $pile }
# Composed.
table-log-changed-row = Changed the row for { $cards }
# Composed.
table-log-gave = Gave control of { $cards } to { $player }
# Composed.
table-log-untapped-all = Untapped all permanents
# Composed.
table-log-tapped = Tapped { $cards }
# Composed.
table-log-untapped = Untapped { $cards }
# Composed.
table-log-turned-down = Turned { $cards } face down
# Composed.
table-log-turned-up = Turned { $cards } face up
# Composed.
table-log-skip-untap = Set { $cards } to skip untap
# Composed.
table-log-untap-again = Set { $cards } to untap
# Composed.
table-log-peeked = Peeked at face-down cards
# Composed: `$change` is one of the three counter changes below.
table-log-counters-on = { $change } on { $cards }
# Composed: as `table-log-counters-on`, for a player's counters.
table-log-counters-for = { $change } for { $player }
# Composed: the count is not a plural, as it never was.
table-log-added-counters = Added { $count } { $name } counters
# Composed.
table-log-removed-counters = Removed { $count } { $name } counters
# Composed.
table-log-set-counters = Set { $name } counters to { $count }
# Composed: the name of a counter whose label is unknown or private.
table-log-unnamed-counter = a
# Composed.
table-log-set-stats = Set { $cards } to { $power }/{ $toughness }
# Composed.
table-log-cleared-stats = Cleared power and toughness for { $cards }
# Composed.
table-log-set-damage = Set damage on { $cards } to { $damage }
# Composed.
table-log-annotated = Annotated { $cards }
# Composed.
table-log-attached = Attached { $cards } to { $host }
# Composed.
table-log-detached = Detached { $cards }
# Composed.
table-log-token-copy = Created a token copy of { $cards }
# Composed.
table-log-tokens =
    { $count ->
        [one] Created { $count } token
       *[other] Created { $count } tokens
    }
# Composed.
table-log-ability = Put an ability on the stack
# Composed.
table-log-removed = Removed { $cards }
# Composed.
table-log-you-choose = You choose play or draw
# Composed.
table-log-chooses = { $player } chooses play or draw

## Libraries and hands.

# Composed.
table-log-drew-nothing = Drew from an empty library
# Composed.
table-log-drew = Drew { $cards }
# Composed.
table-log-stacked = Put { $cards } on the stack
# Composed.
table-log-mulliganed = Mulliganed and drew { $cards }
# Composed: `$part` is a zone or one of the two portions below.
table-log-shuffled = Shuffled { $part }
# Composed.
table-log-looked = Looked at { $part }
# Composed.
table-log-top-of = the top { $cards } of { $pile }
# Composed.
table-log-bottom-of = the bottom { $cards } of { $pile }
# Composed: `$what` is a zone or one of the two below; `$players` is a player or a list.
table-log-revealed = Revealed { $what } to { $players }
# Composed.
table-log-at-random = { $cards } at random from { $pile }
# Composed.
table-log-cards-from = cards from { $pile }
# Composed: two players a card was revealed to.
table-log-players = { LIST($first, $second) }
# Composed.
table-log-lent = Lent { $pile } to { $player }
# Composed.
table-log-kept-revealed = Kept revealed the top card of { $pile }
# Composed.
table-log-stopped-revealing = Stopped revealing the top card of { $pile }
# Composed.
table-log-started-looking = Started looking at the top card of { $pile }
# Composed.
table-log-stopped-looking = Stopped looking at the top card of { $pile }
# Composed.
table-log-sorted = Sorted { $pile }

## Players, turns and the game.

# Composed.
table-log-set-life = Set life
# Composed.
table-log-set-life-for = Set life for { $player } to { $life }
# Composed: `$phase` is one of the phase messages above.
table-log-moved-to = Moved to { $phase }
# Composed.
table-log-your-turn = Started your turn
# Composed.
table-log-turn-for = Started the turn for { $player }
# Composed: a coin flip whose result the viewer does not see.
table-log-flipped-coin = Flipped a coin
# Composed: a die roll whose result the viewer does not see.
table-log-rolled-dice = Rolled dice
# Composed: `$results` is a result or `table-log-results`.
table-log-flipped =
    { $count ->
        [one] Flipped a coin: { $results }
       *[other] Flipped coins: { $results }
    }
# Composed: as `table-log-flipped`.
table-log-rolled =
    { $count ->
        [one] Rolled a die: { $results }
       *[other] Rolled dice: { $results }
    }
# Composed.
table-log-heads = heads
# Composed.
table-log-tails = tails
# Composed: the results of a roll or flip, in order.
table-log-results = { $first }, { $rest }
# Composed.
table-log-arrow = Drew an arrow from { $from } to { $to }
# Composed.
table-log-cleared-arrows = Cleared arrows
# Composed.
table-log-loaded-deck = Loaded a deck ({ $sideboard } in sideboard)
# Composed.
table-log-sideboarded = Sideboarded
# Composed.
table-log-ready = Ready
# Composed.
table-log-cleared-ready = Cleared readiness
# Composed.
table-log-settings = Changed game settings
# Composed.
table-log-dealt-you-first = Dealt opening hands. You play first
# Composed.
table-log-dealt = Dealt opening hands. { $player } plays first
# Composed.
table-log-started = Started the game
# Composed.
table-log-kept = Kept the opening hand
# Composed: the cards a player put back after keeping, whose names stay private.
table-log-put-bottom = Put { $cards } on the bottom
# Composed.
table-log-ended = Ended the game. { $player } won
# Composed.
table-log-ended-no-result = Ended the game. No result
# Composed.
table-log-assist-on = Enabled an assist
# Composed.
table-log-assist-off = Disabled an assist
# Composed.
table-log-closed-viewer = Closed the pile viewer
# Composed.
table-log-flow = Opened a library flow
# Composed.
table-log-batch =
    { $count ->
        [one] Applied a batch of { $count } action
       *[other] Applied a batch of { $count } actions
    }

## Players joining and leaving. These are whole lines, with their periods.

# Composed.
table-log-joined = Joined the game.
# Composed.
table-log-left = Left the game.
# Composed.
table-log-lost = Lost connection.
# Composed.
table-log-restored = Restored connection.
