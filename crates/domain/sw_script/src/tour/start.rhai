// ---- Where the view is. A place is a start and a length, in seconds from the beginning of a scene.

// The 3 s around `t`, which stands at 80 %. The view adds 5 % of room on each side by itself.
fn along(t) {
    let length = 3.0 / 1.1;
    [t - 0.9 - length / 2.0, length]
}

// `part` once it was shown for `seconds`: a little more of it each second, so the picture never stands still.
fn crept(part, seconds) {
    let more = part[1] * 0.01 * seconds;
    [part[0] - more / 2.0, part[1] + more]
}

// The view on its way from `a` to `b`, `share` of the way from 0 to 1: slow at both ends, zooming evenly.
fn between(a, b, share) {
    let eased = share * share * (3.0 - 2.0 * share);
    let length = a[1] * (b[1] / a[1]) ** eased;
    let across = (b[0] - a[0]) / (a[1] - b[1]);
    [a[0] + across * (a[1] - length), length]
}

// The place `t` seconds into `legs`, which begin at `from`.
fn dived(from, legs, t) {
    for leg in legs {
        if t < leg.takes { return between(from, leg.to, t / leg.takes); }
        t -= leg.takes;
        from = leg.to;
    }
    from
}

// All `length` seconds of a scene from the moment they are recorded; until then the view goes along.
fn whole_of(length, t) {
    if t < length { along(t) } else { crept([0.0, length], max(t - length - 0.5, 0.0)) }
}

// The word: along it, all of it, at 9 s into a column of its O, where the word is written again, and back out.
fn over_bits(length, t) {
    let dive = 9.0;
    if t < dive { return whole_of(length, t); }
    dived(whole_of(length, dive), [
        #{ takes: 2.8, to: [1.132096, 0.080864] },
        #{ takes: 2.8, to: [1.146992, 0.001064] },
        #{ takes: 1.4, to: [1.147174, 0.000056] },
        #{ takes: 1.0, to: [0.0, length] },
    ], t - dive)
}

// The PWM outputs: along them, then in 2 s into 8 of their periods.
fn over_pwm(length, t) {
    let periods = [4.0, 0.0008];
    if t < length { return along(t); }
    if t < length + 2.0 { between([0.0, length], periods, (t - length) / 2.0) } else { crept(periods, t - length - 2.0) }
}

// The tracks that the analyses of this kind made.
fn results_of(kind) {
    let found = [];
    for info in session.analyses.list() {
        if kind in info { found.push(info[kind].output); }
    }
    found
}

// ---- The rounds. The first makes each scene as the view goes along it; the later ones move the view over the same data.

let sides = box_of(outline);
let recorded = #{ bits: 7 * 76 * 76 * 76 / 500000.0, sound: 6.0, pwm: 8.0, can: 6.0 }; // seconds of each scene

// what each scene keeps from turn to turn, once it began
let bits = ();
let sound = ();
let pwm = ();
let can = ();
let duties = [];       // of the two PWM outputs, 8000 each
// what makes one block after the other stands by itself: in a map its `next` would look like the wait for an item
let hiss = ();         // of the sound
let outputs = [];      // the two PWM outputs
let filters = [];      // and the filter of each
let lanes = #{};       // the tracks of each scene, the last one first: what the view goes to last is whole in view
let xy = ();           // the XY view while it is open

let start = now();
let last = start;
let t = 0.0;           // how far the round is, in seconds
let is_first = true;
let shown = "";        // the lanes in view
let was_whole = false;

loop {
    // a round counts only while the page plays: after a pause it goes on where it was
    let moment = now();
    t += min((moment - last).value("s"), 0.1);
    last = moment;
    if t >= lasts {
        t -= lasts;
        is_first = false;
    }
    let scene = if t < begins.sound { "bits" } else if t < begins.pwm { "sound" } else if t < begins.can { "pwm" }
        else if t < begins.rest { "can" } else { "rest" };
    let into = if scene == "rest" { 0.0 } else { t - begins[scene] };

    // The word on 8 lines, at 500 kHz. One column of the word holds the whole word again, and so does one of that.
    if is_first && scene == "bits" {
        if bits == () {
            let columns = columns_of(letters);
            let zoom = 14; // the left stroke of the O, which is lit on every line
            let made = capture.create_block_tracks(#{ tape: "Bits", tracks: [
                #{ name: "GPIO port", holds: #{ Levels: paced(start, begins.bits, "500 kHz", 8) } },
            ] });
            bits = #{ track: made[0], columns: columns, zoom: zoom, inner: word_of(columns, 7, zoom, ()), done: 0 };
            lanes.bits = made;
        }
        // half a column at a time
        let half = 7 * 76 * 38;
        while bits.done < 2 * 76 && (bits.done + 1) * half / 500000.0 <= into {
            let column = bits.done / 2;
            let block = if column == bits.zoom {
                // this half of the column holds 38 columns of the word, one of which holds the word again
                let first = 38 * (bits.done % 2);
                word_of(bits.columns.extract(first, 38), 7 * 76, bits.zoom - first, bits.inner)
            } else { blob(half, bits.columns[column]) };
            capture.append_levels(bits.track, block, ());
            bits.done += 1;
        }
    }

    // The sound: noise as loud at each moment and frequency as the word is dark there, at 48 kHz.
    if is_first && scene == "sound" {
        if sound == () {
            let samples = 6 * 48000;
            let points = 4096; // of a frame: what the spectrogram takes for a column
            let hop = 1024;    // from a frame to the next
            let frames = (samples - points) / hop + 1;
            let margin = 14;   // frames before and after the word
            let low = 171;     // the word reaches from 2 kHz
            let high = 1536;   // to 18 kHz, each 48 kHz / 4096
            let quiet = [];
            quiet.pad(points / 2, 0.0002);
            let made = capture.create_block_tracks(#{ tape: "Sound", tracks: [
                #{ name: "Sound", holds: #{ Numbers: paced(start, begins.sound, "48 kHz", 1) } },
            ] });
            sound = #{
                track: made[0], samples: samples, hop: hop, frames: frames, margin: margin, low: low, quiet: quiet,
                inside: fill_outline(outline, frames - 2 * margin, high - low),
                frame: 0, done: 0,
            };
            hiss = noise(seed, points, hop);
            lanes.sound = made;
        }
        // two frames at a time
        while sound.done < sound.samples && min(sound.done + 2 * sound.hop, sound.samples) / 48000.0 <= into {
            let block = [];
            for turn in 0..2 {
                let frame = sound.frame + turn;
                // the frames that are over by then still sound a little
                block += if frame >= sound.margin && frame < sound.frames - sound.margin {
                    hiss.next_column(sound.inside, frame - sound.margin, sound.low, 0.006, 0.0002)
                } else {
                    hiss.next(if frame >= sound.frames { [] } else { sound.quiet })
                };
            }
            block.truncate(sound.samples - sound.done);
            capture.append_samples(sound.track, block, ());
            sound.frame += 2;
            sound.done += block.len();
        }
    }

    // Two PWM outputs and each through a low-pass filter: against each other the filtered ones draw the outline.
    if is_first && scene == "pwm" {
        if pwm == () {
            let wide = 0.9 / (sides[1] - sides[0]);          // the word spans duties of 0.05 to 0.95
            let middle = (sides[2] + sides[3]) / 2.0;
            let pen = points_along(pen_path(outline), 8000); // 1000 points a second
            duties = [pen.x.map(|x| 0.05 + (x - sides[0]) * wide), pen.y.map(|y| 0.5 + (y - middle) * wide)];
            let levels = #{ Levels: paced(start, begins.pwm, "200 kHz", 1) };
            let filtered = #{ Numbers: paced(start, begins.pwm, "20 kHz", 1) };
            let made = capture.create_block_tracks(#{ tape: "PWM to XY", tracks: [
                #{ name: "PWM X", holds: levels }, #{ name: "X out", holds: filtered },
                #{ name: "PWM Y", holds: levels }, #{ name: "Y out", holds: filtered },
            ] });
            pwm = #{ tracks: made, done: 0 };
            outputs = [pulse_width(20), pulse_width(20)]; // 10 000 periods a second
            filters = [low_pass(100.0, 200000.0, duties[0][0]), low_pass(100.0, 200000.0, duties[1][0])];
            lanes.pwm = [made[3], made[2], made[1], made[0]];
        }
        // 125 points at a time
        while pwm.done < 64 && (pwm.done + 1) * 0.125 <= into {
            for axis in 0..2 {
                // one point more, for the way to it
                let some = straight_between(duties[axis].extract(pwm.done * 125, 126), 10).extract(0, 1250);
                let levels = outputs[axis].next(some);
                capture.append_levels(pwm.tracks[2 * axis], levels, ());
                capture.append_samples(pwm.tracks[2 * axis + 1], filters[axis].next(levels, 10, 5), ());
            }
            pwm.done += 1;
        }
    }

    // The frames of a CAN bus: 32 rows of identifiers, 120 columns of 50 ms, up to 9 frames where the word covers a cell.
    if is_first && scene == "can" {
        if can == () {
            let made = capture.create_block_tracks(#{ tape: "CAN bus", tracks: [
                #{ name: "500 kbit/s", holds: #{ CanFrames: q("500 kBd") } },
            ] });
            // a lane for each 16 identifiers, which fills as the frames come
            for lane in 0..8 {
                let first = 0x100 + 16 * lane;
                let filter = #{ field: "frame.id.Standard", above: first - 0.5, below: first + 15.5 };
                session.analyses.start(made[0], (), #{ Filter: #{ filter: filter, label: `IDs 0x1${lane}0-0x1${lane}F` } });
            }
            can = #{
                track: made[0], done: 0,
                covered: fill_outline(outline, 120, 32),
                reaches: outline.map(|ring| box_of([ring])),
            };
            lanes.can = results_of("Filter");
            lanes.can.reverse();
            lanes.can.push(made[0]);
        }
        while can.done < 120 && (can.done + 1) * 0.05 <= into {
            let column = can.done;
            let counts = scaled(can.covered.cells(column), 9.0, 0.0).map(|count| count.round());
            let ids = [];
            for turn in 0..9 {
                for (count, row) in counts { if count > turn { ids.push(0x100 + 4 * row + turn % 4); } }
            }
            if !ids.is_empty() {
                let x = sides[0] + (column + 0.5) / 120.0 * (sides[1] - sides[0]);
                let text = blob();
                text.append(letter_at(x, can.reaches, letter_of));
                text.pad(8, text[0]);
                let from = start + q("1 s") * begins.can + q("50 ms") * column;
                let apart = q("1 ns") * (50000000 / ids.len());
                capture.append_frames(can.track, rows_of(#{ at: evenly(from, apart, ids.len()), id: ids, data: text }));
            }
            can.done += 1;
        }
    }

    // What is computed once a scene is recorded: the spectrogram, in which the word stands, and the frames per identifier.
    let part = if scene == "sound" && into >= recorded.sound { "spectrogram" }
        else if scene == "can" && into >= 8.0 { "heat map" } else { scene };
    if is_first && part == "spectrogram" && shown != part {
        let settings = #{ fft: 4096, window: "Hann", overlap: 3072, engine: "RustFft", channel: 0 };
        session.analyses.start(sound.track, (), #{ Spectrogram: settings });
        lanes[part] = results_of("Spectrogram");
        lanes[part].push(sound.track);
    }
    if is_first && part == "heat map" && shown != part {
        session.analyses.start(can.track, (), #{ HeatMap: #{
            window: q("50 ms"), step: q("50 ms"), field: "frame.id.Standard", origin: 0x100, width: 4, bins: 32, pow10: 0,
            label: "Frames per ID", low_end_on_top: true,
        } });
        lanes[part] = results_of("HeatMap");
        lanes[part].push(can.track);
    }

    // The filtered outputs against each other, right of the timeline, while their scene lasts.
    if scene == "pwm" && xy == () {
        let across = pwm.tracks[1];
        let up = pwm.tracks[3];
        let pair = #{ x: #{ run: across.run, track: across.track, channel: 0 }, y: #{ run: up.run, track: up.track, channel: 0 } };
        xy = layouts.open_widget("xy-view", #{ Pair: pair }, "Beside", 1, q("45 %")).widget;
    }
    if scene != "pwm" && xy != () {
        layouts.close_widget(xy);
        xy = ();
    }

    // The view. Between two rounds it stays where it was.
    if scene != "rest" {
        let length = recorded[scene];
        let place = if scene == "bits" { over_bits(length, into) } else if scene == "pwm" { over_pwm(length, into) } else {
            whole_of(length, into)
        };
        let from = start + q("1 s") * begins[scene];
        let range = #{ start: from + q("1 s") * place[0], end: from + q("1 s") * (place[0] + place[1]) };
        if part != shown {
            view.show(range, lanes[part]);
            shown = part;
        }
        // it glides to the whole scene once and has half a second for it; else it is moved a little each turn
        let is_whole = scene != "pwm" && into >= length && into < length + 0.5;
        if !is_whole { view.glide(range, q("0 ms")); } else if !was_whole { view.glide(range, q("300 ms")); }
        was_whole = is_whole;
    }
    sleep(q("16 ms"));
}
