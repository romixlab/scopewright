// What this run makes. No part needs another: the app runs this text once for each, side by side, with this line naming it.
let parts = ["bits", "sound", "pwm", "can"];
let start = now();

// ---- The word on 8 lines, at 500 kHz. One column of the word holds the whole word again, and so does one of that.

if "bits" in parts {
    let columns = columns_of(letters);
    let zoom = 14; // the left stroke of the O, which is lit on every line
    let inner = word_of(columns, 7, zoom, ());
    inner = word_of(columns, 7 * 76, zoom, inner);

    let lines = capture.create_block_tracks(#{ tape: "Bits", tracks: [
        #{ name: "GPIO port", holds: #{ Levels: paced(start, begins.bits, "500 kHz", 8) } },
    ] })[0];
    for (lit, column) in columns {
        capture.append_levels(lines, if column == zoom { inner } else { blob(7 * 76 * 76, lit) }, ());
        progress(column + 1, columns.len());
    }
}

// ---- The sound: noise as loud at each moment and frequency as the word is dark there, at 48 kHz for 6 s.

if "sound" in parts {
    let sound = capture.create_block_tracks(#{ tape: "Sound", tracks: [
        #{ name: "Sound", holds: #{ Numbers: paced(start, begins.sound, "48 kHz", 1) } },
    ] })[0];
    let samples = 6 * 48000;
    let points = 4096; // of a frame: what the spectrogram takes for a column
    let hop = 1024;    // from a frame to the next
    let frames = (samples - points) / hop + 1;
    let margin = 14;   // frames before and after the word
    let low = 171;     // the word reaches from 2 kHz
    let high = 1536;   // to 18 kHz, each 48 kHz / 4096
    let inside = fill_outline(outline, frames - 2 * margin, high - low);
    let quiet = [];
    quiet.pad(points / 2, 0.0002);
    let hiss = noise(seed, points, hop);
    let made = 0;
    let block = [];
    let frame = 0;
    while made < samples {
        // the frames that are over by then still sound a little
        block += if frame >= margin && frame < frames - margin {
            hiss.next_column(inside, frame - margin, low, 0.006, 0.0002)
        } else {
            hiss.next(if frame >= frames { [] } else { quiet })
        };
        frame += 1;
        if block.len() == 16 * hop || made + block.len() >= samples {
            block.truncate(samples - made);
            capture.append_samples(sound, block, ());
            made += block.len();
            block = [];
        }
        if frame <= frames { progress(frame, frames); }
    }
}

// ---- Two PWM outputs and each through a low-pass filter: against each other the filtered ones draw the outline.

let sides = box_of(outline);

if "pwm" in parts {
    let wide = 0.9 / (sides[1] - sides[0]);      // the word spans duties of 0.05 to 0.95
    let middle = (sides[2] + sides[3]) / 2.0;
    let pen = points_along(pen_path(outline), 8000); // 1000 points a second
    let duties = [pen.x.map(|x| 0.05 + (x - sides[0]) * wide), pen.y.map(|y| 0.5 + (y - middle) * wide)];

    let bits = #{ Levels: paced(start, begins.pwm, "200 kHz", 1) };
    let filtered = #{ Numbers: paced(start, begins.pwm, "20 kHz", 1) };
    let outs = capture.create_block_tracks(#{ tape: "PWM to XY", tracks: [
        #{ name: "PWM X", holds: bits }, #{ name: "X out", holds: filtered },
        #{ name: "PWM Y", holds: bits }, #{ name: "Y out", holds: filtered },
    ] });
    for axis in 0..2 {
        let output = pulse_width(20); // 10 000 periods a second
        let filter = low_pass(100.0, 200000.0, duties[axis][0]);
        for part in 0..16 {
            // one point more, for the way to it
            let some = straight_between(duties[axis].extract(part * 500, 501), 10).extract(0, 5000);
            let levels = output.next(some);
            capture.append_levels(outs[2 * axis], levels, ());
            capture.append_samples(outs[2 * axis + 1], filter.next(levels, 10, 5), ());
            progress(16 * axis + part + 1, 32);
        }
    }
}

// ---- The frames of a CAN bus: 32 rows of identifiers, 120 columns of 50 ms, up to 9 frames where the word covers a cell.

if "can" in parts {
    let bus = capture.create_block_tracks(#{ tape: "CAN bus", tracks: [#{ name: "500 kbit/s", holds: #{ CanFrames: q("500 kBd") } }] })[0];
    let covered = fill_outline(outline, 120, 32);
    let reaches = outline.map(|ring| box_of([ring]));
    let frames = []; // those not written yet: a call takes 1024
    for column in 0..120 {
        let counts = scaled(covered.cells(column), 9.0, 0.0).map(|count| count.round());
        let ids = [];
        for turn in 0..9 {
            for (count, row) in counts { if count > turn { ids.push(0x100 + 4 * row + turn % 4); } }
        }
        if !ids.is_empty() {
            let x = sides[0] + (column + 0.5) / 120.0 * (sides[1] - sides[0]);
            let letters = blob();
            letters.append(letter_at(x, reaches, letter_of));
            letters.pad(8, letters[0]);
            let from = start + q("1 s") * begins.can + q("50 ms") * column;
            let apart = q("1 ns") * (50000000 / ids.len());
            frames += rows_of(#{ at: evenly(from, apart, ids.len()), id: ids, data: letters });
        }
        if frames.len() > 1024 - 9 * 32 || column == 119 {
            capture.append_frames(bus, frames);
            frames = [];
        }
        progress(column + 1, 120);
    }
}
