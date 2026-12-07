story table 1440x900 desktop
// A wide life-gain float ("You +10") at the start of its animation must clear the "Your draw"
// phase-stop toggle instead of overlapping it.
card "Plains" battlefield.yours.lands
script {"beats":[[{"act":{"tally":{"kind":"life","life":30,"player":"you"},"verb":"count"}}]],"timing":[{"after":[],"ahead":false,"alone":false,"case":"life gain","curve":"linear","delay":0.0,"duration":600.0,"effects":[{"curve":"linear","delay":0.0,"name":"gain","when":"start"}],"leads":false,"opens":false,"passes":false,"phases":[],"room":{"kind":"step"},"stagger":0.0,"with":false}]}
action step 1ms
