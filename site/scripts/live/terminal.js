// The serial port of the speaker: type into it.
W.term = (host, p) => {
  const out = el("div", { cls: "out", role: "log", "aria-label": "Answers of the speaker", tabindex: "0" }),
    inp = el("input", {
      type: "text",
      "aria-label": "Line to send to the speaker",
      placeholder: "type help",
      autocomplete: "off",
      autocapitalize: "off",
      spellcheck: "false",
      maxlength: "60",
    }),
    form = el(
      "form",
      {
        on: {
          submit: (e) => {
            e.preventDefault();
            send(inp.value);
            inp.value = "";
          },
        },
      },
      el("span", { "aria-hidden": "true" }, ">"),
      inp,
      el("button", { type: "submit", cls: "b" }, "Send"),
    );
  let n = 0,
    ppb = 2304;
  const hist = [];
  let at = 0;
  const say = (s, cls = "") => {
    const t = 3600 * 8 + 754 + n++ * 1.37;
    out.append(el("div", { cls }, el("time", {}, clock(t, 1)), " " + s));
    while (out.children.length > 60) out.firstChild.remove();
    out.scrollTop = out.scrollHeight;
  };
  const CMD = {
    help: () => [
      "help      this list",
      "status    stream, buffer, and losses",
      "drift     how fast the sender is against this speaker",
      "trim      what the clock was told to do",
      "level     fill of the buffer, five readings",
      "restart   start the stream anew",
    ],
    status: () => [
      "stream 48000 Hz, 2 channels, running",
      `buffer ${(4.2 + hash(n) * 0.5).toFixed(2)} ms, limit 5.00 ms`,
      "packets lost: 0",
      "errors: none",
    ],
    drift: () => [`sender is faster by ${ppb} ppb`],
    trim: () => [`written: ${hex(ppb, 4)} (+${ppb} ppb), acknowledged`, "nothing to report"],
    level: () => [0, 1, 2, 3, 4].map((i) => `buffer ${(4.31 + i * 0.0023).toFixed(4)} ms`),
    restart: () => ["stream start", `drift +${ppb} ppb, trim written`, "ready"],
  };
  const send = (s) => {
    s = s.trim().toLowerCase();
    if (!s) return;
    hist.push(s);
    at = hist.length;
    say("> " + s, "you");
    const c = CMD[s.split(" ")[0]];
    (c ? c() : [`unknown command "${s.slice(0, 20)}", try help`]).forEach((x, i) =>
      calm.matches ? say(x) : setTimeout(() => say(x), 130 + i * 90),
    );
  };
  inp.addEventListener("keydown", (e) => {
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      at = clamp(at + (e.key === "ArrowUp" ? -1 : 1), 0, hist.length);
      inp.value = hist[at] ?? "";
    }
  });
  ["stream start", "drift +2304 ppb, trim written", "ready"].forEach((x) => say(x));
  host.append(
    el("div", { cls: "term" }, el("div", { cls: "cap" }, "Terminal, 115,200 baud"), out, form),
    row(...["status", "drift", "trim", "level"].map((s) => btn(s, () => send(s), "chip"))),
  );
  return {
    first: () => {
      if (!calm.matches) setTimeout(() => hist.length || send("status"), 900);
    },
    go: () => {
      ["status", "trim"].forEach((s) => CMD[s]().forEach((x) => say(x)));
    },
  };
};
