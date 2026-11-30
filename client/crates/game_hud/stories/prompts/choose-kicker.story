story table 1600x900 desktop
// The spell can be cast with or without paying kicker.
card "Urborg Emissary" #5 hand.yours
card "Swamp" #8 battlefield.yours.lands x5
card "Island" #14 battlefield.yours.lands
card "Island" #16 battlefield.theirs.lands
prompt {"id":{"session":1,"seq":1},"kind":"priority","candidates":[{"label":"Cast Urborg Emissary","option":{"kind":"cast","slot":5,"face":0,"costs":[]},"payments":[],"blocks":[],"targets":[]},{"label":"Cast Urborg Emissary with kicker {1}{U}","option":{"kind":"cast","slot":5,"face":0,"costs":[0],"casting_costs":[{"kind":"kicker","mana":"{1}{U}"}]},"payments":[],"blocks":[],"targets":[]}],"prompt":{"revision":1,"purpose":"act","part":"pick","title":"Choose One","subtitle":"Choose options.","words":{"confirm":"","counted":"","decline":"","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"about":[5],"marks":[],"previews":[],"buttons":[{"id":{"kind":"option","index":0},"label":"Cast Urborg Emissary","caption":"","enabled":true,"primary":false},{"id":{"kind":"option","index":1},"label":"Cast Urborg Emissary with kicker {1}{U}","caption":"","enabled":true,"primary":false},{"id":{"kind":"decline"},"label":"Cancel","caption":"","enabled":true,"primary":false}],"body":{"shape":"mode","about":[5],"displays":[{"button":{"kind":"option","index":0},"captions":[]},{"button":{"kind":"option","index":1},"captions":[{"heading":"Cast With","name":"Kicker","casting":{"kind":"kicker","mana":"{1}{U}"}}]}]}},"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}
action hover button "Cast Urborg Emissary"
action step 150ms
