story table 1440x900 desktop
// The pointer rests on "Opponent's end of combat" while the "Combat" step banner stands under
// the opponent's orb. The tooltip must clear the banner text instead of overlapping it.
card "Air Elemental" #1 battlefield.theirs.creatures stats(6/6)
script {"beats":[[{"act":{"object":{"attachedTo":null,"combat":{"blocked":false,"kind":"attacking","planeswalker":null},"controller":"opponent","counters":[],"damage":0,"exiledBy":null,"exiledWith":null,"facing":"up","keywords":[],"name":"Air Elemental","owner":"opponent","pt":{"power":6,"toughness":6},"slot":1,"summoningSick":false,"tapped":true,"token":false,"types":["creature"],"zone":"battlefield"},"verb":"tap"}}],[{"act":{"fact":{"active":"opponent","kind":"turn","number":1,"ownNumber":1,"step":"declareAttackers"},"verb":"set"}}]],"timing":[{"after":[],"ahead":false,"alone":false,"case":"tap","curve":"easeOut","delay":0.0,"duration":370.0,"effects":[],"leads":false,"opens":false,"passes":false,"phases":[],"room":{"kind":"from","share":0.6},"stagger":0.0,"with":false},{"after":[],"ahead":false,"alone":false,"case":"step begins","curve":"linear","delay":0.0,"duration":58.0,"effects":[],"leads":false,"opens":false,"passes":false,"phases":[],"room":{"kind":"step"},"stagger":0.0,"with":false}]}
action step 400ms
action hover toggle "Opponent's end of combat"
action step 200ms
