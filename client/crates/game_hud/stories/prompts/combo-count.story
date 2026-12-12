story table 1600x900 desktop
// The combo shortcut that runs a chosen number of times asks "How many times?" with the stepper of
// an X before it starts, in the priority's place.
card "Swamp" #0 battlefield.yours.lands
card "Swamp" #1 battlefield.yours.lands
card "Mountain" #2 battlefield.yours.lands
card "Island" #3 battlefield.yours.lands
card "Kiki-Jiki, Mirror Breaker" #4 battlefield.yours.creatures
card "Pestermite" #5 battlefield.yours.creatures
card "Counterspell" #8 hand.yours
card "Plains" #20 battlefield.theirs.lands
card "Serra Angel" #21 battlefield.theirs.creatures
prompt {"id":{"session":1,"seq":7},"kind":"priority","candidates":[{"label":"Pass","option":{"kind":"pass"},"payments":[],"blocks":[],"nth":null,"targets":[]}],"resolving":null,"prompt":{"revision":0,"purpose":"priority","part":"pick","title":"","words":{"confirm":"","counted":"","decline":"Pass","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"count":null,"about":[],"from":null,"marks":[],"previews":[],"buttons":[{"id":{"kind":"decline"},"label":"Pass","caption":"","enabled":true,"primary":true},{"id":{"kind":"passOn"},"label":"To End","caption":"","enabled":true,"primary":false}],"body":{"shape":"pick","tray":[],"least":0,"most":1,"picked":[],"warned":[]}},"passTo":{"kind":"step","step":"end"},"passOn":{"kind":"step","step":"end"},"source":null,"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[],"combos":[{"offer":0,"card":"Exquisite Blood","outcome":{"kind":"win"}},{"offer":1,"card":"Kiki-Jiki, Mirror Breaker","outcome":{"kind":"times","default":1000,"max":1000000}}]}
action press button "Combo: Kiki-Jiki, Mirror Breaker"
action still
