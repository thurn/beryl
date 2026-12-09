### The manual table's context menu, selection summary, mana and counter pools and pile viewer.
###
### The rules at the top of table.ftl hold here. The manual table is a Vellum feature that MTG
### Arena does not have, so each message is composed in the wording the table has always used.
### Two apostrophes appear, as the table has always written them: the menu's lines under its
### title use the curly one, and the pools' names use the straight one.

# Composed: a card flow row of a card's menu, "Scry 2".
table-menus-scry = Scry { $count }

# Composed: a card flow row of a card's menu, "Surveil 2".
table-menus-surveil = Surveil { $count }

# Composed: a card flow row of a card's menu, "Look at top 3 cards".
table-menus-look-at-top =
    Look at top { $count } { $count ->
        [one] card
       *[other] cards
    }

# Composed: a tapped permanent's menu row, in place of Tap.
table-menus-untap = Untap

# Composed: the menu's title for a card whose name the view does not give.
table-menus-title-card = Card

# Composed: the menu's title for a graveyard.
table-menus-title-graveyard = Graveyard

# Composed: the menu's title for exile.
table-menus-title-exile = Exile

# Composed: the menu's title for a library.
table-menus-title-library = Library

# Composed: the menu's title for a hand.
table-menus-title-hand = Hand

# Composed: the menu's title for a life total.
table-menus-title-life = Life

# Composed: the menu's title for the table.
table-menus-title-table = Table

# Composed: the line under the menu's title when the target is the viewer's.
table-menus-yours = Yours

# Composed: the line under the menu's title when the target is the opponent's.
table-menus-opponents = Opponent’s

# Composed: the count of cards in a hand, or in a library before whose it is.
table-menus-cards =
    { $count } { $count ->
        [one] card
       *[other] cards
    }

# Composed: the line under the menu's title for a library, "40 cards · yours". The whose is
# the lower case table-menus-yours-lower or table-menus-opponents-lower.
table-menus-library-line =
    { $count } { $count ->
        [one] card
       *[other] cards
    } · { $whose }

# Composed: the end of a library's line under the menu's title.
table-menus-yours-lower = yours

# Composed: the end of a library's line under the menu's title.
table-menus-opponents-lower = opponent’s

# Composed: the name of the summary over the selected permanents, the web's aria-label.
table-selection-summary = Selection

# Composed: the number of selected permanents in the selection summary, "3 cards".
table-selection-count =
    { $count } { $count ->
        [one] card
       *[other] cards
    }

# Composed: the selected permanents' total power over total toughness, "5/6".
table-selection-stats = { $power }/{ $toughness }

# Composed: whose pool the name of a mana button or row says, for the viewer.
table-pools-yours = Your

# Composed: whose pool the name of a mana button or row says, for the opponent.
table-pools-opponents = Opponent's

# Composed: the word on a phone's Mana button and the heading of its sheet.
table-pools-mana = Mana

# Composed: the name of a phone's Mana button, "Your mana: 3".
table-pools-mana-button = { $whose } mana: { $total }

# Composed: the name of the phone's sheet of mana and counters.
table-pools-sheet = { $whose } mana and counters

# Composed: the name of a desktop row of mana and counters.
table-pools-row = { $whose } counters

# Composed: the name of a counter's button, "Poison counter: 2" or "W counter: 1".
table-pools-counter = { $name } counter: { $count }

# Composed: the name of the button that removes one from a counter, "Remove W".
table-pools-remove = Remove { $name }

# Composed: the glyph on the button that removes one from a counter, a minus sign.
table-pools-minus = −

# Composed: the label of the pile viewer's section of cards of no recognised type.
table-viewer-other = Other

# Composed: the pile viewer's sort control when the cards are in the pile's own order.
table-viewer-sort-pile = Pile order

# Composed: the pile viewer's sort control when the cards are sorted by name.
table-viewer-sort-name = Sort by name

# Composed: the pile viewer's sort control when the cards are sorted by mana value.
table-viewer-sort-mana-value = Sort by mana value

# Composed: the pile viewer's search field placeholder.
table-viewer-search = Search

# Composed: the pile viewer's button that groups its cards by type.
table-viewer-group = Group by type

# Composed: the pile viewer's button that closes a search of a library and shuffles it.
table-viewer-shuffle = Shuffle

# Composed: the pile viewer's button that closes a search of a library without shuffling.
table-viewer-no-shuffle = Don't shuffle

# Composed: the pile viewer's button that closes it.
table-viewer-close = Close

# Composed: the pile viewer's text when it holds no card.
table-viewer-empty = Nothing here.
