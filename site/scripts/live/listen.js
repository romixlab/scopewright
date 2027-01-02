// Eight seconds of the night, as sound and as a spectrogram.
function fft(re, im) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let b = n >> 1;
    for (; j & b; b >>= 1) j ^= b;
    j ^= b;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
    }
  }
  for (let l = 2; l <= n; l <<= 1) {
    const q = -TAU / l,
      wr = Math.cos(q),
      wi = Math.sin(q);
    for (let i = 0; i < n; i += l) {
      let cr = 1,
        ci = 0;
      for (let k = i, h = l >> 1; k < i + h; k++) {
        const xr = re[k + h] * cr - im[k + h] * ci,
          xi = re[k + h] * ci + im[k + h] * cr;
        re[k + h] = re[k] - xr;
        im[k + h] = im[k] - xi;
        re[k] += xr;
        im[k] += xi;
        const t = cr * wr - ci * wi;
        ci = cr * wi + ci * wr;
        cr = t;
      }
    }
  }
}
const SR = 24000;
let heard = null;
const CUT = 5.15; // the click lies here in the eight seconds
function hearing() {
  if (heard) return heard;
  const n = SR * 8,
    d = new Float32Array(n),
    r = rng(5),
    t0 = 21 * GAP - CUT;
  for (let i = 0; i < n; i++) d[i] = played(t0 + i / SR) * 0.55 + (r() - 0.5) * 0.006;
  const thud = (at, f, l, a) => {
    for (let i = 0; i < SR; i++) {
      const t = i / SR;
      d[Math.min(n - 1, Math.floor(at * SR) + i)] +=
        a * Math.exp(-t / l) * Math.sin(TAU * f * t) + a * 0.25 * Math.exp(-t / 0.006) * (r() - 0.5);
    }
  };
  thud(1.7, 92, 0.09, 0.4);
  thud(2.35, 86, 0.09, 0.34);
  thud(6.6, 1510, 0.22, 0.07);
  return (heard = d);
}
function sonogram(d, N, hop) {
  const win = Float64Array.from({ length: N }, (_, i) => 0.5 - 0.5 * Math.cos((TAU * i) / N)),
    cols = Math.floor((d.length - N) / hop),
    out = new Uint8Array((cols * N) / 2),
    re = new Float64Array(N),
    im = new Float64Array(N);
  for (let c = 0; c < cols; c++) {
    for (let i = 0; i < N; i++) {
      re[i] = d[c * hop + i] * win[i];
      im[i] = 0;
    }
    fft(re, im);
    for (let k = 0; k < N / 2; k++)
      out[(c * N) / 2 + k] = clamp((10 * Math.log10(re[k] * re[k] + im[k] * im[k] + 1e-9) + 34) / 62) * 255;
  }
  return { cols, rows: N / 2, out };
}
const ramp = (stops) => {
  const t = new Uint8Array(1024);
  for (let i = 0; i < 256; i++) {
    const x = (i / 255) * (stops.length - 1),
      k = Math.min(stops.length - 2, Math.floor(x));
    for (let c = 0; c < 3; c++) t[i * 4 + c] = mix(stops[k][c], stops[k + 1][c], x - k);
    t[i * 4 + 3] = 255;
  }
  return t;
};
const HEAT = ramp([
  [7, 10, 20],
  [18, 42, 92],
  [0, 118, 140],
  [60, 190, 120],
  [250, 214, 60],
  [255, 255, 240],
]);
function paintSono(s, w, h, top) {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const g = c.getContext("2d"),
    im = g.createImageData(w, h);
  for (let y = 0; y < h; y++) {
    const f = (1 - y / h) ** 1.9 * s.rows * top,
      k = Math.min(s.rows - 1, f | 0);
    for (let x = 0; x < w; x++) {
      const q = Math.min(s.cols - 1, Math.floor((x / w) * s.cols));
      let v = s.out[q * s.rows + k];
      const j = (y * w + x) * 4;
      im.data[j] = HEAT[v * 4];
      im.data[j + 1] = HEAT[v * 4 + 1];
      im.data[j + 2] = HEAT[v * 4 + 2];
      im.data[j + 3] = 255;
    }
  }
  g.putImageData(im, 0, 0);
  return c;
}
W.listen = (host, p) => {
  const c = canvas(host, "Spectrogram of eight seconds of music with one click in it", { cls: "sono" }),
    said = el("p", { cls: "said", role: "status" }),
    d = hearing(),
    s = sonogram(d, 1024, 160),
    img = paintSono(s, 1160, 300, 0.78);
  let guess = null,
    play = null,
    hov = null;
  const b = btn(
      "Play the eight seconds",
      () => {
        if (play) {
          hush();
          return;
        }
        play = sound(d, SR, {
          gain: 0.8,
          end: () => {
            play = null;
            b.textContent = "Play again";
            p.dirty = true;
          },
        });
        b.textContent = "Stop";
      },
      "b pri",
    ),
    show = btn("Show it to me", () => {
      guess = CUT;
      tell();
    });
  host.append(row(b, show), said);
  const tell = () => {
    const e = Math.abs(guess - CUT);
    said.textContent =
      e < 0.1
        ? "That is the one. A line through all frequencies lasts a few thousandths of a second."
        : Math.abs(guess - 1.8) < 0.25 || Math.abs(guess - 2.45) < 0.25
          ? "That is a step in the corridor. It is low and lasts longer."
          : Math.abs(guess - 6.75) < 0.3
            ? "That is the heating pipe. It rings at one frequency."
            : "Music only. Look for a thin upright line.";
    p.dirty = true;
  };
  c.addEventListener("pointerdown", (e) => {
    guess = ((e.clientX - c.getBoundingClientRect().left) / c.clientWidth) * 8;
    tell();
  });
  c.addEventListener("pointermove", (e) => {
    hov = e.pointerType === "mouse" ? (e.clientX - c.getBoundingClientRect().left) / c.clientWidth : null;
    p.dirty = true;
  });
  c.addEventListener("pointerleave", () => {
    hov = null;
    p.dirty = true;
  });
  return {
    away: hush,
    tick: () => !!play,
    go: () => {
      guess = CUT;
      tell();
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        sh = h - 24;
      g.imageSmoothingEnabled = true;
      g.drawImage(img, 0, 0, w, sh);
      g.font = fontOf(C, 12, 600, 1);
      g.textBaseline = "middle";
      for (let i = 0; i < 8; i += w < 500 ? 2 : 1) {
        g.fillStyle = C.mut;
        g.fillRect((i / 8) * w, sh, 1, 6);
        g.fillText(i + " s", (i / 8) * w + 5, sh + 13);
      }
      g.fillStyle = "#fff";
      for (const f of [200, 1000, 3000, 9000]) {
        const y = (1 - (f / ((SR / 2) * 0.78)) ** (1 / 1.9)) * sh;
        g.fillText(f >= 1000 ? f / 1000 + " kHz" : f + " Hz", 8, y);
      }
      if (hov != null) {
        const q = Math.min(s.cols - 1, Math.floor(hov * s.cols)),
          x = hov * w;
        g.strokeStyle = "#ffffffcc";
        g.lineWidth = 1.5;
        g.beginPath();
        for (let y = 0; y < sh; y += 2) {
          const k = ((1 - y / sh) ** 1.9 * s.rows * 0.78) | 0,
            v = s.out[q * s.rows + k] / 255;
          g.lineTo(x + v * 90 * (x > w - 100 ? -1 : 1), y);
        }
        g.stroke();
        g.fillStyle = "#ffffff66";
        g.fillRect(x, 0, 1, sh);
      }
      const mark = (t, col) => {
        const x = (t / 8) * w;
        g.fillStyle = col;
        g.fillRect(x - 1, 0, 2, h);
      };
      if (guess != null) mark(guess, Math.abs(guess - CUT) < 0.1 ? "#ff4b40" : "#fff");
      if (play) mark(play.at(), "#fff");
    },
  };
};
