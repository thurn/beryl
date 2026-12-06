story element 560x360 desktop
button "Save" #1 24,24 160x48 interactive | widget=button
button "Save focused" #2 208,24 160x48 interactive focused | widget=button
toggle "Show hints" #3 24,96 180x44 interactive | widget=checkbox
toggle "Show hints focused" #4 224,96 180x44 interactive focused | widget=checkbox
slider "Volume" #5 24,164 148x44 interactive | widget=slider level=40
slider "Volume focused" #6 192,164 148x44 interactive focused | widget=slider level=40
list "Rows" #7 24,228 220x108 | widget=list
  region "First row" #8 32,236 204x40 interactive
    text "First" #9 40,244 188x24
  region "Second row" #10 32,284 204x40 interactive focused
    text "Second" #11 40,292 188x24
