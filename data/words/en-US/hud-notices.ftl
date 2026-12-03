### The notices on the table: the turn banner, pills beside a life total, and the manual
### table's banners.
###
### The rules at the top of hud.ftl hold here.

# Arena: 2VW6ZzmS8U4 12:47.0 (the banner when the turn changes to the viewer's).
hud-notices-your-turn = Your Turn
# Arena: 2VW6ZzmS8U4 12:47.0 (as `hud-notices-your-turn`, for the opponent). `$owner` is
# `hud-notices-opponent`.
hud-notices-opponent-turn = { POSSESSIVE($owner) } Turn

# Composed: how a banner names the viewer.
hud-notices-you = You
# Composed: how a banner names the other player.
hud-notices-opponent = Opponent

# Composed: the pill beside a life total after a scry.
hud-notices-scry = Scry: { $top } top, { $bottom } bottom.
# Composed: as `hud-notices-scry`, after a surveil.
hud-notices-surveil = Surveil: { $top } top, { $graveyard } graveyard.
# Composed: the pill that says which end of their library the opponent put a card on.
hud-notices-top = Top
# Composed: as `hud-notices-top`.
hud-notices-bottom = Bottom

# Composed: the banner's title for a coin flip no card is named for.
hud-notices-coin-flip = Coin flip
# Composed: the line under a coin flip's title when the flip was won. `$who` is `hud-notices-you`
# or `hud-notices-opponent`.
hud-notices-coin-won = { $who } won the flip
# Composed: as `hud-notices-coin-won`, when it was lost.
hud-notices-coin-lost = { $who } lost the flip

# Composed: the manual table's banners.
hud-notices-shuffled = Shuffled
# Composed: as `hud-notices-shuffled`. `$to` is the number of the log entry.
hud-notices-rewound = Rewound to { $to }
# Composed: as `hud-notices-shuffled`. `$name` is the active player's name.
hud-notices-table-turn = { POSSESSIVE($name) } turn
# Composed: as `hud-notices-shuffled`.
hud-notices-game = Game { $number }

# Composed: the manual table's roll banners. One two-sided roll is heads or tails.
hud-notices-heads = Heads
# Composed: as `hud-notices-heads`.
hud-notices-tails = Tails
# Composed: a roll's title for one die.
hud-notices-rolled = Rolled { $result } (d{ $sides })
# Composed: a roll's title for several dice.
hud-notices-rolled-dice = Rolled dice (d{ $sides })
# Composed: as `hud-notices-rolled-dice`, for several two-sided rolls.
hud-notices-flipped-coins = Flipped coins
# Composed: a seat's result in the roll that decides who goes first. `$name` is `hud-notices-you`
# or the other player's name.
hud-notices-roll-seat = { $name }: { $result }

# Composed: the manual table's banner for the phase a player selected.
hud-notices-phase-untap = Untap
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-upkeep = Upkeep
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-draw = Draw
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-first-main = First main
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-beginning-of-combat = Beginning of combat
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-declare-attackers = Declare attackers
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-declare-blockers = Declare blockers
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-combat-damage = Combat damage
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-end-of-combat = End of combat
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-second-main = Second main
# Composed: as `hud-notices-phase-untap`.
hud-notices-phase-end = End step
