story table 1440x900 desktop
// The pointer rests on "Your attackers" while a life-gain float ("You +3") stands beside
// your orb. The tooltip must clear the life-gain text instead of overlapping it.
card "Plains" battlefield.yours.lands
script {"beats":[[{"act":{"tally":{"kind":"life","life":23,"player":"you"},"verb":"count"}}]],"timing":[{"after":[],"ahead":false,"alone":false,"case":"life gain","curve":"linear","delay":0.0,"duration":600.0,"effects":[{"curve":"linear","delay":0.0,"name":"gain","when":"start"}],"leads":false,"opens":false,"passes":false,"phases":[],"room":{"kind":"step"},"stagger":0.0,"with":false}]}
action hover toggle "Your attackers"
action step 200ms
