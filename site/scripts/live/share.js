// Two people in one recording.
W.share = (host, p) => {
  const mk = (title, lab) => {
    const c = el("canvas", { role: "img", "aria-label": lab }),
      foot = el("div", { cls: "pf" }),
      b = el("figure", { cls: "pc" }, el("figcaption", {}, title), c, foot);
    host.querySelector(".pcs").append(b);
    return { c, foot };
  };
  host.append(el("div", { cls: "pcs" }));
  const A = mk("Your PC", "Your view of the recording"),
    B = mk("Mara’s PC", "Mara’s view of the same recording");
  let inn = 0,
    t = 0,
    me = null,
    follow = false,
    va = { t: 21 * GAP, w: 1300 },
    vb = { t: 21 * GAP, w: 1300 },
    sel = null;
  const ask = () => {
      A.foot.replaceChildren(
        el("span", {}, "Somebody who says to be “Mara” wants to look."),
        btn(
          "Let in",
          () => {
            inn = 1;
            feet();
          },
          "b pri",
        ),
        btn("Refuse", () => {
          inn = -1;
          feet();
        }),
      );
      B.foot.replaceChildren(el("span", { cls: "mutt" }, "Waiting for the owner’s yes"));
    },
    feet = () => {
      p.dirty = true;
      if (inn < 0) {
        A.foot.replaceChildren(
          el("span", {}, "Refused. The link still works for others."),
          btn("Ask again", () => {
            inn = 0;
            ask();
            p.dirty = true;
          }),
        );
        B.foot.replaceChildren(el("span", {}, "The owner said no."));
        return;
      }
      const f = btn(
        follow ? "Stop following" : "Follow Mara",
        () => {
          follow = !follow;
          if (!follow) va = { t: 21 * GAP, w: 1300 };
          feet();
        },
        "b",
        { "aria-pressed": String(follow) },
      );
      A.foot.replaceChildren(
        el("span", {}, "Mara is looking."),
        f,
        btn("End the link", () => {
          inn = 0;
          follow = false;
          ended();
        }),
      );
      B.foot.replaceChildren(el("span", { cls: "mutt" }, "Read only. The data comes from your PC."));
    },
    ended = () => {
      A.foot.replaceChildren(
        el("span", {}, "The link has ended."),
        btn("Make a new one", () => {
          ask();
          p.dirty = true;
        }),
      );
      B.foot.replaceChildren(el("span", {}, "The recording is gone from this screen."));
      p.dirty = true;
    };
  ask();
  A.c.addEventListener("pointermove", (e) => {
    const r = A.c.getBoundingClientRect();
    me = { x: (e.clientX - r.left) / r.width, y: (e.clientY - r.top) / r.height };
    p.dirty = true;
  });
  A.c.addEventListener("pointerleave", () => {
    me = null;
    p.dirty = true;
  });
  const view = (c, v, who) => {
      const { g, w, h } = pen(c),
        C = p.C;
      if (who === "b" && inn < 1) {
        g.fillStyle = C.off;
        g.fillRect(0, 0, w, h);
        g.fillStyle = C.mut;
        g.font = fontOf(C, 14, 600);
        g.textAlign = "center";
        g.fillText("no recording", w / 2, h / 2);
        g.textAlign = "left";
        return;
      }
      const X = (q) => ((q - v.t) / v.w) * w + w / 2,
        T = (x) => v.t + ((x - w / 2) / w) * v.w,
        lh = h / 3,
        band = (y, c, s, lo, up) => {
          g.fillStyle = c;
          for (let x = 0; x < w; x += 3) {
            const a = lo + up * hash(Math.round((T(x) / v.w) * 200) + s);
            g.fillRect(x, y + lh - a * lh + 4, 2, a * lh - 8);
          }
        };
      band(0, C.l4, 3, 0.35, 0.45);
      band(lh, C.l5, 7, 0.6, 0.15);
      g.fillStyle = C.red;
      for (let k = Math.ceil(T(0) / GAP); k * GAP < T(w); k++) g.fillRect(X(k * GAP) - 1, lh + 4, 2.5, lh - 8);
      g.beginPath();
      for (let k = Math.floor(T(0) / GAP); k * GAP < T(w); k++) {
        g.lineTo(X(k * GAP), h - 6);
        g.lineTo(X((k + 1) * GAP), lh * 2 + 8);
      }
      g.strokeStyle = C.l3;
      g.lineWidth = 2;
      g.stroke();
      g.fillStyle = C.line;
      g.fillRect(0, lh, w, 1);
      g.fillRect(0, 2 * lh, w, 1);
      return { g, w, h, X, T, C };
    },
    flag = (a, x, y, s, col) => {
      const { g, w, C } = a;
      g.fillStyle = col;
      g.fillRect(x - 1, 0, 2, a.h);
      g.beginPath();
      g.moveTo(x, y);
      g.lineTo(x + 5, y + 15);
      g.lineTo(x + 13, y + 10);
      g.fill();
      g.font = fontOf(C, 13, 700);
      const tw = g.measureText(s).width + 12,
        q = x + tw + 14 > w ? x - tw : x + 12;
      g.fillRect(q, y + 12, tw, 21);
      g.fillStyle = C.bg;
      g.textBaseline = "middle";
      g.fillText(s, q + 6, y + 23);
    };
  const mara = () => ({
    t: 21 * GAP + 420 * Math.sin(t * 0.37) + 120 * Math.sin(t * 0.9),
    y: 0.45 + 0.28 * Math.sin(t * 0.53),
  });
  return {
    go: () => {
      inn = 1;
      t = 2.2;
      me = { x: 0.3, y: 0.3 };
      feet();
    },
    tick: (dt) => {
      if (inn < 1) return false;
      if (!calm.matches || !t) t += dt;
      const m = mara(),
        z = 1300 * Math.exp(-1.5 * smooth(-0.2, 0.8, Math.sin(t * 0.31)));
      vb.w = z;
      vb.t = mix(21 * GAP, m.t, 1 - (z / 1300) * 0.8);
      if (follow) {
        va.w = mix(va.w, vb.w, 0.12);
        va.t = mix(va.t, vb.t, 0.12);
      }
      return !calm.matches;
    },
    draw() {
      const a = view(A.c, va, "a"),
        b = view(B.c, vb, "b");
      if (inn < 1) return;
      const m = mara();
      flag(a, a.X(m.t), m.y * a.h, "Mara", a.C.l3);
      if (b) {
        flag(b, b.X(m.t), m.y * b.h, "me", b.C.l3);
        if (me) flag(b, clamp(b.X(a.T(me.x * a.w)), 0, b.w), me.y * b.h, "you", b.C.l4);
      }
    },
  };
};
