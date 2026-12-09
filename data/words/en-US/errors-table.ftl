### Failures of the manual table's session: the computer opponent stopping, a table connection
### that cannot be made, and a deck that cannot be read.
###
### The rules at the top of table.ftl hold here. Arena has no manual table, so every message in
### this file is composed in the wording the session has always used.

# Composed: why the computer opponent cannot take a step now.
error-table-finish-choice = Finish the current choice first.

# Composed: as `error-table-finish-choice`.
error-table-start-game = Start a game first.

# Composed: as `error-table-finish-choice`.
error-table-clear-stack = Clear the stack first.

# Composed: the computer opponent's table stopped on a refused step. Each message below is the
# step that was refused.
error-table-opening-refused = The opening choice was refused.

# Composed: as `error-table-opening-refused`.
error-table-pass-turn = Could not pass the turn.

# Composed: as `error-table-opening-refused`.
error-table-advance-phase = Could not advance the phase.

# Composed: as `error-table-opening-refused`.
error-table-ai-untap = Could not untap the AI's cards.

# Composed: as `error-table-opening-refused`.
error-table-ai-advance-to-draw = Could not advance to draw.

# Composed: as `error-table-opening-refused`.
error-table-ai-draw = Could not draw for the AI.

# Composed: as `error-table-opening-refused`.
error-table-ai-leave-main = Could not leave the AI's main phase.

# Composed: as `error-table-opening-refused`.
error-table-ai-start-attack = Could not start the AI's attack.

# Composed: as `error-table-opening-refused`.
error-table-ai-declare-attackers = Could not declare the AI's attackers.

# Composed: as `error-table-opening-refused`.
error-table-ai-finish-combat = Could not finish the AI's combat.

# Composed: as `error-table-opening-refused`.
error-table-ai-pass-turn = Could not pass the AI's turn.

# Composed: as `error-table-opening-refused`.
error-table-ai-land-refused = The AI's land play was refused.

# Composed: as `error-table-opening-refused`.
error-table-ai-spell-refused = The AI's spell was refused.

# Composed: as `error-table-opening-refused`.
error-table-ai-blockers-refused = The AI's blockers were refused.

# Composed: as `error-table-opening-refused`.
error-table-finish-combat = Could not finish combat.

# Composed: as `error-table-opening-refused`.
error-table-damage-refused = Combat damage was refused.

# Composed: as `error-table-opening-refused`.
error-table-advance-to-damage = Could not advance to damage.

# Composed: as `error-table-opening-refused`.
error-table-record-result = Could not record the game result.

# Composed: the notice under the computer opponent's table while combat damage waits.
error-table-resolve-damage = Resolve combat damage manually.

# Composed: the table connection asked for internet play in a build without it.
error-table-no-internet = This build has no internet play.

# Composed: the table connection asked to host on a device that cannot.
error-table-no-hosting = Hosting is not available on this device.

# Composed: the invite code the player entered cannot be read.
error-table-invalid-invite = Invalid invite code.

# Composed: the joined table's record is missing on resume.
error-table-joined-not-found = The joined table was not found.

# Composed: a build that opens no in-process tables was asked to open one.
error-table-no-memory = This build cannot open in-process tables.

# Composed: the relay address the player entered is not a web address.
error-table-invalid-relay = The Vellum relay URL is invalid.

# Composed: a failure of the machine, with its own description as `cause`.
error-table-cause = { $cause }

# Composed: the deck import was given both or neither of the text and the Cockatrice file.
error-table-deck-source = Provide either deck text or a Cockatrice deck.

# Composed: the deck file's extension is not one Vellum reads.
error-table-deck-extension = Choose a .txt, .dec or .cod deck file.

# Composed: the pasted Cockatrice deck cannot be read.
error-table-deck-invalid-cod = Invalid Cockatrice deck

# Composed: a deck was saved without a name.
error-table-deck-needs-name = A saved deck needs a name

# Composed: a deck file that could not be read, `path` being the file and `cause` the reason.
error-table-deck-file = { $path }: { $cause }

# Composed: the host sent a lobby that this app cannot read, with the reader's own description.
error-table-lobby-unreadable = Could not read the host's lobby view: { $cause }

# Composed: the host sent a table update that this app cannot read.
error-table-update-unreadable = Could not read the host's table update: { $cause }

# Composed: the host's update had no manual table in it.
error-table-no-manual-table = The host did not send a manual table.
