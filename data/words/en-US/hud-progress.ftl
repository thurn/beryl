### The progress toward a condition that the inspector shows for a permanent ("Delirium 3/4",
### with the card types counted), and the viewer of cards a player looked at.
###
### The rules at the top of hud.ftl hold here.

# Arena: 2VW6ZzmS8U4 8:43.0, 2VW6ZzmS8U4 12:35.0 (the heading over cards a player looked at,
# with "Done", `prompt-done`, under them).
hud-seen-cards = Seen Cards

# Composed: what a condition counts where the ability names no word for it: the counters of a
# kind on the permanent. `$counter` is the counter's name ("lore").
hud-progress-counters = { $counter } counters
# Composed: as `hud-progress-counters`, the cards in a zone. `$zone` is one of the zone
# messages below.
hud-progress-cards-in = Cards in { $zone }
# Composed: as `hud-progress-counters`, the card types among cards in graveyards.
hud-progress-card-types = Card types

# Composed: a zone of the viewer's or the other player's, in the counts above.
hud-progress-your-graveyard = your graveyard
# Composed: as `hud-progress-your-graveyard`.
hud-progress-their-graveyard = their graveyard
# Composed: as `hud-progress-your-graveyard`.
hud-progress-your-hand = your hand
# Composed: as `hud-progress-your-graveyard`.
hud-progress-their-hand = their hand
# Composed: as `hud-progress-your-graveyard`.
hud-progress-your-library = your library
# Composed: as `hud-progress-your-graveyard`.
hud-progress-their-library = their library
# Composed: as `hud-progress-your-graveyard`, every player's graveyard.
hud-progress-all-graveyards = all graveyards
# Composed: as `hud-progress-your-graveyard`, the graveyard both players share.
hud-progress-shared-graveyard = the shared graveyard

# Composed: the line over the card types counted, where the viewer's graveyard has none.
hud-progress-your-graveyard-empty = Your graveyard is empty.
# Composed: as `hud-progress-your-graveyard-empty`, for the other player's graveyard.
hud-progress-their-graveyard-empty = Their graveyard is empty.
# Composed: as `hud-progress-your-graveyard-empty`, for all or the shared graveyards.
hud-progress-no-card-types = No card types in the graveyards.
# Composed: the line over the card types counted in the viewer's graveyard.
hud-progress-your-card-types =
    { $count ->
        [one] You have the following card type in your graveyard:
       *[other] You have the following card types in your graveyard:
    }
# Composed: the line over the card types counted in other graveyards. `$place` is one of the
# graveyard messages above.
hud-progress-card-types-in = Card types in { $place }:
