story table 1440x900 desktop
// Hovering a summoning-sick battlefield creature while the turn banner announces a turn stands the turn banner down so it does not overlap the inspector's status text.
card "Serra Angel" #1 battlefield.yours.creatures
card "Wetland Sambar" #2 battlefield.yours.creatures
card "Air Elemental" #3 battlefield.yours.creatures
script {"beats":[[{"act":{"fact":{"kind":"object","object":{"attachedTo":null,"combat":null,"controller":"you","counters":[],"damage":0,"exiledBy":null,"exiledWith":null,"facing":"up","keywords":[],"name":"Air Elemental","owner":"you","pt":{"power":4,"toughness":4},"slot":3,"summoningSick":true,"tapped":false,"token":false,"types":["creature"],"zone":"battlefield"}},"verb":"set"}}],[{"act":{"verb":"announce","notice":{"kind":"turn","active":"you"}}}]],"timing":[]}
action step 100ms
action hover card "Air Elemental" #3
action step 400ms
