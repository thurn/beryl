story table 393x852 phone
safe 59 0 34 0
// The three stack cards have to fit beside the creature row while its rightmost
// creature is the target of the spell on top.
card "Dandân" #1 battlefield.yours.creatures stats(4/1)
card "Monastery Mentor" #2 battlefield.yours.creatures stats(2/2)
card "Serra Angel" #3 battlefield.yours.creatures stats(4/4) tapped
card "Brainstorm" #4 stack.theirs
card "Counterspell" #5 stack
spell {"kind":"spell","paid":[],"slot":5,"targets":[{"kind":"object","slot":4}],"x":0}
card "Swords to Plowshares" #6 stack.theirs
spell {"kind":"spell","paid":[],"slot":6,"targets":[{"kind":"object","slot":3}],"x":0}
prompt {"id":{"session":1,"seq":7},"kind":"priority","candidates":[{"label":"Pass","option":{"kind":"pass"},"payments":[],"blocks":[],"nth":null,"targets":[]}],"resolving":null,"prompt":{"revision":0,"purpose":"priority","part":"pick","title":"","words":{"confirm":"","counted":"","decline":"Pass","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"count":null,"about":[],"from":null,"marks":[],"previews":[],"buttons":[{"id":{"kind":"decline"},"label":"Resolve","caption":"","enabled":true,"primary":true},{"id":{"kind":"passOn"},"label":"To End","caption":"","enabled":true,"primary":false}],"body":{"shape":"pick","tray":[],"least":0,"most":1,"picked":[],"warned":[]}},"passTo":{"kind":"resolve"},"passOn":{"kind":"step","step":"end"},"source":null,"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}
