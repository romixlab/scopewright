// The same fault with a finger: the visitor's pointer as lanes.
W.press = (host, p) => {
  const pad = el(
    "button",
    { type: "button", cls: "pad" },
    el("b", {}, "Start, then press here"),
    el("span", {}, "Your pointer becomes three lanes. All of it stays in this page."),
  );
  host.append(pad);
  const PERI = 0.407,
    LOOK = 0.0015,
    N = 6;
  let on = false,
    now = 0,
    hold = false,
    x = 0.5,
    y = 0.5,
    down = false,
    pr = [],
    tr = [],
    frozen = false,
    seen = 0,
    xy = false;
  const say = el("p", { cls: "said", role: "status" });
  const looks = (a, b) => (Math.ceil(a / PERI) * PERI < b ? Math.ceil(a / PERI) * PERI : null),
    judge = (q) =>
      q.end != null && q.seen === undefined && ((q.seen = looks(q.t, q.end) != null || hold), q.seen && seen++, tell()),
    tell = () => {
      const n = pr.total ?? 0;
      say.textContent = n
        ? `You pressed ${n} time${n === 1 ? "" : "s"}. The slow clock saw ${seen}. ` +
          `Your last press took ${Math.round((pr.last ?? 0) * 1000)} ms.`
        : "The slow clock looks every 407 ms, ten million times slower than the one in the speaker. Press quickly.";
    };
  const press = (d) => {
    if (!on || d === down) return;
    down = d;
    if (d) {
      pr.push({ t: now });
      pr.total = (pr.total ?? 0) + 1;
    } else {
      const q = pr[pr.length - 1];
      if (q) {
        q.end = now;
        pr.last = now - q.t;
        judge(q);
      }
    }
  };
  pad.addEventListener("click", () => {
    if (on) return;
    on = true;
    pad.classList.add("on");
    pad.firstChild.textContent = "Press quickly, and move";
    tell();
  });
  pad.addEventListener("pointerdown", (e) => {
    if (on && !frozen) press(true);
  });
  for (const n of ["pointerup", "pointercancel", "pointerleave"]) pad.addEventListener(n, () => press(false));
  pad.addEventListener("keydown", (e) => {
    if (on && (e.key === " " || e.key === "Enter")) {
      e.preventDefault();
      if (!e.repeat) press(true);
    }
  });
  pad.addEventListener("keyup", (e) => {
    if (e.key === " " || e.key === "Enter") press(false);
  });
  pad.addEventListener("pointermove", (e) => {
    const r = pad.getBoundingClientRect();
    x = clamp((e.clientX - r.left) / r.width);
    y = clamp((e.clientY - r.top) / r.height);
  });
  const path = (g, a, k) => {
    if (!tr.length) return;
    g.beginPath();
    for (const s of tr) {
      const X = a.X(s[0]);
      if (X > a.x0 - 20 && X < a.x1 + 20) g.lineTo(X, a.y + s[k] * a.h);
    }
    g.strokeStyle = a.c;
    g.lineWidth = 2;
    g.lineJoin = "round";
    g.stroke();
  };
  const tl = timeline(host, p, {
    label: "Your pointer as lanes: across, down, pressed, and what a slow clock sees of it",
    t: -N / 2,
    w: N,
    min: 0.05,
    max: 60,
    lo: -1e6,
    hi: 1e6,
    plain: true,
    lanes: [
      { name: "Across", c: "l1", sub: "your pointer", draw: (g, a) => path(g, a, 1) },
      { name: "Down", c: "l5", sub: "your pointer", draw: (g, a) => path(g, a, 2) },
      {
        name: "Pressed",
        c: "l2",
        sub: "your button",
        draw(g, a) {
          const Y = (v) => a.y + (v ? 0 : a.h);
          g.beginPath();
          g.moveTo(a.x0, Y(0));
          for (const q of pr)
            for (const [t, v] of [
              [q.t, 1],
              [q.end ?? now, 0],
            ]) {
              const X = clamp(a.X(t), a.x0 - 5, a.x1 + 5);
              g.lineTo(X, Y(1 - v));
              g.lineTo(X, Y(v));
            }
          g.lineTo(Math.min(a.x1, a.X(now)), Y(down ? 1 : 0));
          g.strokeStyle = a.c;
          g.lineWidth = 2.5;
          g.stroke();
        },
      },
      {
        name: "Slow clock",
        c: "l3",
        sub: "looks every 407 ms",
        draw(g, a) {
          for (let k = Math.ceil(a.T(a.x0) / PERI); k * PERI <= Math.min(now, a.T(a.x1)); k++) {
            const t = k * PERI,
              X = a.X(t),
              q =
                pr.find((q) => q.t <= t && (q.end ?? now) > t) || (hold && pr.find((q) => q.t <= t && q.t > t - PERI));
            g.fillStyle = q ? a.C.l4 : a.c;
            g.globalAlpha = q ? 1 : 0.55;
            g.fillRect(X - 1, a.y, 2, a.h);
            g.beginPath();
            g.arc(X, a.y + a.h / 2, q ? 8 : 4, 0, 7);
            g.fill();
            g.globalAlpha = 1;
            if (q && a.k > 70) {
              g.fillStyle = a.C.ink;
              g.font = fontOf(a.C, 12, 650);
              g.fillText("seen", X + 12, a.y + a.h / 2);
            }
          }
        },
      },
    ],
    over(g, a) {
      if (!xy || !tr.length) return;
      const s = Math.min(a.ch - a.rh - 12, 190),
        x0 = a.cw - s - 8,
        y0 = a.rh + 6;
      g.fillStyle = a.C.bg;
      g.fillRect(x0, y0, s, s);
      g.strokeStyle = a.C.ink;
      g.lineWidth = 1.5;
      g.strokeRect(x0, y0, s, s);
      g.beginPath();
      for (const q of tr) if (q[0] > now - N) g.lineTo(x0 + 6 + q[1] * (s - 12), y0 + 6 + q[2] * (s - 12));
      g.strokeStyle = a.C.l1;
      g.lineWidth = 2;
      g.stroke();
    },
  });
  const fz = btn("Stop and look", () => {
      if (!on) return;
      frozen = !frozen;
      press(false);
      fz.textContent = frozen ? "Go on" : "Stop and look";
      if (frozen) {
        say.textContent = "Now drag and zoom your own movement, as any other recording.";
      } else {
        tl.v.w = N;
        tell();
      }
    }),
    hd = btn(
      "Hold each press until it was seen",
      () => {
        hold = !hold;
        hd.setAttribute("aria-pressed", String(hold));
        pr = Object.assign([], { total: 0 });
        seen = 0;
        tell();
      },
      "chip",
      { "aria-pressed": "false" },
    ),
    xb = btn(
      "As XY",
      () => {
        xy = !xy;
        xb.setAttribute("aria-pressed", String(xy));
        p.dirty = true;
      },
      "chip",
      { "aria-pressed": "false" },
    );
  host.append(row(fz, hd, xb, el("span", { cls: "grow" }), zoomer(tl)), say);
  tell();
  return {
    go: () => {
      on = true;
      now = 6;
      for (let i = 0; i < 400; i++)
        tr.push([i * 0.015, 0.5 + 0.4 * Math.sin(i * 0.035), 0.5 + 0.35 * Math.sin(i * 0.052 + 1)]);
      for (const [t, e] of [
        [0.5, 0.58],
        [1.3, 1.37],
        [2.0, 2.11],
        [3.1, 3.18],
        [4.25, 4.33],
        [5.2, 5.28],
      ]) {
        const q = { t, end: e };
        pr.push(q);
        pr.total = (pr.total ?? 0) + 1;
        pr.last = e - t;
        judge(q);
      }
      frozen = true;
      tl.v.t = 3;
    },
    tick: (dt) => {
      const r = tl.tick(dt);
      if (!on || frozen) return r;
      now += dt;
      tr.push([now, x, y]);
      if (tr.length > 4000) tr.splice(0, 1000);
      while (pr.length > 200) pr.shift();
      tl.v.t = now - tl.v.w * 0.46;
      return true;
    },
    draw: tl.draw,
  };
};
