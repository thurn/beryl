story feature 1600x900 desktop
// A hosted table refused a guest with another version of Vellum, and the app is downloading the
// newer version that lets them play: the lobby says it is updating in place of the version error,
// and its corner shows the turning spinner of the update notice.
feature lobby
replay
placeholder-faces

message {"kind":"response","command":"list_agents","value":[{"description":{"id":"agent-pimc72-hidden-30m-anchor-description"},"name":"pimc72-hidden-30m-anchor","title":{"id":"agent-pimc72-hidden-30m-anchor-title"}}]}
message {"kind":"event","event":"vellum-client-open","payload":"lobby"}
message {"kind":"event","event":"table-lobby","payload":{"view":{"assists":["turn_upkeep"],"canStart":true,"gameNumber":1,"invite":"vellum-local:127.0.0.1:4000:secret","lastWinner":null,"main":[],"seats":[{"loaded":true,"mainCount":40,"name":"You","ready":false,"seat":0,"sideCount":8,"wins":0}],"settings":{"first":null,"startingHandSize":7,"startingLife":20},"side":[],"unknown":[],"you":0}}}
message {"kind":"event","event":"vellum-client-version","payload":{"mismatch":"Both players need the same version of Vellum.","check":"updating"}}
message {"kind":"event","event":"vellum-client-update","payload":"updating"}
view {"session":1,"view":{"battlefield":[],"events":[],"players":{"opponent":{"emblems":[],"graveyard":[],"landsPlayed":0,"library":[],"life":20,"mana":{"black":0,"blue":0,"colorless":0,"green":0,"red":0,"white":0},"mulligan":"kept","mulligans":0},"you":{"emblems":[],"graveyard":[],"landsPlayed":0,"library":[],"life":20,"mana":{"black":0,"blue":0,"colorless":0,"green":0,"red":0,"white":0},"mulligan":"kept","mulligans":0}},"script":{"beats":[],"reset":{"abilities":[]},"timing":[]},"stack":[],"status":{"kind":"free"},"stops":{"fullControl":false,"theirs":[],"yours":[]},"turn":{"active":"you","flipWinner":null,"number":0,"ownNumber":0,"priority":null,"starting":null,"step":"untap"},"undone":false}}
