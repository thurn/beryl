### The engine session's prompt wording: titles, buttons and choices.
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

# Arena: 0VsYGs88NXA 23:23.5, 3sEoP_s4DQE 57:17.0.
prompt-pass = Pass

# Arena: 3sEoP_s4DQE 39:01.5 ("Discard a card."); calculated counts use figures,
# WCknTZNbraE 24:09.0 ("Discard 2 cards.").
prompt-discard-cards =
    { $count ->
        [one] Discard a card.
       *[other] Discard { $count } cards.
    }

# Arena: IHPV6yRaFlk 35:30.0, gIhJjyoJ0_M 20:07.0 ("Submit 0").
# client: picked
prompt-submit = Submit { $picked }

# Arena: GMOLhMTuijg 6:26.0 ("Discard up to one card?", with "Decline").
prompt-discard-optional =
    .title =
        { $most ->
            [one] Discard up to one card?
           *[other] Discard up to { $most } cards?
        }
    .decline = Decline
