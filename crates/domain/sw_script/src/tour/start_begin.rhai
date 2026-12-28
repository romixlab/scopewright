// scopewright 47
// The start page that comes with the app: a round of 60 s with four scenes, whose signals draw a word. Its data comes as if it
// were recorded, and the view goes along.
// A start page plays without a click, on a page of its own that is never saved. It may make tracks, fill them, analyse them,
// move the view and arrange its tiles. It reaches no device, file, network or other project. Change it, press Try, then "Use
// as my start page".

// What to change: when each scene begins in a round and when the last one ends, in seconds, how long a round lasts, and the
// seed of the sound. The bits take 17 s with the dive into them, the sound 6 s, the PWM outputs 8 s and the CAN frames 6 s.
let begins = #{ bits: 0, sound: 17, pwm: 29, can: 42, rest: 57 };
let lasts = 60;
let seed = 0x5c0be3a17e110001;

