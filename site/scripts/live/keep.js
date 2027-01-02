// A week alone with a keep rule.
const places = (n) => (n === 1 ? "One place with an error is" : n + " places with an error are");
W.keep = (host, p) => {
  const WEEK = 604800,
    ERR = [0.071, 0.19, 0.1935, 0.342, 0.48, 0.61, 0.6125, 0.778, 0.902].map((x) => x * WEEK),
    BPS = 288000;
  let newest = 3600 * 6,
    around = 1800,
    on = true,
    now = 0,
    goal = false;
  const c = canvas(host, "One week of packets. Bright parts are kept.", { cls: "week" }),
    big = el("p", { cls: "big", role: "status" });
  const kept = () => {
      const iv = ERR.filter((t) => t < now).map((t) => [Math.max(0, t - around), Math.min(now, t + around)]);
      iv.push([Math.max(0, now - newest), now]);
      iv.sort((a, b) => a[0] - b[0]);
      const m = [];
      for (const x of iv) {
        const l = m.at(-1);
        if (l && x[0] <= l[1]) l[1] = Math.max(l[1], x[1]);
        else m.push([...x]);
      }
      return m;
    },
    gb = (s) => (s * BPS) / 1e9,
    tell = () => {
      const s = on ? kept().reduce((a, [x, y]) => a + y - x, 0) : now;
      big.replaceChildren(
        el("b", {}, gb(s).toFixed(s * BPS < 1e10 ? 1 : 0) + " GB"),
        on
          ? ` on the disk, instead of ${gb(now).toFixed(0)} GB. ` +
              `${places(ERR.filter((t) => t < now).length)} whole.`
          : ` on the disk. All of it, and growing by 25 GB a day.`,
      );
      p.dirty = true;
    };
  const hrs = (v) => (v < 3600 ? Math.round(v / 60) + " min" : +(v / 3600).toFixed(1) + " h"),
    rb = btn(
      "Rule on",
      () => {
        on = !on;
        rb.textContent = on ? "Rule on" : "Rule off";
        rb.setAttribute("aria-pressed", String(on));
        tell();
      },
      "chip",
      { "aria-pressed": "true" },
    );
  host.append(
    row(
      rb,
      slide(
        "Always the newest",
        1,
        24,
        0.5,
        6,
        (v) => {
          newest = v * 3600;
          tell();
        },
        (v) => v + " h",
      ),
      slide(
        "Around each error",
        1,
        120,
        1,
        30,
        (v) => {
          around = v * 60;
          tell();
        },
        (v) => hrs(v * 60),
      ),
      btn("Play the week", () => {
        now = 0;
      }),
    ),
    big,
  );
  now = WEEK;
  tell();
  return {
    first: () => {
      if (!calm.matches) now = 0;
    },
    go: () => {
      now = WEEK;
      tell();
    },
    tick: (dt) => {
      if (now >= WEEK) return false;
      now = Math.min(WEEK, now + (dt * WEEK) / 7);
      tell();
      return true;
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        H = h - 24,
        X = (t) => (t / WEEK) * w,
        wave = (x0, x1, col, al) => {
          g.globalAlpha = al;
          g.fillStyle = col;
          for (let x = Math.floor(x0 / 3) * 3; x < x1; x += 3) {
            if (x < x0) continue;
            const day = 0.5 + 0.5 * Math.sin(((x / w) * 7 - 0.3) * TAU),
              v = (0.14 + 0.5 * day) * (0.35 + 0.65 * hash(x));
            g.fillRect(x, H / 2 - (v * H) / 2, 2, v * H);
          }
          g.globalAlpha = 1;
        };
      const gone = X(now);
      if (on) {
        g.strokeStyle = C.line;
        g.lineWidth = 1;
        g.beginPath();
        for (let x = -H; x < gone; x += 9) {
          g.moveTo(Math.max(0, x), x < 0 ? H + x : H);
          g.lineTo(Math.min(gone, x + H), Math.max(0, H - (Math.min(gone, x + H) - x)));
        }
        g.stroke();
        wave(0, gone, C.mut, 0.16);
        for (const [a, b] of kept()) {
          g.fillStyle = C.off;
          g.fillRect(X(a), 0, Math.max(7, X(b) - X(a)), H);
          wave(X(a) - (X(b) - X(a) < 7 ? 3 : 0), Math.max(X(a) + 7, X(b)), C.l5, 1);
        }
      } else wave(0, gone, C.l5, 1);
      for (const t of ERR)
        if (t < now) {
          g.fillStyle = C.red;
          g.fillRect(X(t) - 1, 0, 2.5, H * 0.16);
        }
      g.fillStyle = C.ink;
      g.fillRect(gone - 2, 0, 2, H);
      g.font = fontOf(C, 12, 600, 1);
      g.textBaseline = "middle";
      ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].forEach((d, i) => {
        g.fillStyle = C.line;
        g.fillRect((i / 7) * w, 0, 1, h);
        g.fillStyle = C.mut;
        g.fillText(d, (i / 7) * w + 5, h - 10);
      });
    },
  };
};
