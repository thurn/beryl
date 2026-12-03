### The viewer of a pile or a crowded row of permanents, and the pill of the cards revealed.
###
### The rules at the top of hud.ftl hold here.

# Arena: 2VW6ZzmS8U4 12:47.0 (the viewer's title for the opponent's library, with the possessive
# of `hud-notices-opponent` as `$owner`).
hud-viewer-opponent-library = { POSSESSIVE($owner) } Library
# Composed: the title of the viewer of the viewer's own graveyard.
hud-viewer-your-graveyard = Your graveyard
# Composed: as `hud-viewer-your-graveyard`, for their exile.
hud-viewer-your-exile = Your exile
# Composed: as `hud-viewer-your-graveyard`, for the other player's graveyard. `$owner` is
# `hud-notices-opponent`.
hud-viewer-opponent-graveyard = { POSSESSIVE($owner) } graveyard
# Composed: as `hud-viewer-opponent-graveyard`, for their exile.
hud-viewer-opponent-exile = { POSSESSIVE($owner) } exile
# Arena: RwKoGGUmw2k 23:00.5 (the title of a pile both players share).
hud-viewer-exile = Exile

# Composed: not seen in Arena. The title of the viewer of a collapsed row of the viewer's
# battlefield, then of the other player's (`$owner` is `hud-notices-opponent`).
hud-viewer-creatures = Creatures
# Composed: as `hud-viewer-creatures`.
hud-viewer-lands = Lands
# Composed: as `hud-viewer-creatures`.
hud-viewer-permanents = Permanents
# Composed: as `hud-viewer-creatures`.
hud-viewer-opponent-creatures = { POSSESSIVE($owner) } Creatures
# Composed: as `hud-viewer-creatures`.
hud-viewer-opponent-lands = { POSSESSIVE($owner) } Lands
# Composed: as `hud-viewer-creatures`.
hud-viewer-opponent-permanents = { POSSESSIVE($owner) } Permanents

# Composed: how many cards the viewer lists, as the web's `viewerCount` says it.
hud-viewer-cards =
    { $count ->
        [one] { $count } card
       *[other] { $count } cards
    }
# Composed: as `hud-viewer-cards`, in a library's viewer.
hud-viewer-library-cards =
    { $count ->
        [one] { $count } Card
       *[other] { $count } Cards
    }

# Arena: IHPV6yRaFlk 20:25.5 (the pile and its viewer, and the pill that opens it).
hud-viewer-revealed = Revealed Cards
