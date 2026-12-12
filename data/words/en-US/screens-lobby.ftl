### The manual table's lobby: its heading, match summary, deck picker, sideboard swap, assist
### switches and game settings.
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

# Composed: the lobby's heading.
screen-lobby-table = Table

# Composed: the button that leaves the table and goes back to the start screen.
screen-lobby-leave = Leave table

# Composed: the question before closing a connected manual table.
screen-lobby-confirm-leave = Leave this table?

# Composed: the deck's name while none is loaded, and a seat's deck in the match.
screen-lobby-no-deck = No deck loaded

# Composed: the deck's name while a deck is loaded that the lobby has no name for.
screen-lobby-deck-loaded = Deck loaded

# Composed: the card counts of a loaded deck.
screen-lobby-counts = { $main } main · { $side } sideboard

# Composed: the section of the viewer's deck.
screen-lobby-deck = Deck

# Composed: the button that opens the deck picker on the saved decks.
screen-lobby-change = Change

# Composed: the button that opens the sideboard swap, and the section's name of the swap's
# sideboard half.
screen-lobby-sideboard = Sideboard

# Composed: the button that unloads the loaded deck.
screen-lobby-unload = Unload deck

# Composed: the heading over the names of cards in the decklist that were not found.
screen-lobby-unknown-cards = Unknown cards

# Composed: the deck picker's section while it picks the computer opponent's deck.
screen-lobby-choose-opponent-deck = Choose opponent deck

# Composed: the deck picker's section while it picks the viewer's deck.
screen-lobby-choose-deck = Choose a deck

# Composed: while the lobby waits for the list from the local library.
screen-lobby-reading-decks = Loading decks…

# Composed: the library has no saved lists.
screen-lobby-no-saved-decks = No saved decks

# Composed: the action after reviewing a deck for either seat.
screen-lobby-load = Load deck

# Composed: the button that opens the picker's field for a pasted decklist.
screen-lobby-paste = Paste decklist

# Composed: what the empty decklist field shows.
screen-lobby-decklist-placeholder = 4 Island

# Composed: the label of the field for the name to save a pasted deck under.
screen-lobby-deck-name = Deck name

# Composed: the label of the field for a pasted decklist.
screen-lobby-decklist = Decklist

# Composed: the button that reads the pasted decklist.
screen-lobby-import = Import

# Composed: the button that closes the deck picker.
screen-lobby-close = Close

# Composed: the sideboard swap's section.
screen-lobby-sideboard-swap = Sideboard swap

# Composed: the heading over the main deck's cards in the sideboard swap.
screen-lobby-main-deck = Main deck

# Composed: the button that moves one copy of a card from the sideboard to the main deck.
screen-lobby-to-main = To main

# Composed: the button that moves one copy of a card from the main deck to the sideboard.
screen-lobby-to-sideboard = To sideboard

# Composed: the name of the button that moves a copy of a card to the main deck.
screen-lobby-move-to-main = Move { $name } to main deck

# Composed: the name of the button that moves a copy of a card to the sideboard.
screen-lobby-move-to-sideboard = Move { $name } to sideboard

# Composed: a card and how many copies of it a deck has.
screen-lobby-copies = { $count } × { $name }

# Composed: the button that closes the sideboard swap.
screen-lobby-done = Done

# Composed: the section of the assist switches.
screen-lobby-assists = Assists

# Composed: the switch of the turn upkeep assist.
screen-lobby-assist-turn-upkeep = Turn upkeep

# Composed: the switch of the combat assist.
screen-lobby-assist-combat = Combat

# Composed: the switch of the state nudges assist.
screen-lobby-assist-state-nudges = State nudges

# Composed: the switch of the library flows assist.
screen-lobby-assist-library-flows = Library flows

# Composed: the switch of the ability menus assist.
screen-lobby-assist-ability-menus = Ability menus

# Composed: the switch of the auto tap assist.
screen-lobby-assist-auto-tap = Auto Tap

# Composed: the section of the game's settings.
screen-lobby-game = Game

# Composed: the button that sends the starting life and hand size the host typed.
screen-lobby-save-settings = Save settings

# Composed: the label of the starting life field.
screen-lobby-starting-life = Starting life

# Composed: the label of the starting hand size field.
screen-lobby-starting-hand-size = Starting hand size

# Composed: the label over who plays first.
screen-lobby-first = First

# Composed: the starting life as a guest sees it.
screen-lobby-starting-life-is = Starting life: { $life }

# Composed: the starting hand size as a guest sees it.
screen-lobby-starting-hand-size-is = Starting hand size { $size }

# Composed: who plays first as a guest sees it.
screen-lobby-first-is = First: { $name }

# Composed: the name of a seat that has no name yet.
screen-lobby-guest = Guest

# Composed: who plays first after a game, when the loser chooses.
screen-lobby-loser-chooses = Loser chooses

# Composed: who plays first when it is decided by a roll.
screen-lobby-roll = Roll

# Composed: the host's button that starts the game.
screen-lobby-start = Start

# Composed: the guest's button that marks them ready.
screen-lobby-ready = Ready

# Composed: the match section.
screen-lobby-match = Match

# Composed: the invite code of the table.
screen-lobby-invite-code = Invite code { $code }

# Composed: the button that copies the invite code.
screen-lobby-copy = Copy

# Composed: a seat's name and deck in the match.
screen-lobby-seat = { $name }: { $deck }

# Composed: a guest's seat in the match once they are ready.
screen-lobby-seat-ready = { $name }: { $deck } · Ready

# Composed: the button that opens the picker for the computer opponent's deck.
screen-lobby-choose-opponent = Choose opponent deck

# Composed: how many games each seat has won.
screen-lobby-match-score = Match score { $score }

# Composed: the line for a game that no seat won.
screen-lobby-no-result = No result

# Composed: who won the game before the current one.
screen-lobby-won-game = { $name } won game { $game }

# Composed: shown while the second seat has no name.
screen-lobby-waiting-for-guest = Waiting for guest…

# Composed: shown where the version error would be while the app downloads the newer version
# that lets both players join, before it restarts on it.
screen-lobby-updating = Updating Vellum…

# Composed: why the lobby change was refused.
screen-lobby-refused = Could not update the lobby.
