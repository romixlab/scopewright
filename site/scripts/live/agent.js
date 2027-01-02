// An agent beside the person: its pointer, its markers, and its questions.
W.agent = (host, p) => {
  const c = canvas(host, "The fill of the buffer over one night, with your pointer and that of the agent", {
      cls: "strip",
    }),
    talk = el("div", { cls: "talk", "aria-live": "polite" }),
    hist = el("ol", { cls: "hist" }),
    marks = [];
  let ag = null,
    aim = null,
    me = null,
    todo = [];
  const acts = [],
    undone = [];
  const face = { you: "You", agent: "Agent", app: "App" },
    say = (who, ...t) => {
      talk.append(el("p", { cls: who }, el("b", {}, face[who]), " ", ...t));
      while (talk.children.length > 9) talk.firstChild.remove();
      talk.scrollTop = 1e6;
    },
    later = (s, f) => todo.push([s, f]);
  const act = (who, s, mark) => {
      if (mark) marks.push(mark);
      acts.push({ who, s, mark });
      undone.length = 0;
      list();
    },
    list = () => {
      hist.replaceChildren(
        ...(acts.length
          ? acts.slice(-5).map((a) => el("li", {}, el("b", {}, face[a.who]), " " + a.s))
          : [el("li", { cls: "mutt" }, "Nothing changed yet.")]),
      );
      ub.disabled = !acts.length;
      rb.disabled = !undone.length;
      ub.title = acts.length ? "Undo: " + acts.at(-1).s : "There is nothing to undo.";
      rb.title = undone.length ? "Redo: " + undone.at(-1).s : "There is nothing to redo.";
      p.dirty = true;
    };
  const ub = btn("Undo", () => {
      const a = acts.pop();
      if (!a) return;
      if (a.mark) marks.splice(marks.indexOf(a.mark), 1);
      undone.push(a);
      list();
    }),
    rb = btn("Redo", () => {
      const a = undone.pop();
      if (!a) return;
      if (a.mark) marks.push(a.mark);
      acts.push(a);
      list();
    });
  const ask = (q, f) => {
      todo = [];
      say("you", q);
      f();
    },
    Q = [
      [
        "Is the network to blame?",
        () => {
          aim = 0.3 * NIGHT;
          later(0.8, () => say("agent", "I look at the packets of the whole night."));
          later(1.7, () => {
            aim = 0.93 * NIGHT;
          });
          later(3.2, () =>
            say(
              "agent",
              "No. 28,800,000 packets were sent and as many arrived, none later than 0.3 ms. " +
                "The losses happen inside the speaker.",
            ),
          );
        },
      ],
      [
        "Mark the clicks for me",
        () => {
          let k = 7;
          later(0.5, () => say("agent", "I put a marker on every seventh click, so the lane stays readable."));
          for (let i = 0; i < 9; i++)
            later(1 + i * 0.32, () => {
              aim = ag = k * GAP;
              act("agent", `marked the click at ${clock(k * GAP, 1)}`, { t: k * GAP, who: "agent" });
              k += 7;
            });
        },
      ],
      [
        "Restart the speaker",
        () => {
          later(0.7, () => {
            say("agent", "That cuts its supply for 2 s. It needs your yes.");
            const card = el("div", { cls: "ask" }, el("code", {}, "pw0.plug.vbus_cycle(2 s)")),
              end = (t, f) => {
                card.replaceWith(el("p", { cls: "app" }, el("b", {}, "App"), " " + t));
                f?.();
              };
            card.append(
              row(
                btn(
                  "Allow once",
                  () =>
                    end("Allowed once, by you.", () => {
                      act("agent", "cycled the supply, allowed by you");
                      later(0.9, () =>
                        say("agent", "Done. It started with the trim not in use, so it will click again."),
                      );
                    }),
                  "b pri",
                ),
                btn("Refuse", () =>
                  end("Refused. Nothing was sent.", () =>
                    later(0.7, () => say("agent", "Then I leave the supply alone.")),
                  ),
                ),
              ),
            );
            talk.append(card);
            talk.scrollTop = 1e6;
          });
        },
      ],
    ];
  const FORMS = {
      Button: "The button Cycle in the power panel,\noff for 2 s",
      Script: 'pw0.plug.vbus_cycle(q("2 s"), true, "On");',
      Agent: '{"path": "devices.pw0.plug.vbus_cycle",\n "args": {"off": "2 s", "release_sbu": true, "after": "On"}}',
    },
    code = el("pre", {}, FORMS.Button);
  host.append(
    el(
      "div",
      { cls: "duo" },
      el(
        "div",
        { cls: "talkbox" },
        el("div", { cls: "chips" }, ...Q.map(([q, f]) => btn(q, () => ask(q, f), "chip"))),
        talk,
      ),
      el(
        "div",
        { cls: "side" },
        el("h3", {}, "What was done, and by whom"),
        hist,
        row(ub, rb),
        el("h3", {}, "One command, three ways"),
        chips("Ways to call it", Object.keys(FORMS), (i) => {
          code.textContent = Object.values(FORMS)[i];
        }),
        code,
      ),
    ),
  );
  list();
  say("agent", "I see the recording that you have open. My pointer is the violet one, and yours stays free.");
  c.addEventListener("pointermove", (e) => {
    me = ((e.clientX - c.getBoundingClientRect().left) / c.clientWidth) * NIGHT;
    p.dirty = true;
  });
  c.addEventListener("pointerleave", () => {
    me = null;
    p.dirty = true;
  });
  c.addEventListener("dblclick", () => {
    if (me != null) act("you", `marked ${clock(me, 1)}`, { t: me, who: "you" });
  });
  c.addEventListener("click", () => {
    if (me != null) act("you", `marked ${clock(me, 1)}`, { t: me, who: "you" });
  });
  return {
    first: () => {
      if (!calm.matches) later(1, () => ask(...Q[0]));
    },
    go: () => {
      Q[1][1]();
      todo.forEach((x) => x[1]());
      todo = [];
    },
    tick: (dt) => {
      let m = false;
      for (const x of [...todo]) {
        x[0] -= dt;
        if (x[0] <= 0) {
          todo.splice(todo.indexOf(x), 1);
          x[1]();
          m = true;
        }
      }
      if (aim != null) {
        ag ??= aim;
        const d = aim - ag;
        if (Math.abs(d) > 5) {
          ag += d * Math.min(1, dt * 5);
          m = true;
        }
      }
      return m;
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        X = (t) => (t / NIGHT) * w,
        H = h - 24;
      g.beginPath();
      for (let k = 0; k <= CLICKS; k++) {
        g.lineTo(X(k * GAP), H * 0.84);
        g.lineTo(X((k + 1) * GAP), H * 0.3);
      }
      g.strokeStyle = C.l3;
      g.lineWidth = 2;
      g.stroke();
      g.fillStyle = C.red;
      for (let k = 1; k <= CLICKS; k++) g.fillRect(X(k * GAP) - 0.8, H * 0.24, 1.8, H * 0.64);
      g.font = fontOf(C, 12, 600, 1);
      g.textBaseline = "middle";
      g.fillStyle = C.mut;
      for (let i = 0; i < 8; i += w < 500 ? 2 : 1) g.fillText(clock(i * 3600), (i / 8) * w + 3, h - 9);
      for (const m of marks) {
        const x = X(m.t);
        g.fillStyle = m.who === "you" ? C.ink : C.l3;
        g.fillRect(x - 1, 6, 2, H - 6);
        g.beginPath();
        if (m.who === "you") g.arc(x, 9, 7, 0, 7);
        else g.rect(x - 7, 2, 14, 14);
        g.fill();
      }
      const flag = (t, s, col) => {
        const x = X(t);
        g.fillStyle = col;
        g.fillRect(x - 1, 0, 2, H + 4);
        g.font = fontOf(C, 12, 700);
        const tw = g.measureText(s).width + 12,
          q = x + tw > w ? x - tw : x;
        g.fillRect(q, H - 16, tw, 20);
        g.fillStyle = C.bg;
        g.fillText(s, q + 6, H - 6);
      };
      if (ag != null) flag(ag, "Agent", C.l3);
      if (me != null) flag(me, "You", C.ink);
    },
  };
};
