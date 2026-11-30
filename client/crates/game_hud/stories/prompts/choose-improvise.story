story table 1600x900 desktop
// Gold Myr can pay for Reverse Engineer in either of two ways.
card "Gold Myr" #5 battlefield.yours.creatures
card "Island" #8 battlefield.yours.lands x4
card "Island" #16 battlefield.theirs.lands
card "Reverse Engineer" #17 stack
prompt {"id":{"session":1,"seq":1},"kind":"manaPayment","candidates":[{"label":"Tap For Improvise","option":{"kind":"object","slot":5},"payments":[],"blocks":[],"targets":[]},{"label":"{T}: Add {W}.","option":{"kind":"mana","slot":5,"color":"white"},"payments":[],"blocks":[],"targets":[]}],"prompt":{"revision":1,"purpose":"act","part":"pick","title":"Choose One","subtitle":"Click an option below to select it.","words":{"confirm":"","counted":"","decline":"","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"about":[5],"marks":[],"previews":[],"buttons":[{"id":{"kind":"option","index":0},"label":"Tap For Improvise","caption":"","enabled":true,"primary":false},{"id":{"kind":"option","index":1},"label":"{T}: Add {W}.","caption":"","enabled":true,"primary":false},{"id":{"kind":"decline"},"label":"Cancel","caption":"","enabled":true,"primary":false}],"body":{"shape":"mode","about":[5],"displays":[{"button":{"kind":"option","index":0},"captions":[{"heading":"Pay With","name":"Improvise"}]}]}},"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}
action hover button "Tap For Improvise"
action step 150ms
