// The difference of two crystals, which fills the buffer.
const often = (per) => {
  if (per > 7200) return "few hours or less";
  if (per >= 60) return `${Math.floor(per / 60)} min ${Math.round(per % 60)} s`;
  return Math.round(per) + " s";
};
W.ppm = (host, p) => {
  let d = 4.1;
  const H1 = 3600 * 1.5,
    meets = (v) => {
      const per = v > 0.2 ? 1000 / v : 1e9;
      let n = 0;
      for (let k = 1; k <= CLICKS; k++) {
        const t = k * GAP,
          o = Math.abs(t / per - Math.round(t / per)) * per;
        if (Math.round(t / per) === k && o < 12) n++;
      }
      return n;
    };
  const tl = timeline(host, p, {
    label: "The buffer of the speaker, calculated for the chosen difference, above the clicks that were recorded",
    t: H1 / 2,
    w: H1,
    min: 600,
    max: NIGHT,
    lo: 0,
    hi: NIGHT,
    lanes: [
      {
        name: "Calculated",
        c: "l3",
        sub: "buffer, 4 to 5 ms",
        size: 1.6,
        draw(g, a) {
          const per = 1000 / Math.max(Math.abs(d), 0.02),
            Y = (v) => a.y + a.h - v * a.h;
          g.fillStyle = a.c;
          g.globalAlpha = 0.18;
          g.beginPath();
          const k0 = Math.floor(a.T(a.x0) / per),
            k1 = Math.ceil(a.T(a.x1) / per);
          const path = () => {
            for (let k = k0; k < k1; k++) {
              const xa = a.X(k * per),
                xb = a.X((k + 1) * per);
              g.lineTo(xa, Y(d > 0 ? 0 : 1));
              g.lineTo(xb, Y(d > 0 ? 1 : 0));
            }
          };
          g.moveTo(a.X(k0 * per), Y(0));
          path();
          g.lineTo(a.X(k1 * per), Y(0));
          g.fill();
          g.globalAlpha = 1;
          g.beginPath();
          path();
          g.strokeStyle = a.c;
          g.lineWidth = 2.2;
          g.stroke();
        },
      },
      {
        name: "Recorded",
        c: "red",
        sub: "clicks",
        draw(g, a) {
          g.fillStyle = a.c;
          for (let k = 1; k <= CLICKS; k++) {
            const x = a.X(k * GAP);
            if (x > a.x0 - 2 && x < a.x1 + 2) g.fillRect(x - 1.5, a.y, 3, a.h);
          }
        },
      },
    ],
    over(g, a) {
      const per = 1000 / Math.max(Math.abs(d), 0.02);
      g.fillStyle = a.C.ink;
      g.globalAlpha = 0.35;
      for (let k = 1; k * per < NIGHT && k < 900; k++) {
        const x = a.X(k * per);
        if (x > a.hw && x < a.cw) for (let y = a.rh; y < a.ch; y += 7) g.fillRect(x, y, 1, 3.5);
      }
      g.globalAlpha = 1;
    },
  });
  const big = el("p", { cls: "big", "aria-live": "polite" });
  const tell = () => {
    const n = meets(d),
      per = 1000 / Math.abs(d || 0.001);
    big.innerHTML = "";
    big.append(
      el("b", {}, d.toFixed(3) + " ppm"),
      ` loses one packet every ${often(per)}. `,
      el("b", { cls: n === CLICKS ? "hit" : "" }, n === CLICKS ? "All 66 clicks fit." : `${n} of 66 clicks fit.`),
    );
  };
  const sl = slide(
    "Sender faster by",
    -5,
    5,
    0.004,
    d,
    (v) => {
      d = Math.abs(v - PPM) < 0.008 ? PPM : v;
      if (d === PPM) sl.put(d);
      tell();
      p.dirty = true;
    },
    (v) => v.toFixed(3) + " ppm",
  );
  host.append(
    row(
      sl,
      btn("Solve it", () => {
        d = PPM;
        sl.put(d);
        tell();
        p.dirty = true;
      }),
    ),
    big,
  );
  tell();
  return {
    go: () => {
      d = PPM;
      sl.put(d);
      tell();
    },
    draw: tl.draw,
    tick: tl.tick,
  };
};
