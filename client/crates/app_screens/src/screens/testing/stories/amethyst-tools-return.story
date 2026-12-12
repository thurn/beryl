story table 1600x900 desktop
// The dock returns to the selected example and keeps the search.
card "Island" battlefield.yours.lands
card "Island" battlefield.yours.lands
card "Counterspell" hand.yours
card library.yours x8
card library.theirs x8
message {"kind":"event","event":"vellum-client-recordings","payload":["counterspell/default","other","dissipate/default"]}
message {"kind":"response","command":"playground_find","value":"Counterspell"}
message {"kind":"response","command":"playground_examples","value":{"name":"Counterspell","slug":"counterspell","examples":[{"title":"Play from hand","label":"Default","name":"playground-hand"},{"title":"Play from hand","label":"Counter a creature spell","name":"playground-counter-a-creature-spell-0"},{"title":"Triggers & effects","label":"Counter an instant","name":"playground-counter-an-instant-0"}],"missing":[]}}
message {"kind":"response","command":"playground_start","value":1}
message {"kind":"event","event":"vellum-client-open","payload":"amethyst"}
action still
action nav down
action nav down
action nav down
action nav confirm
action still
action nav confirm
action still
action key T
action still
action press button "Playground"
action still
action type field "card" "counterspell"
action still
action press button "Counterspell"
action still
action press button "Play from hand · Default"
action still
action press button "Counterspell · Play from hand · Default (1/3)"
action still
action press button "Back"
action still
