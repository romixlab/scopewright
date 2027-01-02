// Words in words: each word is a picture of 7 rows, and one full bar of it holds the next. A place is kept relative to
// the nearest word, and in whole femtoseconds as a BigInt: seconds in a double end near 1 ps here.
(() => {
  const OWN = [
      "SCOPEWRIGHT",
      "REPEAT",
      "RESET",
      "FRAME",
      "PACKET",
      "BYTES",
      "BITS",
      "CLOCK",
      "EDGE",
      "PICO",
      "DRIFT",
      "FEMTO",
    ],
    FIRST = 28800,
    LAST = 37e-15;
  function bits(w) {
    const U = Math.max(1, w.length * 6 - 1),
      m = Array.from({ length: 7 }, () => new Uint8Array(U));
    for (const s of fontStrokes(w))
      for (let i = 1; i < s.length; i++) {
        const [a, b] = s[i - 1],
          [c, d] = s[i],
          q = Math.max(Math.abs(c - a), Math.abs(d - b), 1);
        for (let k = 0; k <= q; k++) m[6 - Math.round(mix(b, d, k / q))][Math.round(mix(a, c, k / q))] = 1;
      }
    return { m, U };
  }
  function build(words, last) {
    const rows = words.map((word, i) => {
      let { m, U } = bits(word),
        end = i === words.length - 1,
        full = (c) => m.every((r) => r[c]),
        cols = [...Array(U).keys()].filter(full);
      if (!end && !cols.length) {
        m = m.map((r) => {
          const q = new Uint8Array(U + 2);
          q.set(r);
          q[U + 1] = 1;
          return q;
        });
        U += 2;
        cols = [U - 1];
      }
      const hit = end ? -1 : cols.reduce((a, b) => (Math.abs(b - U / 2) < Math.abs(a - U / 2) ? b : a)),
        runs = m.map((r) => {
          const o = [];
          for (let c = 0; c < U; c++) {
            if (!r[c] || c === hit) continue;
            let e = c;
            while (e + 1 < U && r[e + 1] && e + 1 !== hit) e++;
            o.push([c, e + 1]);
            c = e;
          }
          return o;
        });
      return { word, hit, runs, n: U };
    });
    let mg = 4;
    if (last) {
      let a = 0.5,
        b = 12;
      for (let k = 0; k < 60; k++) {
        mg = (a + b) / 2;
        const p = rows.slice(0, -1).reduce((s, r) => s * (r.n + 2 * mg), 1);
        p < FIRST / last ? (a = mg) : (b = mg);
      }
    } // the empty edge is chosen so that the last word has one femtosecond in a column
    let w = FIRST,
      at = 0n;
    return rows.map((r, i) => {
      const g = i === rows.length - 1 && last ? 4 : mg,
        M = r.n + 2 * g,
        l = { ...r, g, M, w, at, a: (g + r.hit) / M };
      if (r.hit >= 0) {
        at += BigInt(Math.round(l.a * w * 1e15));
        w /= M;
      }
      return l;
    });
  }
  let LV = build(OWN, LAST),
    own = true;
  const C = {};
  themed.push(() => {
    for (const k of ["bg", "ink", "mut", "line", "off", "red", "l1", "l2", "l3", "l4", "l5"]) C[k] = css("--" + k);
    dirty = true;
  });
  const say = (s) => {
    const [m, u] =
        s >= 3600
          ? [1 / 3600, "h"]
          : s >= 90
            ? [1 / 60, "min"]
            : s >= 1
              ? [1, "s"]
              : s >= 1e-3
                ? [1e3, "ms"]
                : s >= 1e-6
                  ? [1e6, "µs"]
                  : s >= 1e-9
                    ? [1e9, "ns"]
                    : s >= 0.9995e-12
                      ? [1e12, "ps"]
                      : [1e15, "fs"],
      v = s * m;
    return (v >= 9.95 ? v.toFixed(0) : v.toFixed(1).replace(/\.0$/, "")) + " " + u;
  };
  // the view at a depth, in units of the word b: its width, and the middle of the view from the start of that word
  function viewAt(p, L) {
    const b = clamp(Math.floor(p), 0, Math.max(0, L.length - 2)),
      A = L[b];
    if (L.length < 2) return { b: 0, w: 1, c: 0.5 };
    const q = 1 / A.M,
      f = p - b,
      w = Math.exp(Math.log(q) * f),
      g = (1 - w) / (1 - q);
    return { b, w, c: mix(0.5, A.a + q / 2, g) };
  }
  const place = (L, b, i) => {
    let at = 0,
      w = 1;
    if (i >= b)
      for (let k = b; k < i; k++) {
        at += L[k].a * w;
        w /= L[k].M;
      }
    else
      for (let k = b - 1; k >= i; k--) {
        w *= L[k].M;
        at -= L[k].a * w;
      }
    return [at, w];
  };
  function paint(g, W, H, v, L, o = {}) {
    const k = W / v.w,
      t0 = v.c - v.w / 2,
      lh = H / 7,
      gap = Math.max(1.5, lh * 0.13),
      col = (i) => (i % 6 ? C["l" + (i % 6)] : C.ink);
    for (let r = 0; r < 7; r++) {
      g.fillStyle = C.line;
      g.fillRect(0, (r + 1) * lh - gap * 0.5, W, 1);
    }
    L.forEach((l, i) => {
      if (Math.abs(i - v.b) > 2 && !o.flat) return;
      const [at, w] = place(L, v.b, i),
        cpx = (w / l.M) * k,
        x0 = (at - t0) * k + l.g * cpx;
      if (x0 > W || x0 + l.n * cpx < 0) return;
      const show = i ? smooth(0.7, 2.2, cpx) : 1;
      if (show <= 0) return;
      const last = i === L.length - 1;
      l.runs.forEach((rs, r) => {
        const y = r * lh + gap * 0.5,
          h = lh - gap * 1.6;
        g.globalAlpha = show;
        g.fillStyle = col(i);
        for (const [a, b] of rs) {
          const xa = Math.max(-2, x0 + a * cpx),
            xb = Math.min(W + 2, x0 + b * cpx);
          if (xb < 0 || xa > W) continue;
          g.fillRect(xa, y, Math.max(xb - xa, 0.8), h);
          if (last && cpx > 9 && !o.flat) {
            g.fillStyle = C.bg;
            for (let c = a + 1; c < b; c++) g.fillRect(x0 + c * cpx - 0.75, y, 1.5, h);
            g.fillStyle = col(i);
          }
        }
      });
      if (!last) {
        const inner = cpx / L[i + 1].M,
          solid = 1 - smooth(0.7, 2.2, inner),
          xa = x0 + l.hit * cpx;
        if (solid > 0) {
          g.globalAlpha = show * solid;
          g.fillStyle = col(i);
          for (let r = 0; r < 7; r++)
            g.fillRect(
              Math.max(-2, xa),
              r * lh + gap * 0.5,
              Math.max(0.8, Math.min(W + 2, xa + cpx) - Math.max(-2, xa)),
              lh - gap * 1.6,
            );
        }
        const veil = (1 - solid) * (1 - smooth(0.25, 0.7, cpx / W)) * 0.16;
        if (veil > 0.002) {
          g.globalAlpha = veil;
          g.fillStyle = col(i);
          g.fillRect(xa, 0, cpx, H);
        }
      }
      g.globalAlpha = 1;
    });
  }
  // The stage.
  const cv = $("#cv"),
    rule = $("#rule"),
    secs = $$(".lv"),
    cards = $$(".card");
  let dirty = true,
    cur = 0,
    hover = null,
    P = 0;
  const used = () => secs.slice(0, Math.max(2, LV.length));
  function depth() {
    const y = scrollY,
      s = used();
    let p = 0;
    for (let i = 0; i < s.length - 1; i++) {
      const a = s[i].offsetTop,
        b = s[i + 1].offsetTop;
      if (y >= a) p = i + smooth(0.1, 0.8, (y - a) / (b - a));
    }
    return Math.min(p, LV.length - 1);
  }
  const stamp = (fs, px) => {
    const s = fs / 10n ** 15n,
      r = String(fs % 10n ** 15n).padStart(15, "0"),
      n = clamp(Math.ceil(-Math.log10(px) / 3) * 3, 0, 15),
      h = (23n + s / 3600n) % 24n,
      z = (x) => String(x).padStart(2, "0");
    return (
      `${z(h)}:${z((s / 60n) % 60n)}:${z(s % 60n)}` + (n ? "." + r.slice(0, n).replace(/(\d{3})(?=\d)/g, "$1 ") : "")
    );
  };
  function draw() {
    const { w: W, h: HH, d } = fit(cv),
      g = cv.getContext("2d"),
      R = 30,
      H = HH - R;
    g.setTransform(d, 0, 0, d, 0, 0);
    g.clearRect(0, 0, W, HH);
    const v = viewAt(P, LV);
    paint(g, W, H, v, LV);
    const B = LV[v.b],
      sec = v.w * B.w,
      k = W / sec,
      raw = sec / (W / 110),
      m = 10 ** Math.floor(Math.log10(raw) + 1e-9),
      st =
        raw >= 20
          ? ([30, 60, 120, 300, 600, 900, 1800, 3600, 7200].find((s) => s >= raw) ?? 10800)
          : [1, 2, 5, 10].map((x) => x * m).find((s) => s >= raw * 0.999);
    g.font = '600 12.5px "Plex Sans",sans-serif';
    g.textBaseline = "middle";
    const T = (s) =>
      s === 0
        ? "0"
        : s >= 3600
          ? +(s / 3600).toFixed(1) + " h"
          : s >= 60
            ? +(s / 60).toFixed(1) + " min"
            : s >= 0.999
              ? +s.toFixed(1) + " s"
              : s >= 0.99e-3
                ? +(s * 1e3).toPrecision(3) + " ms"
                : s >= 0.99e-6
                  ? +(s * 1e6).toPrecision(3) + " µs"
                  : s >= 0.99e-9
                    ? +(s * 1e9).toPrecision(3) + " ns"
                    : s >= 0.99e-12
                      ? +(s * 1e12).toPrecision(3) + " ps"
                      : +(s * 1e15).toPrecision(3) + " fs";
    for (let i = 0; i * st < sec; i++) {
      const x = i * st * k;
      g.fillStyle = C.ink;
      g.fillRect(x, H + 2, 1.5, R - 4);
      g.fillStyle = C.mut;
      if (x < W - 58) g.fillText(T(i * st), x + 7, H + R / 2 + 2);
      for (let j = 1; j < 5; j++) {
        g.fillStyle = C.line;
        g.fillRect(x + (j * st * k) / 5, H + 2, 1, 8);
      }
    }
    if (hover != null) {
      const fs = B.at + BigInt(Math.round((v.c - v.w / 2 + (hover / W) * v.w) * B.w * 1e15)),
        s = stamp(fs < 0n ? 0n : fs, sec / W);
      g.fillStyle = C.red;
      g.fillRect(hover - 1, 0, 2, HH);
      g.font = '600 13px "Plex Sans",sans-serif';
      const tw = g.measureText(s).width + 16,
        hx = hover + tw > W ? hover - tw : hover;
      g.fillRect(hx, H + 2, tw, R - 4);
      g.fillStyle = C.bg;
      g.fillText(s, hx + 8, H + R / 2 + 1);
    }
    {
      const { w, h, d } = fit(rule),
        g = rule.getContext("2d"),
        hi = Math.log10(FIRST),
        X = (s) => ((hi - Math.log10(s)) / (hi + 15)) * w;
      g.setTransform(d, 0, 0, d, 0, 0);
      g.fillStyle = C.ink;
      g.fillRect(0, 0, w, h);
      g.font = '600 12.5px "Plex Sans",sans-serif';
      g.textBaseline = "middle";
      for (const [s, n] of [
        [3600, "hour"],
        [60, "min"],
        [1, "1 s"],
        [1e-3, "1 ms"],
        [1e-6, "1 µs"],
        [1e-9, "1 ns"],
        [1e-12, "1 ps"],
        [1e-15, "1 fs"],
      ]) {
        const x = X(s),
          t = g.measureText(n).width;
        if (w < 600 && n === "min") continue;
        g.fillStyle = C.bg;
        g.globalAlpha = 0.75;
        g.fillText(n, clamp(x - t / 2, 6, w - t - 6), h / 2 + 1);
        g.globalAlpha = 1;
      }
      const a = X(sec),
        b = X(Math.max((sec / W) * 8, 1e-15));
      g.fillStyle = C.red;
      g.globalAlpha = 0.45;
      g.fillRect(a, 0, b - a, h);
      g.globalAlpha = 1;
      g.fillRect(a - 1.5, 0, 3, h);
    }
    const e = cards[cur].querySelector("[data-v]");
    if (e) {
      const s = say(sec);
      if (e.textContent !== s) e.textContent = s;
    }
  }
  cv.addEventListener("pointermove", (e) => {
    if (e.pointerType === "mouse") {
      hover = e.clientX;
      dirty = true;
    }
  });
  cv.addEventListener("pointerleave", () => {
    hover = null;
    dirty = true;
  });
  let fly = 0;
  const flyTo = (y, ms) => {
    cancelAnimationFrame(fly);
    if (calm.matches) {
      scrollTo(0, y);
      return;
    }
    const a = scrollY,
      t0 = performance.now(),
      f = (t) => {
        const q = clamp((t - t0) / ms);
        scrollTo(0, mix(a, y, q < 0.5 ? 2 * q * q : 1 - 2 * (1 - q) ** 2));
        if (q < 1) fly = requestAnimationFrame(f);
      };
    fly = requestAnimationFrame(f);
  };
  for (const n of ["wheel", "touchstart", "keydown"])
    addEventListener(n, () => cancelAnimationFrame(fly), { passive: true });
  const step = (d) => {
    const i = clamp(Math.round(P) + d, 0, used().length - 1);
    flyTo(secs[i].offsetTop + (i ? innerHeight * 0.03 : 0), 1000);
  };
  $("#in").addEventListener("click", () => step(1));
  $("#out").addEventListener("click", () => step(-1));
  $("#back").addEventListener("click", () => flyTo(0, 7000));
  $("#dive").addEventListener("click", () => flyTo(secs.at(-1).offsetTop + innerHeight * 0.03, 14000));
  cards.forEach((c, i) =>
    c.addEventListener("focusin", () => {
      if (i !== cur) {
        cancelAnimationFrame(fly);
        scrollTo(0, secs[i].offsetTop + 2);
      }
    }),
  );
  // The words of the visitor.
  const clean = (s) =>
    s
      .toUpperCase()
      .slice(0, 90)
      .split(/\s+/)
      .map((w) =>
        [...w]
          .filter((c) => FONT[c])
          .join("")
          .slice(0, 14),
      )
      .filter(Boolean)
      .slice(0, 10);
  function setWords(ws, theirs) {
    own = false;
    LV = build(ws);
    secs.forEach((s, i) => {
      s.hidden = i >= Math.max(2, LV.length);
      s.classList.toggle("end", i === used().length - 1);
    });
    cards.forEach((c, i) => {
      if (i >= LV.length) return;
      const end = i === LV.length - 1,
        row = (a) =>
          el("div", { cls: "bar" }, ...a.map(([h, t, p]) => el("a", { href: h, cls: "b" + (p ? " pri" : "") }, t)));
      c.replaceChildren(
        ...(i
          ? [
              el("h2", { "data-v": "", cls: "ink" + (i % 6) }),
              el(
                "div",
                {},
                el("h3", {}, `Word ${i + 1} of ${LV.length}`),
                el("p", {}, end ? "That was all of it." : "There is another word in one of the bars."),
                ...(end
                  ? [
                      row([
                        ["#hide", "Write an answer", 1],
                        ["#get", "What is Scopewright?"],
                      ]),
                    ]
                  : []),
              ),
            ]
          : [
              el("h1", {}, theirs ? "Somebody hid a message here" : "Your message"),
              el(
                "div",
                {},
                el(
                  "p",
                  {},
                  LV.length > 1
                    ? `It has ${LV.length} words, one inside the other. Scroll to zoom in.`
                    : "It has one word.",
                ),
                el(
                  "p",
                  {},
                  "The page belongs to Scopewright, a free protocol analyzer and test bench for Linux and Windows.",
                ),
                row([["#get", "Get it"]]),
              ),
            ]),
      );
    });
    dirty = true;
  }
  const msg = $("#msg"),
    pre = $("#pre");
  function preview() {
    const L = build(clean(msg.value || msg.placeholder)),
      { w, h, d } = fit(pre),
      g = pre.getContext("2d");
    g.setTransform(d, 0, 0, d, 0, 0);
    g.clearRect(0, 0, w, h);
    const n = L.length;
    if (!n) return;
    const gx = clamp(w * 0.035, 12, 44),
      tot = L.reduce((a, l) => a + l.n, 0),
      u = Math.min((w - gx * (n - 1)) / tot, h / 7);
    let x = 0;
    const H = Math.min(h, u * 9);
    L.forEach((l, i) => {
      g.save();
      g.translate(x, (h - H) / 2);
      g.beginPath();
      g.rect(0, 0, l.n * u, H);
      g.clip();
      paint(
        g,
        l.n * u,
        H,
        { b: i, w: l.n / l.M, c: (l.g + l.n / 2) / l.M },
        L.slice(0, i + 1).map((a, j) => (j < i ? { ...a, runs: a.runs.map(() => []) } : a)),
        { flat: 1 },
      );
      g.restore();
      if (l.hit >= 0) {
        g.fillStyle = C[i % 6 ? "l" + (i % 6) : "ink"];
        for (let r = 0; r < 7; r++) g.fillRect(x + l.hit * u, (h - H) / 2 + ((r + 0.07) * H) / 7, u, (H / 7) * 0.8);
        g.fillStyle = C.red;
        g.fillRect(x + l.hit * u, (h + H) / 2 - 1, Math.max(3, u), 3);
      }
      x += l.n * u + gx;
    });
  }
  msg.addEventListener("input", preview);
  const need = () => {
    const ws = clean(msg.value);
    if (!ws.length) {
      $("#said").textContent = "Write a word first.";
      msg.focus();
      return null;
    }
    return ws;
  };
  $("#link").addEventListener("click", async () => {
    const ws = need();
    if (!ws) return;
    const u = new URL(location.href);
    u.hash = "m=" + encodeURIComponent(ws.join(" ").toLowerCase());
    history.replaceState(null, "", u);
    try {
      await navigator.clipboard.writeText(u.href);
      $("#said").textContent = "Link copied. Paste it to somebody.";
    } catch {
      $("#said").textContent = "The link is in the address bar.";
    }
  });
  $("#see").addEventListener("click", () => {
    const ws = need();
    if (!ws) return;
    setWords(ws);
    scrollTo(0, 0);
  });
  const fromHash = () => {
    const m = new URLSearchParams(location.hash.slice(1)).get("m"),
      ws = m && clean(m);
    if (ws?.length) {
      setWords(ws, true);
      scrollTo(0, 0);
    }
  };
  fromHash();
  addEventListener("hashchange", fromHash);
  themed.push(preview);
  addEventListener(
    "scroll",
    () => {
      dirty = true;
      root.classList.toggle("past", $("#rest").getBoundingClientRect().top < innerHeight * 0.55);
    },
    { passive: true },
  );
  addEventListener("resize", () => {
    dirty = true;
    preview();
  });
  retheme();
  requestAnimationFrame(function f() {
    requestAnimationFrame(f);
    if (!dirty || document.hidden) return;
    dirty = false;
    if (root.classList.contains("past") && $("#rest").getBoundingClientRect().top < 0) return;
    P = depth();
    const c = Math.min(used().length - 1, Math.round(P));
    cur = c;
    cards.forEach((e, i) => e.classList.toggle("on", i === c));
    $("#in").disabled = P > LV.length - 1.02;
    $("#out").disabled = P < 0.02;
    draw();
  });
  window.zoomLevels = () => LV.map((l) => [l.word, say(l.w), l.w]);
})();
