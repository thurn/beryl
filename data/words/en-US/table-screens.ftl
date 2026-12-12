### The start screen's ways onto a manual table and the manual table's guided start.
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

# Composed: the button that opens the form for hosting a table.
table-entry-host-table = Host a table

# Composed: the button that opens the form for joining a table.
table-entry-join-table = Join a table

# Composed: the button that opens a table with one seat.
table-entry-solo-table = Solo table

# Composed: the button that opens a table against the computer.
table-entry-play-ai = Play against AI

# Composed: groups the manual table options apart from engine games.
table-entry-manual = Manual tables

# Composed: the tables the player can reopen.
table-entry-saved = Saved tables

# Composed: the button that resumes a saved table.
table-entry-resume = Resume table

# Composed: a saved table's host and guest.
table-entry-saved-names = { $host } · { $guest }

# Composed: shown when the saved tables could not be read.
table-entry-saved-error = Could not load saved tables.

# Composed: the button of the host form that opens the table.
table-entry-host = Host

# Composed: the button of the join form that opens the table.
table-entry-join = Join

# Composed: the button that closes the host or join form.
table-entry-cancel = Cancel

# Composed: the label of the player's name field.
table-entry-name = Name

# Composed: the label of the invite code field.
table-entry-invite-code = Invite code

# Composed: the switch for hosting only on this computer.
table-entry-local-only = Local only

# Composed: shown when a table did not open and its session gave no reason.
table-entry-could-not-open = Could not open the table.

# Composed: the button that skips the choice of who plays first.
table-opening-skip = Skip

# Composed: the title while the cards to put on the bottom are chosen.
table-opening-put-on-bottom = Put on the bottom

# Composed: the title of the first opening hand.
table-opening-hand = Opening hand

# Composed: the title of a hand after a mulligan.
table-opening-mulligan-to = Mulligan to { $size }

# Composed: the button that finishes choosing the cards for the bottom.
table-opening-done = Done

# Composed: the button that keeps the opening hand.
table-opening-keep = Keep

# Composed: the button that takes a mulligan.
table-opening-mulligan = Mulligan
