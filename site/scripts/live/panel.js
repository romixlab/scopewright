// A panel from a text: type, and the panel follows.
W.panel = (host, p) => {
  const TXT = [
      'panel speaker title="Plover" {',
      "    uses {",
      '        device sp api="plover_api"',
      "    }",
      '    section health title="Health" {',
      '        reading level of="sp.buffer.level" label="Buffer"',
      '        chart trend of="sp.buffer.level" span=(s)30 label="Last 30 s"',
      '        button restart does="sp.stream.restart" label="Start the stream anew"',
      "    }",
      '    section sound title="Output" {',
      '        slider volume to="sp.sound.volume" max=(%)100 label="Volume"',
      '        switch mute to="sp.sound.mute" label="Mute"',
      '        choice source to="sp.sound.source" label="Source"',
      "    }",
      "}",
    ].join("\n"),
    ta = el("textarea", { spellcheck: "false", "aria-label": "Text of the panel" }),
    view = el("div", { cls: "made" }),
    err = el("p", { cls: "said", role: "status" });
  ta.value = TXT;
  host.append(el("div", { cls: "duo" }, el("div", {}, ta, err), view));
  let charts = [],
    reads = [],
    t = 0;
  const at = (s, k) => new RegExp(`\\b${k}="([^"]*)"`).exec(s)?.[1];
  const build = () => {
    const lines = ta.value.split("\n"),
      stack = [],
      box = el("div");
    charts = [];
    reads = [];
    let cur = box;
    try {
      lines.forEach((raw, i) => {
        const s = raw.trim();
        if (!s || s.startsWith("//")) return;
        const bad = (m) => {
          throw new Error(`Line ${i + 1}: ${m}`);
        };
        if (s === "}") {
          if (!stack.length) bad("one bracket too many");
          cur = stack.pop();
          return;
        }
        const w = s.split(/\s/)[0],
          id = s.split(/\s/)[1]?.replace(/[^\w-]/g, ""),
          l = at(s, "label") ?? id;
        if ((s.match(/"/g)?.length ?? 0) % 2) bad("a quote is not closed");
        let e;
        if (w === "uses") {
          stack.push(cur);
          cur = el("div");
          return;
        }
        if (w === "device") return;
        if (w === "panel" || w === "section") {
          if (!s.endsWith("{")) bad(`"${w}" needs a { at its end`);
          e = el("div", { cls: w }, el(w === "panel" ? "h3" : "h4", {}, at(s, "title") ?? id));
          cur.append(e);
          stack.push(cur);
          cur = e;
          return;
        }
        if (w === "slider")
          e = slide(
            l,
            0,
            +(/max=(?:\([^)]*\))?(\d+)/.exec(s)?.[1] ?? 100),
            1,
            40,
            () => {},
            (v) => v + " " + (/max=\(([^)]*)\)/.exec(s)?.[1] ?? ""),
          );
        else if (w === "switch")
          e = btn(
            l,
            (ev) => {
              const b = ev.currentTarget;
              b.setAttribute("aria-pressed", String(b.getAttribute("aria-pressed") !== "true"));
            },
            "chip",
            { "aria-pressed": "false" },
          );
        else if (w === "button") e = btn(l, () => {});
        else if (w === "choice") e = chips(l, ["network", "line in", "tone"], () => {});
        else if (w === "text") e = el("p", {}, at(s, "says") ?? "");
        else if (w === "reading") {
          const o = el("output");
          reads.push([o, "ms"]);
          e = el("p", { cls: "rd" }, l + " ", o);
        } else if (w === "chart") {
          const c = el("canvas", { role: "img", "aria-label": l });
          charts.push(c);
          e = el("div", { cls: "ct" }, el("span", {}, l), c);
        } else bad(`no part is called "${w.slice(0, 18)}"`);
        cur.append(e);
      });
      if (stack.length) throw new Error(`Line ${lines.length}: a } is missing`);
      view.replaceChildren(...box.children);
      err.textContent = 'The panel follows as you type. Change a word, or add a line: switch test label="Test"';
      err.classList.remove("bad");
    } catch (e) {
      err.textContent = e.message + ". The last good panel stays.";
      err.classList.add("bad");
    }
    p.dirty = true;
  };
  ta.addEventListener("input", build);
  build();
  const lv = (t) => 4.5 + 0.08 * Math.sin(t * 0.7) + 0.05 * Math.sin(t * 2.3);
  return {
    tick: (dt) => {
      if (calm.matches) return false;
      t += dt;
      return true;
    },
    draw() {
      for (const [o, u] of reads) o.textContent = lv(t).toFixed(2) + " " + u;
      for (const c of charts) {
        if (!c.isConnected) continue;
        const { g, w, h } = pen(c);
        g.beginPath();
        for (let x = 0; x <= w; x += 2) g.lineTo(x, h / 2 - (lv(t - (1 - x / w) * 30) - 4.5) * h * 2.6);
        g.strokeStyle = p.C.l2;
        g.lineWidth = 2;
        g.stroke();
      }
    },
  };
};
