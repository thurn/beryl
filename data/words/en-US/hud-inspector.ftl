### The lines the inspector of a card prints under its face, and why a click on a card was
### refused.
###
### The rules at the top of hud.ftl hold here.

# Arena: Jid9FrYiQSs 12:33.5, AhTcvQ-lQQQ 20:59.0 (the heading over the original face beside a
# transformed permanent).
hud-inspector-transformed-from = Transformed From

# Composed: the state lines under the face, in the web's order.
hud-inspector-level = Level { $level }
# Composed: as `hud-inspector-level`. `$value` is what a player chose.
hud-inspector-chosen = Chosen: { $value }
# Composed: as `hud-inspector-level`. `$card` is the card the permanent really is.
hud-inspector-copy = Copy. Card: { $card }
# Composed: as `hud-inspector-level`.
hud-inspector-phased-out = Phased out

# Arena: RwKoGGUmw2k 32:07.0 (Shadow reminder beside the inspected card).
hud-inspector-shadow = This creature can block or be blocked by only creatures with shadow.
# Composed: as `hud-inspector-level`.
hud-inspector-entered-exile = Entered Exile this turn.
# Composed: as `hud-inspector-level`.
hud-inspector-may-play = May Play Until End of Turn
# Composed: as `hud-inspector-level`. `$owner` is `hud-notices-you` or `hud-notices-opponent`.
hud-inspector-owner = Owner: { $owner }
# Composed: as `hud-inspector-level`. The power and toughness now, after the printed ones, with
# the arrow U+2192 between them.
hud-inspector-stats = { $printed_power }/{ $printed_toughness } → { $power }/{ $toughness }
# Composed: as `hud-inspector-level`.
hud-inspector-damage = Damage: { $damage }
# Composed: as `hud-inspector-level`.
hud-inspector-summoning-sick = Summoning sick
# Composed: as `hud-inspector-level`, for a spell on the stack.
hud-inspector-x = X = { $x }
# Composed: as `hud-inspector-x`. `$costs` is the names of the costs below, joined with commas.
hud-inspector-cast-with = Cast with { $costs }

# Composed: the name of an alternative or additional cost, as its keyword is written.
hud-inspector-paid-kicker = kicker
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-offspring = offspring
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-impending = impending
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-overload = overload
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-evoke = evoke
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-flashback = flashback
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-escape = escape
# Composed: as `hud-inspector-paid-kicker`.
hud-inspector-paid-replicate = replicate

# Composed: why a card can't be played or a creature can't attack. `$by` is the source's name.
hud-inspector-refusal-timing-by = Sorcery speed: { $by }
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-timing = Sorcery speed
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-land-played = Land played
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-mana = No mana
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-cost = Can't pay
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-target = No target
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-tapped = Tapped
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-summoning-sickness = Summoning sickness
# Composed: as `hud-inspector-refusal-timing-by`.
hud-inspector-refusal-cant-attack = Can't attack
# Composed: as `hud-inspector-refusal-timing-by`. `$subtype` is a creature type.
hud-inspector-refusal-defender-needs = Defender needs { $subtype }

# Arena: yvNZVakbnrQ 34:30.5, 19:37.5 (beside a hovered card of a private look, a heading over a
# dim line).
hud-inspector-private = Private Information
# Arena: as `hud-inspector-private`.
hud-inspector-private-hidden = Only you can see this card. It's hidden to your opponent.
