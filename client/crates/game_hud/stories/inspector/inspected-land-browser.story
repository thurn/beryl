story table 1440x900 desktop
// A library search shows its card browser while the player's keyboard focus is on a land of
// theirs at the left of the table. The inspector shows the land enlarged at the right, where it
// keeps clear of the browser's "View Battlefield" button, which a press would reach through it.
card "Island" #1 library.yours
card "Plains" #2 library.yours
card "Tundra" #3 battlefield.yours.lands
card "Thundertrap Trainer" #4 battlefield.theirs.others
prompt {"id":{"session":1,"seq":1},"kind":"chooseObject","candidates":[],"resolving":null,"prompt":{"revision":1,"purpose":"search","part":"pick","title":"Search for a card.","words":{"confirm":"Submit 1","counted":"Submit {picked}","decline":"","yes":"","no":"","auto":"","cancel":"","piles":["",""]},"about":[],"marks":[{"on":{"kind":"object","slot":1},"mark":"selected"},{"on":{"kind":"object","slot":2},"mark":"eligible"}],"buttons":[{"id":{"kind":"confirm"},"label":"Submit 1","caption":"","enabled":true,"primary":true}],"body":{"shape":"pick","least":1,"most":1,"picked":[{"kind":"object","slot":1}],"tray":[1,2],"warned":[]},"from":{"player":"you","zone":"library"}},"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}
action still
action nav group 2
action nav inspect
action step 500ms
