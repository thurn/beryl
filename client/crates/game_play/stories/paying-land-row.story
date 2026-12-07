story table 1440x900 desktop

// Turning an untapped land in place with a paying mark lifts it above the adjacent
// land it reaches across and marks it overlapped so row-overlap does not fire mid-turn
// or at rest.
card "Seachrome Coast" #39 battlefield.yours.lands
card "Island" #36 battlefield.yours.lands

script
{
  "beats": [
    [
      {"act":{"verb":"mark","mark":"paying","on":{"kind":"object","slot":39},"span":"begin"}}
    ]
  ]
}
end-script

action step 50ms
action still
