story table 1440x900 desktop

// Cycling puts its ability on the stack before the discard leaves the hand.
shared
card "Lonely Sandbar" #262 hand.yours
card "Island" #273 battlefield.theirs.lands tapped

script
{
  "beats": [
    [
      {"act":{"verb":"emerge","id":3,"item":{
        "kind":"ability","source":262,"ability":2,"name":"Lonely Sandbar",
        "controller":"you","granted":false,"triggered":false,"cycling":true,
        "nth":1,"targets":[],"x":0
      }}}
    ],
    [
      {"act":{"verb":"fly","from":"hand","why":"discard","object":{
        "slot":262,"name":"Lonely Sandbar","zone":"graveyard","owner":"you",
        "controller":"you","facing":"up","types":[],"keywords":[],"counters":[],
        "tapped":false,"summoningSick":false,"token":false,"damage":0
      }}}
    ]
  ]
}
end-script
