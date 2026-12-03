### What the prompt bar says while the viewer makes a decision for the opponent they control.
###
### The rules at the top of hud.ftl hold here.

# Composed, not seen in Arena: UI Conventions, "Controlling another player". The message alone
# is what a priority says; `.asks` puts it before what the decision asks, which is the prompt's
# title or the browser's line under it, passed as a nested message.
hud-for-opponent = For opponent
    .asks = For opponent: { $asks }
