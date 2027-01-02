// The scale at the foot: each chapter at its place between a week and a femtosecond.
{
  const nav = $(".scale"),
    LO = 6.1,
    HI = -15.2,
    X = (s) => ((LO - Math.log10(s)) / (LO - HI)) * 100,
    secs = $$("[data-at]"),
    em = el("em", {}, el("b", {})),
    L = [
      [604800, "week"],
      [3600, "hour", 1],
      [60, "min", 1],
      [1, "1 s"],
      [1e-3, "1 ms"],
      [1e-6, "1 µs"],
      [1e-9, "1 ns"],
      [1e-12, "1 ps", 1],
      [1e-15, "1 fs"],
    ];
  for (const [s, n, sm] of L)
    nav.append(el("i", { style: `left:${clamp(X(s), innerWidth < 700 ? 6 : 3, 97)}%`, cls: sm ? "s" : "" }, n));
  const used = [];
  for (const s of secs) {
    let x = X(+s.dataset.at);
    while (used.some((u) => Math.abs(u - x) < 1.1)) x += 1.1;
    used.push(x);
    s.px = x;
    s.id ||= "s" + used.length;
    nav.append(
      el("a", {
        href: "#" + s.id,
        style: `left:${x}%`,
        "aria-label": s.dataset.n + ": " + (s.querySelector("h1,h2")?.textContent ?? ""),
        title: s.querySelector("h1,h2")?.textContent ?? "",
      }),
    );
  }
  nav.append(em);
  let cur = null,
    due = false;
  const look = () => {
    due = false;
    const m = innerHeight * 0.45;
    let c = null;
    for (const s of secs) {
      const r = s.getBoundingClientRect();
      if (r.top <= m && r.bottom > m) {
        c = s;
        break;
      }
    }
    nav.classList.toggle("hid", !c);
    if (c && c !== cur) {
      cur = c;
      em.style.left = c.px + "%";
      em.classList.toggle("r", c.px > 60);
      em.firstChild.textContent = c.dataset.n;
    }
  };
  addEventListener(
    "scroll",
    () => {
      if (!due) {
        due = true;
        requestAnimationFrame(look);
      }
    },
    { passive: true },
  );
  addEventListener("resize", look);
  look();
}
