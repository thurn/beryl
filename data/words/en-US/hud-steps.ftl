### The step stops about each life orb, their tooltips, and the phone's panel of stops.
###
### The rules at the top of hud.ftl hold here.

# Composed: whose stop a tooltip names. `$whose` is `hud-steps-owner-you` or
# `hud-steps-owner-opponent`, and `$stop` is one of the stop messages below.
hud-steps-stop-of = { $whose } { $stop }
# Composed: the owner of a stop, for the viewer.
hud-steps-owner-you = Your
# Composed: the owner of a stop, for the other player.
hud-steps-owner-opponent = { POSSESSIVE("Opponent") }
# Composed: the tooltip of the current step's icon, over the turn's number and the step's title.
hud-steps-current = Turn { $number } · { $step }

# Composed: the phone panel's heading over the viewer's stops.
hud-steps-your-turn = Your turn
# Composed: the phone panel's heading over the other player's stops.
hud-steps-opponent-turn = { POSSESSIVE("Opponent") } turn

# Composed: the label of each of the twelve stops, as the web's `STEP_STOPS` words it.
hud-steps-stop-untap = untap
hud-steps-stop-upkeep = upkeep
hud-steps-stop-draw = draw
hud-steps-stop-main-1 = main 1
hud-steps-stop-beginning-of-combat = beginning of combat
hud-steps-stop-attackers = attackers
hud-steps-stop-blockers = blockers
hud-steps-stop-damage = damage
hud-steps-stop-end-of-combat = end of combat
hud-steps-stop-main-2 = main 2
hud-steps-stop-end-step = end step
hud-steps-stop-cleanup = cleanup

# Composed: the current step's title in the tooltip over its icon, as the web's `STEP_NAMES`.
hud-steps-title-untap = Untap
hud-steps-title-upkeep = Upkeep
hud-steps-title-draw = Draw
hud-steps-title-main-1 = Main 1
hud-steps-title-beginning-of-combat = Beginning of combat
hud-steps-title-attackers = Attackers
hud-steps-title-blockers = Blockers
hud-steps-title-first-strike-damage = First-strike damage
hud-steps-title-combat-damage = Combat damage
hud-steps-title-end-of-combat = End of combat
hud-steps-title-main-2 = Main 2
hud-steps-title-end-step = End step
hud-steps-title-cleanup = Cleanup

# Composed: the phone panel's name of the current step, in Arena's capitals where the
# recordings show them. The other steps use the titles above.
hud-steps-drawer-main-1 = First Main
hud-steps-drawer-main-2 = Second Main
hud-steps-drawer-beginning-of-combat = Beginning of Combat
hud-steps-drawer-attackers = Declare Attackers
hud-steps-drawer-blockers = Declare Blockers
hud-steps-drawer-first-strike-damage = First-Strike Damage
hud-steps-drawer-combat-damage = Combat Damage
hud-steps-drawer-end-of-combat = End of Combat
hud-steps-drawer-end-step = End Step
