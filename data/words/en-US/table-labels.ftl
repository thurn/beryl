### The manual table's own on-screen words: the ask prompt, the proposal and sorting trays, the
### token search and the custom token form, the command list, the log's controls, the library
### order tray and the halves of a drop target.
###
### The rules at the top of table.ftl hold here. The manual table is a Vellum feature that MTG
### Arena does not have, so each message is composed in the wording the table has always used.
### The command labels themselves come from the command definitions, not from this file.

# Composed: the button that closes a table prompt without acting.
table-cancel = Cancel

# Composed: the button that finishes a table tray.
table-done = Done

# Composed: the field of the ask prompt for a die's number of sides.
table-ask-sides = Sides

# Composed: the field of the ask prompt for how many dice are rolled.
table-ask-dice = Dice

# Composed: the field of the ask prompt for the count of the command that stacks cards from the
# library until it hits that many.
table-ask-hits = Hits

# Composed: the field of the ask prompt for a count after a text.
table-ask-number = Number

# Composed: the field of the ask prompt for what the stacking command looks for.
table-ask-card-name-or-type = Card name or type

# Composed: the confirm button of the power and toughness prompt.
table-ask-set = Set

# Composed: the field of the ask prompt for the X of an ability.
table-ask-choose-x = Choose X

# Composed: the confirm button's word for the X of an ability, before the number.
table-ask-set-x-to = Set X to

# Composed: the confirm button while the field holds no value.
table-ask-confirm = Confirm

# Composed: the confirm button of a prompt that asks for another value after this one.
table-ask-next = Next

# Composed: the confirm button of the dice prompt, "Roll 2d6".
table-ask-roll = Roll { $value }d{ $sides }

# Composed: the confirm button of the stacking command's count.
table-ask-put-on-stack = Put cards on stack

# Composed: the confirm button of a count after a text, "Add 3 Treasure".
table-ask-add = Add { $value } { $text }

# Composed: the confirm button of the power and toughness prompt, "Set 2/3".
table-ask-set-stats = Set { $power }/{ $toughness }

# Composed: the confirm button's word for the draw command.
table-ask-draw = Draw

# Composed: the confirm button's word for the mill command.
table-ask-mill = Mill

# Composed: the field of the draw command's prompt.
table-ask-cards-to-draw = Cards to draw

# Composed: the minus beside a number.
table-ask-minus = −

# Composed: the plus beside a number.
table-ask-plus = +

# Composed: the name of the minus button.
table-ask-less = Less

# Composed: the name of the plus button.
table-ask-more = More

# Composed: the common counter names Add counter offers, one button each.
table-counter-plus-one = +1/+1

# Composed: as `table-counter-plus-one`.
table-counter-minus-one = −1/−1

# Composed: as `table-counter-plus-one`.
table-counter-loyalty = loyalty

# Composed: as `table-counter-plus-one`.
table-counter-charge = charge

# Composed: as `table-counter-plus-one`.
table-counter-lore = lore

# Composed: as `table-counter-plus-one`.
table-counter-stun = stun

# Composed: the proposal panel's name and its toggle.
table-proposals = Proposals

# Composed: the toggle that closes the proposal panel.
table-proposals-hide = Hide proposals

# Composed: the toggle that opens the proposal panel.
table-proposals-show = Show proposals

# Composed: the button that commits the checked proposal lines.
table-proposals-apply = Apply

# Composed: a proposal line's checkbox, with whose card or life total it changes.
table-proposal-line = { $text } · { $whose }

# Composed: whose a proposal line is, when it is the viewer's.
table-yours = yours

# Composed: whose a proposal line is, when it is the opponent's.
table-theirs = theirs

# Composed: the name of the row of state nudge labels on the card in table slot `slot`.
table-labels-card = labels { $slot }

# Composed: the name of the row of state nudge labels on a life total. `whose` is "your" or the
# opponent's possessive, which the formatter forms.
table-labels-life = { $whose } life labels

# Composed: the viewer's own, as a possessive.
table-your = your

# Composed: the sorting tray's piles.
table-pile-top = Top

# Composed: as `table-pile-top`.
table-pile-bottom = Bottom

# Composed: as `table-pile-top`.
table-pile-graveyard = Graveyard

# Composed: the token search's field, which is also its placeholder.
table-tokens-search = Search tokens

# Composed: the heading over the deck's own tokens in the token search.
table-tokens-related = Related tokens

# Composed: the heading over the store's tokens in the token search.
table-tokens-store = Store tokens

# Composed: the notice under a token search that found nothing.
table-tokens-none = No matching tokens

# Composed: the token search's last row, and the custom token form's heading.
table-tokens-custom = Custom token

# Composed: a token's type line, as the search row's detail.
table-tokens-detail = { $types }

# Composed: a token's type line and its power and toughness, as the search row's detail.
table-tokens-detail-stats = { $types } · { $power }/{ $toughness }

# Composed: the custom token form's fields, which are also their labels.
table-tokens-name = Name

# Composed: as `table-tokens-name`.
table-tokens-types = Type line

# Composed: as `table-tokens-name`.
table-tokens-power = Power

# Composed: as `table-tokens-name`.
table-tokens-toughness = Toughness

# Composed: as `table-tokens-name`.
table-tokens-note = Note

# Composed: the custom token form's colors.
table-color-white = White

# Composed: as `table-color-white`.
table-color-blue = Blue

# Composed: as `table-color-white`.
table-color-black = Black

# Composed: as `table-color-white`.
table-color-red = Red

# Composed: as `table-color-white`.
table-color-green = Green

# Composed: the button that makes the custom token.
table-tokens-create = Create token

# Composed: the command list's field, which is also its placeholder.
table-palette-search = Search commands

# Composed: what the command list says once the keys are reset.
table-palette-reset-notice = Shortcuts reset.

# Composed: the command list's row that puts every command back on its own keys.
table-palette-reset = Reset shortcuts

# Composed: the group of `table-palette-reset`.
table-palette-shortcuts = Shortcuts

# Composed: what a row acting on the viewer's life total says it acts on.
table-palette-you = You

# Composed: what a row acting on the viewer's library says it acts on.
table-palette-your-library = Your library

# Composed: what a row acting on the viewer's hand says it acts on.
table-palette-your-hand = Your hand

# Composed: the notice when no command matches the query.
table-palette-no-match = No matching commands

# Composed: the button shown while the command list waits for a key to bind.
table-palette-capture = Press a key · Esc cancels

# Composed: the first hint under the command list.
table-palette-hint-run = Enter run

# Composed: the second hint under the command list.
table-palette-hint-bind = Option+Enter bind a key

# Composed: the third hint under the command list.
table-palette-hint-close = Esc close

# Composed: the log panel's name and heading.
table-log-title = Log

# Composed: the log button's name while the log is open.
table-log-hide = Hide log

# Composed: the log button's name while the log is closed.
table-log-show = Show log

# Composed: a log line's Undo button.
table-log-undo = Undo

# Composed: a log line's Rewind button, used only when the command definitions name none.
table-log-rewind = Rewind to here

# Composed: the library order tray's title.
table-order-title = Order Cards

# Composed: the top half of a drop target over a pile.
table-drop-top = Top

# Composed: the bottom half of a drop target over a pile.
table-drop-bottom = Bottom
