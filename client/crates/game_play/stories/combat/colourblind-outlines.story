story table 1440x900 desktop
card "Serra Angel" #8 battlefield.yours.creatures stats(4/4)
card "Snapcaster Mage" #9 battlefield.yours.creatures stats(2/1)
card "Plains" #10 hand.yours
script
{
  "beats": [[
    {"act":{"verb":"mark","mark":"selected","on":{"kind":"object","slot":8},"span":"begin"}},
    {"act":{"verb":"mark","mark":"eligible","on":{"kind":"object","slot":9},"span":"begin"}},
    {"act":{"verb":"mark","mark":"eligible","on":{"kind":"object","slot":10},"span":"begin"}},
    {"act":{"verb":"mark","mark":"selected","on":{"kind":"player","player":"opponent"},"span":"begin"}},
    {"act":{"verb":"mark","mark":"eligible","on":{"kind":"player","player":"you"},"span":"begin"}}
  ]]
}
end-script
message {"kind":"event","event":"vellum-client-colourblind","payload":true}
