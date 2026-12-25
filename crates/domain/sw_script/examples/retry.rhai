// scopewright 47
// Asks a chip at 0x48 for its first register until it answers, with a longer pause after each failure.
// Before the first run: VIO is on, and i2c[0] is a master.

let pause = q("10 ms");
let give_up = now() + q("5 s");
let answer = ();
let attempts = 0;

while answer == () {
    attempts += 1;
    try {
        answer = pw0.i2c[0].i2c_read(#{ Seven: 0x48 }, #{ RepeatedStart: #{ write: [0x00] } }, 1, ());
    } catch (why) {
        // A script that is stopped ends here all the same: a stop cannot be caught.
        if now() + pause > give_up {
            throw `no answer after ${attempts} attempts: ${why}`;
        }
        sleep(pause);
        pause = pause + pause;
    }
}
print(`answered at attempt ${attempts}`);
