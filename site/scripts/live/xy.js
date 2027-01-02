// What was sent against what was played, as light on a tube.
const TUBES = {
  P31: ["green, short", [60, 255, 120], [60, 255, 120], 0.22],
  P1: ["green", [90, 255, 90], [70, 220, 70], 0.35],
  P3: ["amber", [255, 176, 40], [255, 130, 20], 0.5],
  P7: ["blue, yellow afterglow", [150, 190, 255], [215, 225, 60], 1.5],
  P11: ["blue, fast", [80, 130, 255], [70, 90, 255], 0.12],
  P39: ["green, long", [120, 255, 150], [70, 255, 110], 2.6],
};
// The dots of the grid along each side.
const DOTS = 24;
W.xy = (host, p) => {
  const wrap = el("div", { cls: "tube" });
  host.append(wrap);
  const c = canvas(
    wrap,
    "Tube screen: the sound that was sent moves the beam sideways, the sound that was played moves it up and down",
  );
  let tube = "P7",
    src = 0,
    t = GAP * 0.1,
    speed = GAP / 11,
    run = !calm.matches,
    ph = 0,
    lag = [],
    flash = 0;
  const buf = document.createElement("canvas");
  const say = el("output", { cls: "tnum", "aria-live": "off" }),
    run1 = btn(run ? "Pause" : "Run", () => {
      run = !run;
      run1.textContent = run ? "Pause" : "Run";
    }),
    dl = slide(
      "Delay",
      0,
      1,
      0.001,
      0.1,
      (v) => {
        t = (Math.floor(t / GAP) + v) * GAP;
        clear();
        shine();
        p.dirty = true;
      },
      (v) => (4 + v).toFixed(2) + " ms",
    );
  host.append(
    row(
      chips("Sound", ["440 Hz", "1 kHz", "Music"], (i) => {
        src = i;
        clear();
        shine();
        p.dirty = true;
      }),
      run1,
      dl,
    ),
    row(
      chips(
        "Tube",
        Object.keys(TUBES),
        (i) => {
          tube = Object.keys(TUBES)[i];
          nm.textContent = TUBES[tube][0];
          clear();
          shine();
          p.dirty = true;
        },
        3,
      ),
      nmw(),
    ),
  );
  function nmw() {
    nm = el("span", { cls: "mutt" }, TUBES[tube][0]);
    return nm;
  }
  var nm;
  const size = () => {
      const s = Math.round(clamp(c.clientWidth * Math.min(devicePixelRatio || 1, 1.6), 200, 760));
      if (buf.width !== s) {
        buf.width = buf.height = s;
        return true;
      }
    },
    clear = () => buf.getContext("2d").clearRect(0, 0, buf.width, buf.height);
  const sig = (x) => (src === 2 ? music(x) * 0.8 : 0.74 * Math.sin(TAU * (src ? 1000 : 440) * x));
  function shine() {
    for (let i = 0; i < 7; i++) beam(1);
  } // a picture that stands still has had its light already
  function beam(dt) {
    const g = buf.getContext("2d"),
      s = buf.width,
      [, hot] = TUBES[tube],
      dly = 4e-3 + ((t % GAP) / GAP) * 1e-3,
      n = src === 2 ? 1500 : 420,
      len = src === 2 ? 0.06 : 0.0068;
    g.globalCompositeOperation = "lighter";
    g.lineJoin = "round";
    ph += 0.0137;
    const base = src === 2 ? ((t * 0.045) % 900) + 3 : ph;
    g.beginPath();
    for (let i = 0; i <= n; i++) {
      const x = base + (i / n) * len,
        r = 0.004;
      g.lineTo(
        (0.5 + 0.46 * (sig(x) + r * (Math.random() - 0.5))) * s,
        (0.5 - 0.46 * (sig(x - dly) + r * (Math.random() - 0.5))) * s,
      );
    }
    const k = (src === 2 ? 0.5 : 0.42) * clamp(dt * 60, 0.4, 1.4);
    g.strokeStyle = `rgba(${hot},${0.09 * k})`;
    g.lineWidth = s / 46;
    g.stroke();
    g.strokeStyle = `rgba(${hot},${0.28 * k})`;
    g.lineWidth = s / 130;
    g.stroke();
    g.strokeStyle = `rgba(255,255,255,${0.3 * k})`;
    g.lineWidth = s / 400;
    g.stroke();
  }
  return {
    go: (s = 2, tb = "P7") => {
      src = s;
      tube = tb;
      clear();
      for (let i = 0; i < 10; i++) {
        t += 0.35 * speed * 0.05;
        fade(0.016);
        beam(0.016);
      }
      run = false;
    },
    tick: (dt) => {
      if (size()) shine();
      if (!run) return false;
      const k0 = Math.floor(t / GAP);
      t += dt * speed;
      if (Math.floor(t / GAP) > k0) flash = 1;
      flash = Math.max(0, flash - dt * 1.6);
      fade(dt);
      beam(dt);
      if (document.activeElement !== dl.input) dl.put((t % GAP) / GAP);
      return true;
    },
    draw() {
      const { g, w, h } = pen(c, 1.6),
        D = Math.min(w, h),
        x0 = (w - D) / 2,
        r = D * 0.09;
      g.save();
      g.beginPath();
      g.roundRect(x0, 0, D, D, r);
      g.clip();
      const [, , cool] = TUBES[tube],
        gr = g.createRadialGradient(w / 2, D * 0.46, D * 0.1, w / 2, D / 2, D * 0.72);
      gr.addColorStop(0, `rgb(${cool.map((v) => (8 + v * 0.07) | 0)})`);
      gr.addColorStop(1, `rgb(${cool.map((v) => (2 + v * 0.018) | 0)})`);
      g.fillStyle = gr;
      g.fillRect(x0, 0, D, D);
      // dots out to the rim: nothing that is drawn sticks out of them
      g.fillStyle = `rgba(${cool},.34)`;
      const dot = Math.max(1.2, D / 400);
      for (let i = 0; i < DOTS; i++)
        for (let j = 0; j < DOTS; j++)
          g.fillRect(x0 + ((i + 0.5) / DOTS) * D - dot / 2, ((j + 0.5) / DOTS) * D - dot / 2, dot, dot);
      g.globalCompositeOperation = "lighter";
      g.drawImage(buf, x0, 0, D, D);
      g.globalCompositeOperation = "source-over";
      g.font = fontOf(p.C, 13, 650, 1);
      g.textBaseline = "middle";
      g.fillStyle = `rgba(${cool},.95)`;
      g.fillText("sent →", x0 + D - 66, D / 2 - 12);
      g.fillText("played ↑", x0 + D / 2 + 8, 20);
      g.fillText(`delay ${(4 + (t % GAP) / GAP).toFixed(2)} ms`, x0 + r * 0.5, D - 22);
      if (flash > 0.02) {
        g.globalAlpha = Math.min(1, flash * 1.6);
        g.fillStyle = "#ff5a50";
        g.font = fontOf(p.C, 17, 800);
        g.fillText("one packet thrown away", x0 + r * 0.5, 26);
        g.globalAlpha = 1;
      }
      const gl = g.createLinearGradient(x0, 0, x0 + D * 0.5, D * 0.6);
      gl.addColorStop(0, "rgba(255,255,255,.08)");
      gl.addColorStop(0.5, "rgba(255,255,255,0)");
      g.fillStyle = gl;
      g.fillRect(x0, 0, D, D);
      g.restore();
    },
  };
  function fade(dt) {
    const g = buf.getContext("2d"),
      a = 1 - Math.exp(-dt / TUBES[tube][3]);
    g.globalCompositeOperation = "destination-out";
    g.fillStyle = `rgba(0,0,0,${Math.max(a, 0.012)})`;
    g.fillRect(0, 0, buf.width, buf.height);
    if (tube === "P7") {
      const [, , cool] = TUBES.P7;
      g.globalCompositeOperation = "source-atop";
      g.fillStyle = `rgba(${cool},${Math.min(0.5, dt * 2.2)})`;
      g.fillRect(0, 0, buf.width, buf.height);
    }
  }
};
