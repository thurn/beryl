story table 1600x900 desktop
// The tapped Island has been selected to pay the alternative cost. The player can submit
// the pick or cancel the cast. The opponent's land and the spell on the stack stay visible.
card "Island" #8 battlefield.yours.lands tapped
card "Swamp" #9 battlefield.yours.lands
card "Island" #10 battlefield.theirs.lands
card "Test Return Spell" #11 stack
card "Counterspell" #12 hand.yours
prompt {"id":{"session":1,"seq":1},"kind":"chooseObject","prompt":{"revision":0,"purpose":"return-to-hand-cost","part":"pick","title":"Return an Island you control to its owner's hand.","words":{"confirm":"Submit {picked}","counted":"Submit {picked}","decline":"Submit 0","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"about":[],"marks":[{"on":{"kind":"object","slot":8},"mark":"selected"}],"previews":[],"buttons":[{"id":{"kind":"cancel"},"label":"Cancel","caption":"","enabled":true,"primary":false},{"id":{"kind":"confirm"},"label":"Submit 1","caption":"","enabled":true,"primary":true}],"body":{"shape":"pick","tray":[],"least":1,"most":1,"picked":[{"kind":"object","slot":8}],"warned":[]}},"candidates":[{"label":"Island","option":{"kind":"object","slot":8},"payments":[],"blocks":[],"targets":[]}],"halt":false,"cancellable":true,"undo":0,"undoDepth":0,"refused":[]}
