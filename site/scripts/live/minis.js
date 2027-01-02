// Small live pictures of what else there is.
const MINI = {
  heat(g, w, h, t, C) {
    const R = 26,
      Cn = Math.ceil(w / 9);
    for (let r = 0; r < R; r++)
      for (let c = 0; c < Cn; c++) {
        const q = Math.floor(t * 5) + c,
          per = [1, 1, 2, 4, 2, 9, 5, 3][r % 8],
          burst = Math.sin(q * 0.07 + r) > 0.86 ? 1 : 0.1,
          v = clamp((q % per === 0 ? 0.5 : 0.06) + burst * 0.7 * hash(r * 91 + q) - 0.1);
        if (v < 0.04) continue;
        const i = ((v * 255) | 0) * 4;
        g.fillStyle = `rgb(${HEAT[i]},${HEAT[i + 1]},${HEAT[i + 2]})`;
        g.fillRect(c * 9 - ((t * 5) % 1) * 9, (r * h) / R, 8, h / R - 1);
      }
  },
  pd(g, w, h, t, C) {
    const M = [
      ["Source_Capabilities", 1],
      ["Request", 0],
      ["Accept", 1],
      ["PS_RDY", 1],
      ["GoodCRC", 0],
    ];
    g.fillStyle = C.line;
    g.fillRect(w * 0.12, 0, 2, h);
    g.fillRect(w * 0.88, 0, 2, h);
    g.font = fontOf(C, 13, 600, 1);
    g.textBaseline = "alphabetic";
    M.forEach(([n, d], i) => {
      const y = 34 + (i * (h - 44)) / 4.4,
        q = clamp(((t * 1.4) % 8) - i);
      if (!q) return;
      const a = d ? w * 0.12 : w * 0.88,
        b = mix(a, d ? w * 0.88 : w * 0.12, q);
      g.strokeStyle = d ? C.l2 : C.l3;
      g.fillStyle = g.strokeStyle;
      g.lineWidth = 2;
      g.beginPath();
      g.moveTo(a, y);
      g.lineTo(b, y);
      g.stroke();
      g.beginPath();
      const s = d ? -8 : 8;
      g.moveTo(b, y);
      g.lineTo(b + s, y - 5);
      g.lineTo(b + s, y + 5);
      g.fill();
      const tw = g.measureText(n).width;
      g.fillText(n, w / 2 - tw / 2, y - 7);
    });
  },
  cam(g, w, h, t, C) {
    const n = Math.max(3, Math.round(w / 92)),
      fw = w / n,
      f0 = Math.floor(t * 2);
    for (let i = 0; i < n + 1; i++) {
      const k = f0 + i,
        x = (i - ((t * 2) % 1)) * fw,
        y = h * 0.12,
        H = h * 0.6,
        on = k % 7 < 3;
      g.fillStyle = "#15171a";
      g.fillRect(x + 3, y, fw - 6, H);
      g.fillStyle = "#2f343a";
      g.fillRect(x + fw * 0.22, y + H * 0.2, fw * 0.56, H * 0.62);
      g.fillStyle = "#101214";
      g.beginPath();
      g.arc(x + fw / 2, y + H * 0.56, Math.min(fw, H) * 0.18, 0, 7);
      g.fill();
      g.fillStyle = on ? "#ff5a50" : "#4a2220";
      g.beginPath();
      g.arc(x + fw * 0.5, y + H * 0.29, 4, 0, 7);
      g.fill();
      if (k % 15 === 9) {
        g.fillStyle = C.bg;
        g.fillRect(x + 2, y - 1, fw - 4, H + 2);
        g.fillStyle = C.red;
        g.font = fontOf(C, 12, 700);
        g.fillText("frame lost", x + 8, y + H / 2);
      }
    }
    g.beginPath();
    for (let x = 0; x <= w; x += 2) {
      const k = Math.floor(f0 + x / fw + ((t * 2) % 1));
      g.lineTo(x, h - 8 - (k % 7 < 3 ? h * 0.12 : 0));
    }
    g.strokeStyle = C.l2;
    g.lineWidth = 2;
    g.stroke();
  },
  spec(g, w, h, t, C) {
    g.beginPath();
    for (let x = 0; x <= w; x += 1.5) {
      const f = x / w;
      let v = 0.1 + 0.05 * hash(x + Math.floor(t * 12) * 7);
      for (let k = 1; k < 8; k++)
        v += (0.78 / k ** 0.7) * Math.exp(-((((f - k * 0.118) * w) / 3) ** 2)) * (0.95 + 0.05 * Math.sin(t * 3 + k));
      g.lineTo(x, h - 6 - Math.min(1, v) * (h - 22));
    }
    g.strokeStyle = C.l1;
    g.lineWidth = 2;
    g.stroke();
    g.setLineDash([6, 5]);
    g.strokeStyle = C.red;
    g.beginPath();
    g.moveTo(0, h * 0.3);
    g.lineTo(w * 0.2, h * 0.3);
    g.lineTo(w * 0.2, h * 0.62);
    g.lineTo(w, h * 0.62);
    g.stroke();
    g.setLineDash([]);
    g.font = fontOf(C, 12, 650, 1);
    g.fillStyle = C.red;
    g.fillText("limit", w - 36, h * 0.62 - 7);
  },
  farm(g, w, h, t, C) {
    const cs = Math.max(3, Math.floor(w / 96)),
      rs = 3,
      cw = w / cs,
      ch = h / rs;
    for (let i = 0; i < cs * rs; i++) {
      const x = (i % cs) * cw + 3,
        y = Math.floor(i / cs) * ch + 3,
        bad = i === 4 && Math.sin(t * 0.5) > 0.2;
      g.fillStyle = C.off;
      g.fillRect(x, y, cw - 6, ch - 6);
      g.fillStyle = bad ? C.red : [C.l1, C.l2, C.l3, C.l4, C.l5][i % 5];
      g.fillRect(x, y, 4, ch - 6);
      g.beginPath();
      for (let q = 0; q <= cw - 22; q += 3) {
        const v = bad && q > cw * 0.5 ? 0 : 0.3 + 0.25 * hash(i * 77 + Math.floor(q / 3 + t * 8)) + (i % 3) * 0.12;
        g.lineTo(x + 10 + q, y + ch - 14 - v * (ch - 34));
      }
      g.strokeStyle = bad ? C.red : C.ink;
      g.lineWidth = 1.5;
      g.stroke();
      g.font = fontOf(C, 12, 650);
      g.fillStyle = bad ? C.red : C.ink;
      g.textBaseline = "middle";
      g.fillText(bad ? "gone 8 s" : "pw" + i, x + 10, y + 11);
    }
  },
  state(g, w, h, t, C) {
    const L = [
        ["mode", ["idle", "start", "play", "mute"], C.l1, 3.1],
        ["link", ["down", "up"], C.l4, 7.3],
        ["error", ["none", "none", "late"], C.l2, 5.2],
      ],
      lh = h / 3;
    g.font = fontOf(C, 13, 600, 1);
    g.textBaseline = "middle";
    L.forEach(([n, v, col, d], i) => {
      const y = i * lh + 5;
      for (let k = Math.floor(((t * 0.6) / d) * 2) - 1; ; k++) {
        const x0 = (((k * d) / 2 - t * 0.6) * w) / 9,
          x1 = x0 + ((d / 2) * w) / 9;
        if (x0 > w) break;
        if (x1 < 0) continue;
        const s = v[((k % v.length) + v.length) % v.length];
        g.fillStyle = s === "late" ? C.red : col;
        g.globalAlpha = 0.85;
        g.fillRect(x0 + 1, y, x1 - x0 - 2, lh - 10);
        g.globalAlpha = 1;
        g.fillStyle = C.bg;
        g.save();
        g.beginPath();
        g.rect(x0, y, x1 - x0 - 4, lh);
        g.clip();
        g.fillText(s, Math.max(x0, 0) + 9, y + (lh - 10) / 2);
        g.restore();
      }
    });
  },
};
W.mini = (host, p) => {
  const c = canvas(host, host.dataset.label ?? ""),
    f = MINI[host.dataset.kind];
  let t = 4;
  return {
    tick: (dt) => {
      if (calm.matches) return false;
      t += dt;
      return true;
    },
    draw() {
      const { g, w, h } = pen(c, 1.5);
      f(g, w, h, t, p.C);
    },
  };
};
