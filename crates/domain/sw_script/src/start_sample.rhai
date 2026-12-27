// A start page of your own. It plays without a click, on a page of its own that is never saved.
// It may make tracks, fill them, analyse them, move the view and arrange its tiles. It reaches no
// device, file, network or other project. Change it, press Try, then "Use as my start page".

// two values that turn around each other, 1000 samples a second
let pace = #{ start: now(), period: q("1 ms"), channels: 1 };
let made = capture.create_tracks(#{ tracks: [
    #{ name: "sine", kind: "Series", unit: "V", sampled: pace },
    #{ name: "cosine", kind: "Series", unit: "V", sampled: pace },
] });

// one drawn against the other, right of the timeline
fn first_channel(track) {
    #{ run: track.run, track: track.track, channel: 0 }
}
let pair = #{ x: first_channel(made[0]), y: first_channel(made[1]) };
layouts.open_widget("xy-view", #{ Pair: pair }, "Beside", 1, q("40 %"));

// 20 seconds in parts of 100 ms, the circle growing and shrinking
let sample = 0;
for part in 0..200 {
    let x = [];
    let y = [];
    for i in 0..100 {
        let turn = sample * 0.01;
        let size = 0.6 + 0.4 * sin(sample * 0.0007);
        x.push(size * cos(turn));
        y.push(size * sin(turn));
        sample += 1;
    }
    capture.append_samples(made[0], x, ());
    capture.append_samples(made[1], y, ());
    sleep(q("100 ms"));
}
