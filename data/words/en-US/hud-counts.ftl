### The counts on the table: a life change, the damage a player stands to take, and the
### counters listed over a life total.
###
### The rules at the top of hud.ftl hold here.

# Composed: the number that floats up from a life total that rose. `$by` is how much.
hud-counts-gain = +{ $by }
# Composed: as `hud-counts-gain`, for a life total that fell.
hud-counts-loss = -{ $by }
# Composed: the badge of the combat damage a player stands to take, as the web's `Incoming` writes
# it, with the minus sign U+2212.
hud-counts-incoming = −{ $damage }

# Composed: one counter in the list the pointer over a life total shows.
hud-counts-counter = { $count } { $name }
# Composed: as `hud-counts-counter`, for the dungeons a player completed (CR 309.7), with
# their names, each once, so a player can tell which ones.
hud-counts-dungeons =
    { $count ->
        [one] { $count } dungeon completed: { $name }
       *[other] { $count } dungeons completed: { $name }
    }
