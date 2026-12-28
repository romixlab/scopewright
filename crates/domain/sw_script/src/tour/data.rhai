// scopewright 47
// Makes the data of the demo: a word on 8 digital lines, a sound whose spectrogram shows it, two PWM outputs that draw it in
// an XY view, and the frames of a CAN bus whose identifiers draw it. Every run makes the same data, from its start on.

// What to change: when each part begins, in seconds after the script starts, and the seed of the sound.
let begins = #{ bits: 0, sound: 17, pwm: 29, can: 42 };
let seed = 0x5c0be3a17e110001;

// The word in dots, 6 across and 8 down for a letter: `#` is lit. The top row is line 0.
let letters = [
    "###### ##.... ##.... ###### ....## ....## ....## ######", // S
    "###### ##.... ##.... ##.... ##.... ##.... ##.... ######", // C
    "###### ##..## ##..## ##..## ##..## ##..## ##..## ######", // O
    "###### ##..## ##..## ###### ##.... ##.... ##.... ##....", // P
    "###### ##.... ##.... #####. ##.... ##.... ##.... ######", // E
    "#....# #....# #....# #.##.# #.##.# #.##.# #.##.# ######", // W
    "###### ##..## ##..## ###### ##.##. ##..## ##..## ##..##", // R
    "###### ..##.. ..##.. ..##.. ..##.. ..##.. ..##.. ######", // I
    "###### ##.... ##.... ##.... ##.### ##..## ##..## ######", // G
    "##..## ##..## ##..## ###### ##..## ##..## ##..## ##..##", // H
    "###### ..##.. ..##.. ..##.. ..##.. ..##.. ..##.. ..##..", // T
];

// The word by the outline of its letters, one ring of points `x, y, x, y` after the other, `y` upwards. A ring inside
// another is a hole. The letter of each ring stands in `letter_of`.
let outline = [
    [1459, 456, 1456, 402, 1449, 352, 1438, 306, 1422, 263, 1403, 224, 1381, 188, 1357, 156, 1330, 127, 1300,
     102, 1269, 80, 1236, 60, 1203, 44, 1169, 30, 1135, 19, 1101, 11, 1067, 5, 1034, 1, 1002, 0, 122, 0, 122,
     325, 1000, 325, 1041, 329, 1074, 340, 1100, 359, 1119, 385, 1130, 417, 1134, 456, 1116, 528, 1073, 572,
     1002, 586, 499, 586, 431, 590, 370, 603, 316, 624, 269, 651, 229, 682, 194, 718, 166, 756, 144, 796, 127,
     839, 115, 881, 109, 922, 106, 960, 111, 1029, 123, 1090, 145, 1143, 173, 1190, 206, 1230, 242, 1264, 283,
     1292, 325, 1314, 370, 1331, 415, 1342, 458, 1349, 499, 1351, 1298, 1351, 1298, 1026, 501, 1026, 486, 1026,
     473, 1024, 462, 1021, 453, 1016, 446, 1011, 441, 1006, 437, 999, 434, 993, 432, 986, 432, 979, 431, 972,
     431, 965, 433, 953, 435, 942, 439, 934, 443, 927, 448, 922, 454, 918, 461, 915, 468, 913, 476, 912, 483,
     912, 491, 911, 499, 911, 1002, 911, 1082, 906, 1152, 891, 1215, 866, 1270, 834, 1317, 796, 1356, 753, 1389,
     706, 1415, 657, 1434, 605, 1448, 553, 1456, 503],
    [2995, 0, 2114, 0, 2067, 3, 2018, 11, 1966, 24, 1914, 43, 1865, 69, 1818, 102, 1775, 142, 1737, 189, 1704,
     243, 1679, 305, 1664, 376, 1659, 456, 1659, 896, 1660, 928, 1663, 960, 1669, 994, 1678, 1028, 1689, 1062,
     1702, 1096, 1719, 1129, 1738, 1161, 1761, 1192, 1786, 1222, 1815, 1249, 1847, 1274, 1882, 1296, 1921, 1314,
     1964, 1330, 2010, 1342, 2060, 1349, 2114, 1351, 2995, 1351, 2995, 1026, 2114, 1026, 2075, 1023, 2042, 1012,
     2017, 994, 1998, 968, 1987, 935, 1984, 894, 1984, 456, 1988, 417, 1999, 385, 2018, 359, 2043, 340, 2076,
     329, 2116, 325, 2995, 325],
    [4724, 456, 4721, 402, 4714, 352, 4702, 306, 4687, 263, 4668, 224, 4646, 188, 4622, 156, 4595, 127, 4565,
     102, 4534, 80, 4501, 60, 4468, 44, 4434, 30, 4400, 19, 4366, 11, 4332, 5, 4299, 1, 4268, 0, 3681, 0, 3635,
     3, 3586, 11, 3534, 24, 3482, 43, 3432, 69, 3386, 102, 3343, 142, 3305, 189, 3272, 243, 3247, 305, 3231,
     376, 3226, 456, 3226, 896, 3231, 975, 3247, 1046, 3272, 1108, 3305, 1162, 3343, 1210, 3386, 1249, 3432,
     1282, 3482, 1308, 3534, 1328, 3586, 1341, 3635, 1349, 3681, 1351, 4268, 1351, 4347, 1346, 4418, 1331, 4480,
     1306, 4535, 1274, 4582, 1236, 4621, 1193, 4654, 1146, 4680, 1097, 4699, 1045, 4713, 993, 4721, 943, 4724,
     896],
    [4399, 894, 4395, 935, 4384, 968, 4365, 994, 4339, 1012, 4307, 1023, 4268, 1026, 3684, 1026, 3644, 1023,
     3611, 1012, 3585, 993, 3566, 968, 3555, 935, 3551, 896, 3551, 456, 3555, 417, 3566, 385, 3585, 359, 3611,
     340, 3644, 329, 3684, 325, 4268, 325, 4308, 329, 4341, 340, 4366, 359, 4384, 385, 4395, 417, 4399, 456],
    [6490, 456, 6488, 402, 6481, 352, 6469, 306, 6453, 263, 6434, 224, 6412, 188, 6388, 156, 6361, 127, 6331,
     102, 6300, 80, 6268, 60, 6234, 44, 6201, 30, 6167, 19, 6132, 11, 6099, 5, 6066, 1, 6035, 0, 5449, 0, 5449,
     325, 6035, 325, 6075, 329, 6107, 340, 6132, 359, 6151, 385, 6161, 417, 6165, 456, 6165, 894, 6161, 935,
     6150, 968, 6132, 994, 6106, 1012, 6074, 1023, 6035, 1026, 5451, 1026, 5411, 1023, 5377, 1012, 5351, 993,
     5332, 968, 5321, 935, 5318, 896, 5318, -422, 4992, -422, 4992, 896, 4995, 950, 5002, 1000, 5014, 1046,
     5030, 1089, 5048, 1128, 5071, 1163, 5096, 1195, 5123, 1224, 5152, 1249, 5184, 1272, 5216, 1291, 5249, 1308,
     5283, 1321, 5317, 1332, 5352, 1341, 5386, 1347, 5418, 1350, 5449, 1351, 6035, 1351, 6089, 1349, 6139, 1342,
     6185, 1330, 6227, 1314, 6266, 1296, 6302, 1274, 6334, 1249, 6363, 1222, 6388, 1192, 6410, 1161, 6430, 1129,
     6446, 1096, 6460, 1062, 6471, 1028, 6479, 994, 6485, 960, 6489, 928, 6490, 896],
    [8221, 904, 8219, 858, 8211, 809, 8198, 758, 8178, 707, 8153, 659, 8121, 613, 8082, 571, 8035, 534, 7982,
     501, 7921, 476, 7851, 461, 7774, 456, 7188, 456, 7188, 765, 7774, 765, 7815, 770, 7849, 783, 7876, 806,
     7896, 835, 7908, 868, 7912, 906, 7908, 946, 7894, 979, 7872, 1006, 7843, 1026, 7810, 1038, 7774, 1042,
     7188, 1042, 7147, 1038, 7112, 1024, 7085, 1002, 7065, 973, 7053, 939, 7049, 901, 7049, 448, 7053, 407,
     7067, 374, 7089, 346, 7119, 326, 7152, 314, 7190, 310, 7774, 310, 7774, 0, 7188, 0, 7141, 3, 7093, 11,
     7042, 24, 6991, 43, 6943, 68, 6897, 101, 6855, 140, 6817, 186, 6785, 239, 6760, 301, 6745, 370, 6740, 448,
     6740, 904, 6743, 950, 6751, 998, 6764, 1049, 6783, 1100, 6808, 1149, 6841, 1194, 6880, 1237, 6926, 1274,
     6979, 1306, 7041, 1331, 7110, 1346, 7188, 1351, 7774, 1351, 7820, 1349, 7868, 1341, 7919, 1328, 7970, 1308,
     8019, 1283, 8064, 1251, 8107, 1212, 8144, 1165, 8176, 1112, 8201, 1051, 8216, 981],
    [10665, 1351, 10612, 1236, 10556, 1122, 10498, 1009, 10437, 899, 10374, 793, 10309, 691, 10243, 594, 10177,
     502, 10109, 414, 10041, 334, 9973, 261, 9906, 196, 9839, 139, 9774, 91, 9709, 52, 9647, 23, 9587, 6, 9529,
     0, 9506, 1, 9484, 6, 9464, 12, 9445, 22, 9427, 33, 9411, 47, 9397, 62, 9386, 80, 9376, 99, 9369, 119, 9365,
     141, 9364, 164, 9364, 770, 8719, 49, 8702, 34, 8683, 21, 8664, 12, 8645, 5, 8624, 1, 8604, 0, 8582, 1,
     8561, 6, 8541, 12, 8522, 22, 8505, 33, 8489, 47, 8475, 62, 8463, 80, 8453, 99, 8446, 119, 8441, 141, 8440,
     164, 8440, 1351, 8765, 1351, 8765, 581, 9412, 1305, 9437, 1325, 9465, 1340, 9496, 1349, 9528, 1352, 9559,
     1349, 9590, 1339, 9619, 1324, 9643, 1304, 9663, 1279, 9678, 1251, 9687, 1222, 9690, 1190, 9690, 418, 9758,
     486, 9821, 558, 9880, 631, 9935, 707, 9988, 784, 10038, 863, 10086, 943, 10132, 1024, 10176, 1106, 10218,
     1188, 10260, 1270, 10301, 1351],
    [11960, 1026, 11229, 1026, 11188, 1023, 11155, 1012, 11129, 993, 11110, 968, 11099, 935, 11095, 896, 11095,
     0, 10770, 0, 10770, 896, 10772, 950, 10779, 1000, 10791, 1046, 10807, 1089, 10826, 1128, 10848, 1163,
     10873, 1195, 10900, 1224, 10930, 1249, 10961, 1272, 10994, 1291, 11027, 1308, 11061, 1321, 11095, 1332,
     11129, 1341, 11163, 1347, 11195, 1350, 11226, 1351, 11960, 1351],
    [12504, 1629, 12179, 1629, 12179, 1922, 12504, 1922],
    [12504, 0, 12179, 0, 12179, 1351, 12504, 1351],
    [14285, -130, 14283, -184, 14276, -234, 14264, -281, 14248, -323, 14229, -363, 14208, -398, 14183, -430,
     14156, -459, 14126, -484, 14095, -507, 14063, -526, 14029, -542, 13995, -556, 13961, -567, 13927, -576,
     13893, -582, 13860, -585, 13829, -586, 13242, -586, 13242, -261, 13829, -261, 13869, -258, 13902, -246,
     13928, -228, 13946, -202, 13956, -169, 13960, -130, 13960, 896, 13956, 935, 13946, 968, 13928, 993, 13902,
     1012, 13869, 1023, 13829, 1026, 13242, 1026, 13205, 1022, 13174, 1010, 13148, 989, 13128, 963, 13116, 932,
     13112, 896, 13112, 456, 13116, 417, 13128, 385, 13146, 359, 13172, 340, 13205, 329, 13245, 325, 13829, 325,
     13829, 0, 13242, 0, 13211, 1, 13179, 5, 13145, 11, 13111, 19, 13077, 30, 13043, 44, 13010, 60, 12978, 80,
     12946, 102, 12917, 127, 12890, 156, 12865, 188, 12843, 224, 12824, 263, 12809, 306, 12797, 352, 12790, 402,
     12788, 456, 12788, 896, 12789, 928, 12792, 960, 12798, 994, 12807, 1028, 12818, 1062, 12831, 1096, 12848,
     1129, 12867, 1161, 12889, 1192, 12915, 1222, 12944, 1249, 12976, 1274, 13011, 1296, 13050, 1314, 13092,
     1330, 13139, 1342, 13189, 1349, 13242, 1351, 13829, 1351, 13860, 1350, 13893, 1347, 13927, 1341, 13961,
     1332, 13995, 1321, 14029, 1308, 14063, 1291, 14095, 1272, 14126, 1249, 14156, 1224, 14183, 1195, 14208,
     1163, 14229, 1128, 14248, 1089, 14264, 1046, 14276, 1000, 14283, 950, 14285, 896],
    [16085, 0, 15760, 0, 15760, 896, 15756, 935, 15746, 968, 15728, 993, 15702, 1012, 15670, 1023, 15630, 1026,
     15044, 1026, 15044, 1351, 15630, 1351, 15661, 1350, 15694, 1347, 15728, 1341, 15762, 1332, 15796, 1321,
     15829, 1308, 15863, 1291, 15895, 1272, 15926, 1249, 15956, 1224, 15983, 1195, 16008, 1163, 16029, 1128,
     16048, 1089, 16064, 1046, 16076, 1000, 16083, 950, 16085, 896],
    [14912, 0, 14588, 0, 14588, 1922, 14912, 1922],
    [17604, 1026, 17036, 1026, 17036, 0, 16708, 0, 16708, 1026, 16285, 1026, 16285, 1351, 16708, 1351, 16708,
     1792, 17036, 1792, 17036, 1351, 17604, 1351],
];
let letter_of = ["S", "c", "o", "o", "p", "e", "w", "r", "i", "i", "g", "h", "h", "t"];

// What this run makes. No part needs another: the app runs this text once for each, side by side, with this line naming it.
let parts = ["bits", "sound", "pwm", "can"];
let start = now();

// A run of samples at `rate` that begins `after` seconds from the start.
fn paced(start, after, rate, channels) {
    #{ start: start + q("1 s") * after, period: q(rate), channels: channels }
}

// The box around the points of `rings`: its left, right, bottom and top.
fn box_of(rings) {
    let found = [rings[0][0], rings[0][0], rings[0][1], rings[0][1]];
    for ring in rings {
        for (value, at) in ring {
            let side = if at % 2 == 0 { 0 } else { 2 };
            if value < found[side] { found[side] = value; }
            if value > found[side + 1] { found[side + 1] = value; }
        }
    }
    found
}

// ---- The word on 8 lines, at 500 kHz. One column of the word holds the whole word again, and so does one of that.

// The lit lines of each column of the word: bit 0 is the top row. A dark column stands between two letters.
fn columns_of(letters) {
    let columns = [];
    for (letter, nth) in letters {
        if nth > 0 { columns.push(0); }
        let rows = letter.split(" ");
        for column in 0..6 {
            let lit = 0;
            for (row, line) in rows { if row[column] == '#' { lit += 1 << line; } }
            columns.push(lit);
        }
    }
    columns
}

// The samples of the word with `length` samples a column. The column `zoom` holds the word of `inner` when there is one.
fn word_of(columns, length, zoom, inner) {
    let samples = blob();
    for (lit, column) in columns {
        samples.append(if column == zoom && inner != () { inner } else { blob(length, lit) });
    }
    samples
}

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

// The rings as one path for a pen: round each, on to its point nearest the next ring, and across there.
fn pen_path(rings) {
    let path = [];
    let entry = 0;
    for (ring, nth) in rings {
        let points = ring.len() / 2;
        let leave = entry;
        let next = 0;
        if nth + 1 < rings.len() {
            let near = nearest_points(ring, rings[nth + 1]);
            leave = near[0];
            next = near[1];
        }
        for step in 0..=(points + (leave + points - entry) % points) {
            let at = (entry + step) % points;
            path.push(ring[2 * at]);
            path.push(ring[2 * at + 1]);
        }
        entry = next;
    }
    path
}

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

// The letter whose ring reaches nearest `x`.
fn letter_at(x, reaches, letter_of) {
    let nearest = 0;
    let least = ();
    for (reach, ring) in reaches {
        let away = max(max(reach[0] - x, x - reach[1]), 0.0);
        if least == () || away < least { least = away; nearest = ring; }
    }
    letter_of[nearest]
}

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
