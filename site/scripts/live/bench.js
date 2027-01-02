// Two hundred cold starts.
W.bench = (host, p) => {
  const N = 200,
    order = (() => {
      const r = rng(14),
        a = [...Array(N).keys()];
      for (let i = N - 1; i > 0; i--) {
        const j = Math.floor(r() * (i + 1));
        [a[i], a[j]] = [a[j], a[i]];
      }
      return a.map((i) => (i + 0.5) / N);
    })(),
    dots = el("div", { cls: "starts", role: "img", "aria-label": "One dot for each cold start" });
  for (let i = 0; i < N; i++) dots.append(el("i", {}));
  let n = 1,
    k = N,
    armed = false,
    good = 0,
    runs = [];
  const ok = (i) => order[i] < (n * 8e-9) / TICK;
  const big = el("p", { cls: "big", role: "status" }),
    code = el("pre", { cls: "code" }),
    c = canvas(host, "Current of the supply during each start", { cls: "cur" }),
    log = el("ul", { cls: "runs" });
  const script = () => {
      code.textContent = [
        'safe(#{ "pw0.plug.vbus_mode": "ForceOff" });',
        "",
        `let hold = ${n}; // periods of 8 ns`,
        "let good = 0;",
        "for start in 1..=200 {",
        "    speaker.config.hold = hold;",
        '    pw0.plug.vbus_cycle(q("2 s"), true, "On");',
        '    sleep(q("1 s"));',
        "    if speaker.trim_in_use == speaker.trim_wanted {",
        "        good += 1;",
        "    }",
        "    progress(start, 200);",
        "}",
        `print(\`\${good} of 200\`);`,
      ].join("\n");
    },
    paint = () => {
      [...dots.children].forEach((d, i) => (d.className = i < k ? (ok(i) ? "ok" : "no") : ""));
    },
    tell = () => {
      big.replaceChildren(
        ...(k < N
          ? [`Start ${k + 1} of 200, `, el("b", {}, good + " good")]
          : runs.length
            ? [
                el("b", { cls: good === N ? "hit" : "" }, `${good} of 200`),
                good === N
                  ? " starts took the value over. That is the fix."
                  : good > 190
                    ? ` starts are good, and ${N - good} are not. 40 ns is 0.69 ns too short.`
                    : " starts took the value over.",
              ]
            : ["No run yet."]),
      );
    };
  const sl = slide(
      "Hold the request for",
      1,
      6,
      1,
      1,
      (v) => {
        n = v;
        script();
      },
      (v) => v * 8 + " ns",
    ),
    arm = btn(
      "Arm",
      () => {
        armed = !armed;
        state();
      },
      "b",
      { "aria-pressed": "false" },
    ),
    go = btn(
      "Run 200 cold starts",
      () => {
        if (k < N) {
          k = N;
          armed = false;
          runs.push([n, good, 1]);
          note();
          state();
          big.textContent = "Stopped. The app set the supply to its safe value: off.";
          return;
        }
        k = 0;
        good = 0;
        paint();
        state();
        tell();
      },
      "b pri",
    ),
    why = el("span", { cls: "mutt" });
  const state = () => {
      arm.textContent = armed ? "Armed" : "Arm";
      arm.setAttribute("aria-pressed", String(armed));
      go.disabled = !armed && k >= N;
      go.textContent = k < N ? "Stop" : "Run 200 cold starts";
      sl.input.disabled = k < N;
      arm.disabled = k < N;
      why.textContent =
        k < N
          ? "The supply is under the control of the script."
          : armed
            ? "The script may switch the supply now."
            : "Off until you arm it: the script switches the supply 200 times.";
      p.dirty = true;
    },
    note = () => {
      const [h, g, cut] = runs.at(-1);
      log.prepend(el("li", {}, el("b", {}, h * 8 + " ns"), cut ? ` stopped at ${g} good` : ` ${g} of 200`));
      while (log.children.length > 6) log.lastChild.remove();
    };
  host.append(el("div", { cls: "duo" }, el("div", {}, row(sl, arm, go), why, dots, big, log), code));
  host.append(c);
  script();
  tell();
  state();
  const run = (dt) => {
    if (k >= N) return false;
    const e = calm.matches ? N : Math.max(1, Math.round(dt * 48));
    for (let i = 0; i < e && k < N; i++) {
      const g = ok(k);
      good += g;
      dots.children[k].className = g ? "ok" : "no";
      k++;
    }
    if (k >= N) {
      armed = false;
      runs.push([n, good]);
      note();
      state();
    }
    tell();
    return true;
  };
  return {
    go: () => {
      n = 5;
      sl.put(5);
      script();
      k = N;
      good = 197;
      runs.push([1, 39], [5, 197]);
      note();
      paint();
      tell();
    },
    tick: run,
    draw(ms) {
      const { g, w, h } = pen(c),
        C = p.C;
      g.beginPath();
      const s = k < N && !calm.matches ? ms / 1000 : 0,
        on = k < N;
      for (let x = 0; x <= w; x += 1.5) {
        const t = ((((x / w) * 9 + s * 3) % 3) + 3) % 3,
          v = on
            ? t < 1.1
              ? 0
              : t < 1.16
                ? 0.95
                : 0.42 + 0.25 * Math.exp(-(t - 1.16) * 3) + 0.02 * Math.sin(t * 60)
            : 0.42 + 0.012 * Math.sin(x * 0.3);
        g.lineTo(x, h - 20 - v * (h - 30));
      }
      g.strokeStyle = C.l2;
      g.lineWidth = 2;
      g.stroke();
      g.fillStyle = C.mut;
      g.font = fontOf(C, 12, 600, 1);
      g.fillText(
        on ? "supply current, one start after the other, sped up 150 times" : "supply current, 0.31 A",
        2,
        h - 5,
      );
    },
  };
};
