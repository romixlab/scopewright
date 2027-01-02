// The lanes of the night, at every width from one bus transfer to eight hours.
const LOG = (t) => {
    const k = Math.floor(t / 60);
    return { t: k * 60, s: `buffer ${level(k * 60).toFixed(2)} ms, packets lost 0` };
  },
  KX = 21 * GAP,
  BYTE = 10 / 115200,
  LINE = "buffer 5.00 ms\r\n",
  LINE0 = KX - 0.00049;
const band = (g, a, seed, lo, hi) => {
  g.fillStyle = a.c;
  for (let x = Math.ceil(a.x0 / 3) * 3; x < a.x1; x += 3) {
    const h = a.h * (lo + (hi - lo) * hash(Math.round((a.T(x) / a.w) * 400) + seed));
    g.globalAlpha = 0.75;
    g.fillRect(x, a.y + a.h - h, 2, h);
  }
  g.globalAlpha = 1;
};
const amps = (t) =>
  0.31 +
  0.05 * Math.exp(-(((t % 1e-3) + 1e-3) % 1e-3) / 1.6e-4) +
  0.006 * Math.sin(t * 2.1e5) +
  0.012 * Math.sin(t * 14);
const NIGHTLANES = {
  i2c: {
    name: "I2C",
    c: "l4",
    sub: "to the FPGA",
    size: 1.75,
    val: (t) => (Math.abs(t - KX + 0.00027) < 9e-5 ? "read 0x1388" : "bus is free"),
    draw(g, a) {
      if (a.w > 12) {
        band(g, a, 5, 0.3, 0.8);
        return;
      }
      const off = (KX - 0.00034) % 1;
      for (let k = Math.floor(a.T(a.x0) - off) - 1; k <= a.T(a.x1); k++) {
        const t = k + off;
        if (t < 0) continue;
        if (a.w > 9e-4) {
          chip(g, a, t, t + 1.3e-4, a.w < 0.006 ? "read 0x14" : "", a.c, a.C.bg);
          continue;
        }
        const b = { ...a, y: a.y + 25, h: a.h - 25 },
          bit = 2.5e-6,
          t2 = t + 24 * bit,
          mk = (t0, s, n, c = a.c) =>
            chip(g, { ...a, h: 20 }, t0 + n * 9 * bit, t0 + (n * 9 + 8.6) * bit, s, c, a.C.bg);
        i2cBits(g, b, t, [0x84, 0x14], bit);
        i2cBits(g, b, t2, [0x85, 0x13, 0x88], bit, 1);
        ["write 0x42", "reg 0x14"].forEach((s, i) => mk(t, s, i));
        ["read 0x42", "0x13", "0x88"].forEach((s, i) => mk(t2, s, i));
      }
    },
  },
  log: {
    name: "UART",
    c: "l1",
    sub: "115,200 baud, 8N1",
    val: (t) => {
      const i = Math.floor((t - LINE0) / BYTE);
      return i >= 0 && i < 14 ? `“${LINE[i]}” ${hex(LINE.charCodeAt(i))}` : LOG(t).s.split(",")[0];
    },
    draw(g, a) {
      if (a.w > 9000) {
        band(g, a, 9, 0.2, 0.55);
        return;
      }
      if (a.w < 0.05) {
        [...LINE].forEach((ch, i) => {
          const t = LINE0 + i * BYTE,
            s = ch === " " ? "space" : ch === "\r" ? "CR" : ch === "\n" ? "LF" : ch,
            x0 = a.X(t),
            x1 = a.X(t + BYTE);
          if (x1 < a.x0 || x0 > a.x1) return;
          if (a.w > 9e-4) {
            chip(g, a, t, t + BYTE * 0.94, s, a.c, a.C.bg);
            return;
          }
          const q = { ...a, h: Math.min(18, a.h * 0.5) };
          chip(g, q, t + BYTE * 0.1, t + BYTE * 0.9, `${s}   ${hex(ch.charCodeAt(0))}`, a.c, a.C.bg);
          const y = a.y + q.h + 4,
            h = a.h - q.h - 4,
            b = [0, ...[...Array(8).keys()].map((j) => (ch.charCodeAt(0) >> j) & 1), 1];
          g.beginPath();
          b.forEach((v, j) => {
            const Y = y + (v ? 0 : h);
            g.lineTo(a.X(t + (j * BYTE) / 10), Y);
            g.lineTo(a.X(t + ((j + 1) * BYTE) / 10), Y);
          });
          g.strokeStyle = a.c;
          g.lineWidth = 1.8;
          g.stroke();
        });
      }
      const k0 = Math.floor(a.T(a.x0) / 60) - 1,
        k1 = Math.ceil(a.T(a.x1) / 60);
      for (let k = Math.max(0, k0); k <= k1; k++) {
        const e = LOG(k * 60 + 1);
        chip(g, a, e.t, e.t + 0.0042, "", a.c, a.C.bg);
        if (60 * a.k > 300) {
          g.fillStyle = a.C.ink;
          g.font = fontOf(a.C, 12, 500, 1);
          g.fillText(e.s, a.X(e.t + 0.0042) + 6, a.y + a.h / 2);
        }
      }
    },
  },
  packets: {
    name: "Packets",
    c: "l5",
    sub: "network, UDP",
    val: (t) => "no. " + thin(Math.floor(t * 1000)),
    draw(g, a) {
      if (a.w > 0.6) {
        band(g, a, 0, 0.55, 0.75);
        g.fillStyle = a.C.red;
        for (let k = 1; k <= CLICKS; k++) {
          const x = a.X(k * GAP);
          if (x > a.x0 - 2 && x < a.x1) g.fillRect(x - 1, a.y, 2, a.h);
        }
        return;
      }
      const i0 = Math.floor(a.T(a.x0) * 1000),
        i1 = Math.ceil(a.T(a.x1) * 1000);
      for (let i = i0; i <= i1; i++) {
        const t = (i + 0.06 + 0.05 * hash(i)) / 1000,
          drop = skips(t + 0.0009) > skips(t - 0.0001) && skips(t) > 0;
        chip(
          g,
          a,
          t,
          t + 1.26e-5 * 8,
          a.w < 0.02 ? thin(i) + (drop ? ", thrown away" : "") : "",
          drop ? a.C.red : a.c,
          a.C.bg,
        );
        if (a.w < 0.012 && a.k * 1.01e-4 < 60) {
          g.fillStyle = drop ? a.C.red : a.C.mut;
          g.font = fontOf(a.C, 12, 550, 1);
          g.fillText(drop ? "thrown away" : thin(i), a.X(t) + a.k * 1.01e-4 + 5, a.y + a.h / 2);
        }
      }
    },
  },
  supply: {
    name: "Supply",
    c: "l2",
    sub: "current",
    val: (t) => amps(t).toFixed(3) + " A",
    draw(g, a) {
      if (a.w > 0.05) {
        g.fillStyle = a.c;
        for (let x = a.x0; x < a.x1; x += 2) {
          const q = Math.round((a.T(x) / a.w) * 600),
            v = 0.45 + 0.1 * Math.sin(q / 23),
            d = 0.1 + 0.16 * hash(q);
          g.fillRect(x, a.y + a.h * (1 - v - d), 1.5, a.h * d * 2);
        }
      } else curve(g, a, amps, 0.28, 0.38, 1);
    },
  },
  buffer: {
    name: "Buffer",
    c: "l3",
    sub: "of the speaker",
    val: (t) => level(t).toFixed(3) + " ms",
    draw(g, a) {
      const fine = a.w < 0.12,
        f = (t) => level(t) + (fine ? 0.5 - ((((t / 1e-3) % 1) + 1) % 1) : 0),
        Y = (v) => a.y + a.h - ((v - 3.4) / 2.2) * a.h;
      if (fine) {
        curve(g, a, f, 3.4, 5.6, 0.75);
        return;
      }
      g.beginPath();
      g.moveTo(a.x0, Y(level(a.T(a.x0))));
      const k0 = Math.floor(a.T(a.x0) / GAP) + 1,
        k1 = Math.min(CLICKS, Math.floor(a.T(a.x1) / GAP));
      for (let k = k0; k <= k1; k++) {
        const x = a.X(k * GAP);
        g.lineTo(x, Y(5));
        g.lineTo(x, Y(4));
      }
      g.lineTo(a.x1, Y(level(a.T(a.x1) - 1e-9)));
      g.strokeStyle = a.c;
      g.lineWidth = 2;
      g.stroke();
    },
  },
  mic: {
    name: "Microphone",
    c: "mut",
    sub: "sound card",
    size: 0.8,
    val: (t) => {
      const d = sinceClick(t);
      return skips(t) && d < 0.01 ? "click" : (-34 + 6 * hash(Math.floor(t * 8))).toFixed(0) + " dB";
    },
    draw(g, a) {
      const m = a.y + a.h / 2,
        H = a.h / 2;
      g.fillStyle = a.c;
      if (a.w < 0.25) {
        g.beginPath();
        const st = a.w < 0.05 ? 1 : 0.5;
        for (let x = a.x0; x <= a.x1; x += st) g.lineTo(x, m - clamp(played(a.T(x)) * 0.9, -1, 1) * H);
        g.strokeStyle = a.c;
        g.lineWidth = 1.8;
        g.stroke();
        return;
      }
      const sw = a.w > 300 ? 2 : 1.5;
      for (let x = a.x0; x < a.x1; x += sw) {
        const t = a.T(x),
          q = Math.round((t / a.w) * 700);
        let v;
        if (a.w < 30) {
          const n = Math.floor(t / 0.32);
          v = (0.16 + 0.5 * Math.exp(-(t / 0.32 - n) * 1.4)) * (0.5 + 0.5 * hash(Math.round(((t * 700) / a.w) * 3)));
        } else v = (0.17 + 0.06 * Math.sin(t / 611) + 0.05 * Math.sin(t / 97)) * (0.55 + 0.45 * hash(q));
        g.fillRect(x, m - v * H, sw - 0.5, 2 * v * H);
      }
      for (const n of NOISES) {
        const x = a.X(n.t);
        if (x < a.x0 - 2 || x > a.x1) continue;
        const sp = n.k === 0;
        g.fillStyle = sp ? a.C.red : a.c;
        const wd = Math.max(sp ? 2 : 1, n.d * 2 * a.k),
          v = (sp ? 0.95 : n.a) * H;
        if (wd < 4) g.fillRect(x - wd / 2, m - v, wd, 2 * v);
        else {
          g.beginPath();
          g.moveTo(x, m - v);
          g.lineTo(x + wd, m);
          g.lineTo(x, m + v);
          g.fill();
        }
      }
    },
  },
};
const nearClick = (t) => clamp(Math.round(t / GAP), 1, CLICKS) * GAP;
