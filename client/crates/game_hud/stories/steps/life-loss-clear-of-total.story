story table 1440x900 desktop
// A narrow life-loss float ("You -1") beside a wide life total ("You 20") must drop clear of
// the total instead of overlapping it.
card "Plains" battlefield.yours.lands
script {"beats":[[{"act":{"tally":{"kind":"life","life":19,"player":"you"},"verb":"count"}}]],"timing":[{"after":[],"ahead":false,"alone":false,"case":"life loss","curve":"linear","delay":0.0,"duration":600.0,"effects":[{"curve":"linear","delay":0.0,"name":"loss","when":"start"}],"leads":false,"opens":false,"passes":false,"phases":[],"room":{"kind":"step"},"stagger":0.0,"with":false}]}
action step 1ms
