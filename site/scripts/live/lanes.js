// Curves, levels, and bus bits that several lanes draw.
const curve = (g, a, f, lo, hi, step = 1.5) => {
  const Y = (v) => a.y + a.h - ((v - lo) / (hi - lo)) * a.h;
  g.beginPath();
  for (let x = a.x0; x <= a.x1 + step; x += step) {
    const q = Math.min(x, a.x1);
    g.lineTo(q, Y(f(a.T(q))));
    if (q === a.x1) break;
  }
  g.strokeStyle = a.c;
  g.lineWidth = 2;
  g.lineJoin = "round";
  g.stroke();
  return Y;
};
const chip = (g, a, t0, t1, s, fill, ink) => {
  const x0 = Math.max(a.x0 - 4, a.X(t0)),
    x1 = Math.min(a.x1 + 4, a.X(t1));
  if (x1 < a.x0 || x0 > a.x1) return;
  const w = Math.max(2, x1 - x0);
  g.fillStyle = fill;
  g.fillRect(x0, a.y, w, a.h);
  if (s && w > 18) {
    g.save();
    g.beginPath();
    g.rect(x0, a.y, w - 4, a.h);
    g.clip();
    g.fillStyle = ink;
    g.font = fontOf(a.C, 12, 550, 1);
    if (g.measureText(s).width < w - 8 || w > 46) g.fillText(s, x0 + 6, a.y + a.h / 2);
    g.restore();
  }
};

function i2cBits(g, a, t0, bytes, bit, nack = 0) {
  const mid = a.y + a.h * 0.5,
    hh = a.h * 0.36,
    lv = (y, v) => y + (v ? 0 : hh),
    seq = bytes.flatMap((b, n) =>
      [...Array(8).keys()].map((i) => (b >> (7 - i)) & 1).concat(nack && n === bytes.length - 1 ? 1 : 0),
    );
  g.lineWidth = 1.8;
  g.strokeStyle = a.C.mut;
  g.beginPath();
  let y = a.y,
    x = a.X(t0 - 4 * bit);
  g.moveTo(x, lv(y, 1));
  seq.forEach((_, i) => {
    const t = t0 + i * bit;
    g.lineTo(a.X(t), lv(y, i ? 0 : 1));
    g.lineTo(a.X(t), lv(y, 0));
    g.lineTo(a.X(t + bit * 0.5), lv(y, 0));
    g.lineTo(a.X(t + bit * 0.5), lv(y, 1));
    g.lineTo(a.X(t + bit), lv(y, 1));
    g.lineTo(a.X(t + bit), lv(y, 0));
  });
  const te = t0 + seq.length * bit;
  g.lineTo(a.X(te + bit * 0.5), lv(y, 0));
  g.lineTo(a.X(te + bit * 0.5), lv(y, 1));
  g.lineTo(a.X(te + 5 * bit), lv(y, 1));
  g.stroke();
  g.strokeStyle = a.c;
  y = mid + 1;
  g.beginPath();
  g.moveTo(a.X(t0 - 4 * bit), lv(y, 1));
  g.lineTo(a.X(t0 - bit * 0.4), lv(y, 1));
  g.lineTo(a.X(t0 - bit * 0.4), lv(y, 0));
  let p = 0;
  seq.forEach((b, i) => {
    const xx = a.X(t0 + (i + 0.12) * bit);
    g.lineTo(xx, lv(y, p));
    g.lineTo(xx, lv(y, b));
    p = b;
  });
  g.lineTo(a.X(te + bit), lv(y, p));
  g.lineTo(a.X(te + bit), lv(y, 1));
  g.lineTo(a.X(te + 5 * bit), lv(y, 1));
  g.stroke();
  g.font = fontOf(a.C, 12, 600, 1);
  g.fillStyle = a.C.ink;
  return te;
}
