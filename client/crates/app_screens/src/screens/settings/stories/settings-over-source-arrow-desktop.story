story table 1440x900 desktop

// Opening the settings sheet over an active source arrow hides the arrow so it does not cross settings controls.
card "Island" #10 battlefield.yours.lands
card "Jace, Wielder of Mysteries" #37 battlefield.yours.others
ability 1 {"ability":0,"controller":"you","granted":false,"kind":"ability","name":"Jace, Wielder of Mysteries","nth":0,"source":37,"targets":[],"triggered":false,"x":0}

script
{
  "beats": [
    [
      {"act":{"verb":"point","arrow":"source","from":{"kind":"ability","id":1},"to":{"kind":"object","slot":37},"span":"begin"}}
    ]
  ]
}
end-script

action still
action press button "Settings"
action still
action press button "Input"
action still
