story feature 393x852 phone
safe 59 0 34 0
feature start
replay
placeholder-faces

// The start screen of a player who set the AI effort to 60 (24M) on a machine calibrated at
// 15: the player's own level is shown, not the calibrated one.
message {"kind":"event","event":"vellum-client-effort","payload":{"own":60,"calibrated":15}}
message {"kind":"response","command":"list_agents","value":[{"description":{"id":"agent-pimc72-hidden-30m-anchor-description"},"name":"pimc72-hidden-30m-anchor","title":{"id":"agent-pimc72-hidden-30m-anchor-title"}}]}
message {"kind":"event","event":"vellum-client-open","payload":"start"}
message {"kind":"event","event":"vellum-client-handoff","payload":{"screen":"start","menu":{"route":"single-player"}}}
view {"session":1,"view":{"battlefield":[],"events":[],"players":{"opponent":{"emblems":[],"graveyard":[],"landsPlayed":0,"library":[],"life":20,"mana":{"black":0,"blue":0,"colorless":0,"green":0,"red":0,"white":0},"mulligan":"kept","mulligans":0},"you":{"emblems":[],"graveyard":[],"landsPlayed":0,"library":[],"life":20,"mana":{"black":0,"blue":0,"colorless":0,"green":0,"red":0,"white":0},"mulligan":"kept","mulligans":0}},"script":{"beats":[],"reset":{"abilities":[]},"timing":[]},"stack":[],"status":{"kind":"free"},"stops":{"fullControl":false,"theirs":[],"yours":[]},"turn":{"active":"you","flipWinner":null,"number":0,"ownNumber":0,"priority":null,"starting":null,"step":"untap"},"undone":false}}
