// The first figure: from one bus transfer out to the whole night. It shows the last transfer before a packet is thrown
// away.
W.night = (host, p) => {
  const K = KX,
    L = NIGHTLANES,
    AT = [K - 0.00027, 3e-4],
    o = {
      label:
        "Six lanes of one recording: I2C bus, UART, packets, supply current, buffer, and microphone. " +
        "Use the arrow keys to move, plus and minus to zoom.",
      t: AT[0],
      w: AT[1],
      min: 6e-5,
      max: NIGHT,
      lo: 0,
      hi: NIGHT,
      ref: nearClick,
      lanes: [L.i2c, L.log, L.packets, L.supply, L.buffer, L.mic],
      used: () => {
        used = true;
      },
      moved: (v) => {
        say.textContent = span(v.w);
      },
    };
  let used = false,
    step = 0,
    wait = 3.4;
  const tl = timeline(host, p, o),
    say = el("output", { cls: "wide" }, span(AT[1])),
    TO = [
      ["One bus transfer", ...AT],
      ["One packet", K + 0.0004, 0.0052],
      ["One click", K + 0.03, 0.22],
      ["One gap", K - GAP / 2, GAP * 1.5],
      ["The night", NIGHT / 2, NIGHT],
    ];
  const ch = chips(
    "Zoom to",
    TO.map((x) => x[0]),
    (i) => {
      used = true;
      tl.go(TO[i][1], TO[i][2], 1700);
    },
  );
  host.append(row(ch, el("span", { cls: "grow" }), say, zoomer(tl, o)));
  return {
    draw: tl.draw,
    tick: (dt) => {
      const r = tl.tick(dt);
      if (!used && !calm.matches && !tl.held && !host.dataset.still) {
        wait -= dt;
        if (wait < 0 && !tl.fly) {
          step++;
          const s = [0, 1, 3, 4, 0][step % 5];
          if (step > 3) {
            used = true;
          }
          ch.set(s);
          tl.go(TO[s][1], TO[s][2], 2100);
          wait = 4.6;
        }
      }
      return r;
    },
    go: (i) => {
      used = true;
      ch.set(i);
      tl.go(TO[i][1], TO[i][2], 0);
    },
  };
};
