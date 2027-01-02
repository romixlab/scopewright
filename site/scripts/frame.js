// The frame around each page: the menu on a small screen, the traces that are drawn while scrolling, and a mark at the
// visitor's system on the page with the downloads.
$$(".menu").forEach((m) => {
  m.addEventListener("click", (e) => {
    if (e.target.closest("a")) m.open = false;
  });
  m.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      m.open = false;
      $("summary", m).focus();
    }
  });
});
if (!calm.matches) {
  const ts = $$(".trace,.bus");
  let due = false;
  const up = () => {
    due = false;
    const vh = innerHeight,
      left = Math.max(0, root.scrollHeight - vh - scrollY),
      rs = ts.map((t) => t.getBoundingClientRect());
    ts.forEach((t, i) => {
      const r = rs[i],
        a = vh - 0.2 * r.height,
        b = t.matches(".bus") ? r.top - left : Math.max(vh / 2 - r.height / 2, r.top - left),
        p = clamp(a - b < 1 ? (r.top <= a ? 1 : 0) : (a - r.top) / (a - b)).toFixed(3);
      if (t.p !== p) t.style.setProperty("--p", (t.p = p));
    });
  };
  if (ts.length) {
    const go = () => {
      if (!due) {
        due = true;
        requestAnimationFrame(up);
      }
    };
    addEventListener("scroll", go, { passive: true });
    addEventListener("resize", go);
    up();
  }
}

{
  const agent = navigator.userAgent,
    systems = { windows: /Windows/, macos: /Macintosh/, linux: /Linux(?!; Android)/ };
  for (const [name, pattern] of Object.entries(systems))
    if (pattern.test(agent)) $$(`[data-system="${name}"] .yours`).forEach((m) => (m.hidden = false));
}
