story table 1600x900 desktop
// The player holds the controller's right trigger, which gives full control while it is down,
// as Control does on the keyboard: full control's sign shows as it does with the switch on.
card "Island" #0 battlefield.yours.lands
card "Plains" #1 battlefield.yours.lands
card "Counterspell" #2 hand.yours
card "Teferi, Time Raveler" #263 stack.theirs
prompt {"id":{"session":1,"seq":7},"kind":"priority","candidates":[{"label":"Pass","option":{"kind":"pass"},"payments":[],"blocks":[],"nth":null,"targets":[]}],"resolving":null,"prompt":{"revision":0,"purpose":"priority","part":"pick","title":"","words":{"confirm":"","counted":"","decline":"Pass","yes":"","no":"","auto":"","cancel":"Cancel","piles":["",""]},"count":null,"about":[],"from":null,"marks":[],"previews":[],"buttons":[{"id":{"kind":"decline"},"label":"Resolve","caption":"","enabled":true,"primary":true},{"id":{"kind":"passOn"},"label":"To End","caption":"","enabled":true,"primary":false}],"body":{"shape":"pick","tray":[],"least":0,"most":1,"picked":[],"warned":[]}},"passTo":{"kind":"resolve"},"passOn":{"kind":"step","step":"end"},"source":null,"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}
action pad right_trigger down
action still
message {"kind":"response","command":"set_stops","value":null}
