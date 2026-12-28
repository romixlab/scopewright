// scopewright 47
// Makes the data of the demo: a word on 8 digital lines, a sound whose spectrogram shows it, two PWM outputs that draw it in
// an XY view, and the frames of a CAN bus whose identifiers draw it. Every run makes the same data, from its start on.

// What to change: when each part begins, in seconds after the script starts, and the seed of the sound.
let begins = #{ bits: 0, sound: 17, pwm: 29, can: 42 };
let seed = 0x5c0be3a17e110001;

