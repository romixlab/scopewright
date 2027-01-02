// The live parts of a page. One loop draws a part only while it is on the screen and something in it changed. A part
// NAME is the function W.NAME(host, part); a page asks for it with data-w="NAME".
const W = {},
  parts = [],
  KEYS = ["bg", "ink", "mut", "line", "off", "red", "l1", "l2", "l3", "l4", "l5"];

const btn = (text, f, cls = "b", at = {}) => el("button", { type: "button", cls, on: { click: f }, ...at }, text);
const row = (...k) => el("div", { cls: "bar" }, ...k);
const chips = (label, list, pick, at = 0) => {
  const r = el("div", { cls: "chips", role: "group", "aria-label": label });
  list.forEach((t, i) =>
    r.append(
      btn(
        t,
        () => {
          set(i);
          pick(i);
        },
        "chip",
        { "aria-pressed": String(i === at) },
      ),
    ),
  );
  const set = (i) => [...r.children].forEach((b, j) => b.setAttribute("aria-pressed", String(i === j)));
  r.set = set;
  return r;
};
const slide = (label, min, max, step, val, f, say) => {
  const o = el("output", {}),
    i = el("input", { type: "range", min: String(min), max: String(max), step: String(step) });
  i.value = val;
  const go = () => {
    o.textContent = say(+i.value);
    i.setAttribute("aria-valuetext", o.textContent);
  };
  i.addEventListener("input", () => {
    go();
    f(+i.value);
  });
  go();
  const l = el("label", { cls: "slide" }, el("span", {}, label), i, o);
  l.input = i;
  l.put = (v) => {
    i.value = v;
    go();
  };
  return l;
};

function fit(c, max = 2) {
  const r = c.getBoundingClientRect(),
    d = Math.min(devicePixelRatio || 1, max),
    w = Math.max(1, Math.round(r.width * d)),
    h = Math.max(1, Math.round(r.height * d));
  if (c.width !== w || c.height !== h) {
    c.width = w;
    c.height = h;
  }
  return { w: r.width, h: r.height, d };
}

function part(host, make) {
  const p = { host, on: false, dirty: true, t: 0, C: {}, seen: 0 };
  p.colors = () => {
    const s = getComputedStyle(host);
    for (const k of KEYS) p.C[k] = s.getPropertyValue("--" + k).trim();
    p.C.ui = s.fontFamily;
    p.C.num = s.getPropertyValue("--num").trim() || p.C.ui;
    p.dirty = true;
  };
  p.colors();
  themed.push(p.colors);
  p.touch = () => {
    p.dirty = true;
  };
  Object.assign(p, make(p));
  parts.push(p);
  return p;
}
function canvas(host, label, at = {}) {
  const c = el("canvas", { role: "img", "aria-label": label, ...at });
  host.append(c);
  return c;
}
const pen = (c, max = 2) => {
  const { w, h, d } = fit(c, max),
    g = c.getContext("2d");
  g.setTransform(d, 0, 0, d, 0, 0);
  g.clearRect(0, 0, w, h);
  return { g, w, h };
};
const fontOf = (C, px, w = 500, num) => `${w} ${px}px ${num ? C.num : C.ui}`;
let lastMs = 0;
function loop(ms) {
  requestAnimationFrame(loop);
  const dt = Math.min(0.05, (ms - lastMs) / 1000);
  lastMs = ms;
  if (document.hidden) return;
  for (const p of parts) {
    if (!p.on) continue;
    if (p.tick?.(dt, ms) === true) p.dirty = true;
    if (p.dirty) {
      p.dirty = false;
      p.draw?.(ms);
    }
  }
}
function startParts() {
  const make = (h) => {
    if (h.live) return;
    try {
      h.live = part(h, (p) => W[h.dataset.w](h, p));
    } catch (x) {
      console.error(h.dataset.w, x);
      h.live = {};
    }
  };
  // the rest is built one by one in idle moments, or at once for the Tab key, so that nothing moves under a reader
  const rest = $$("[data-w]"),
    idle = window.requestIdleCallback ?? ((f) => setTimeout(f, 60)),
    next = () => {
      while (rest.length && rest[0].live) rest.shift();
      if (rest.length) {
        make(rest.shift());
        idle(next);
      }
    };
  setTimeout(() => idle(next), 300);
  addEventListener(
    "keydown",
    (e) => {
      if (e.key === "Tab") while (rest.length) make(rest.shift());
    },
    true,
  );
  const io = new IntersectionObserver(
    (es) => {
      for (const e of es) {
        const h = e.target;
        if (e.isIntersecting) make(h);
        if (h.live) {
          h.live.on = e.isIntersecting;
          if (e.isIntersecting) {
            h.live.dirty = true;
            h.live.seen++ || h.live.first?.();
          } else h.live.away?.();
        }
      }
    },
    { rootMargin: "120px" },
  );
  $$("[data-w]").forEach((h) => io.observe(h));
  new ResizeObserver(() => parts.forEach((p) => (p.dirty = true))).observe(document.body);
  requestAnimationFrame(loop);
}
