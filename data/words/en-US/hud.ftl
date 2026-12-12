### Notices, banners, viewers and counters on the table.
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

# Arena: 2VW6ZzmS8U4 12:47.0, 3SEgIYXJgdQ 7:04.5.
hud-library = Library

# Arena: RwKoGGUmw2k 23:00.5, gIhJjyoJ0_M 27:44.0.
hud-graveyard = Graveyard

# Composed: on a dungeon's plate beside a player's portrait while its card has no face loaded.
hud-badge-dungeon = Dungeon
# Composed: as `hud-badge-dungeon`, on an emblem's plate.
hud-badge-emblem = Emblem
# Composed: after an emblem's card for two or more of the same name, as a pile of lands counts
# its cards.
hud-badge-count = x{ $count }

# Composed: Arena has no combo shortcut. The button at a priority that repeats a loop of the
# viewer's cards for them; `$card` is the name of the card the loop repeats.
hud-combo = Combo: { $card }
# Composed: as `hud-combo`, over the stepper that picks how many times the loop repeats.
hud-combo-times = How many times?
# Composed: as `hud-combo`, under "Done" on the stepper's button, as an X's says "X = 2".
hud-combo-count =
    { $count ->
        [one] Once
       *[other] { $count } times
    }
