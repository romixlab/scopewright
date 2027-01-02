// Figures: a drawing and the picture of the app in one place, light beside dark, pictures opened large, and films.
$$("[data-turn]").forEach((t) => {
  const b = $$(".chips button", t);
  b.forEach((x, i) =>
    x.addEventListener("click", () => {
      t.classList.toggle("on", !!i);
      b.forEach((y, j) => y.setAttribute("aria-pressed", i === j));
    }),
  );
});
$$("[data-duel]").forEach((d) => {
  const r = $("input", d);
  r.addEventListener("input", () => d.style.setProperty("--x", r.value + "%"));
});

{
  let d;
  const show = (a) => {
    if (!d) {
      const x = el("button", { type: "button", cls: "b", on: { click: () => d.close() } }, "Close"),
        t = el("p", { id: "big-h" }),
        b = el("div", { cls: "big-pic", tabindex: "0", role: "group", "aria-label": "Picture, scrolls" });
      d = el("dialog", { cls: "big", "aria-labelledby": "big-h" }, el("div", { cls: "big-top" }, t, x), b);
      d.addEventListener("click", (e) => {
        if (e.target === d) d.close();
      });
      document.body.append(d);
    }
    const w = a.dataset.large / 2,
      i = new Image();
    i.alt = $("img", a).alt;
    i.addEventListener("error", () => (i.src = $("img", a).src), { once: true }); // a browser without AVIF
    i.src = a.href;
    i.style.width = `max(min(100%, ${w}px), ${Math.min(w, 900)}px)`;
    $("#big-h", d).textContent = a.dataset.of;
    $(".big-pic", d).replaceChildren(i);
    d.showModal();
    $(".big-pic", d).scrollTo(0, 0);
  }; // on a phone the picture stays readable, and scrolls
  $$("a.large").forEach((a) =>
    a.addEventListener("click", (e) => {
      if (e.ctrlKey || e.metaKey || e.shiftKey) return;
      e.preventDefault();
      show(a);
    }),
  );
}

// a film of the app: nothing of it is loaded before the click; then the browser's own controls pause it
$$("a.play").forEach((a) =>
  a.addEventListener("click", (e) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    const i = $("img", a),
      v = el(
        "video",
        {
          controls: "",
          playsinline: "",
          tabindex: "0",
          width: i.width,
          height: i.height,
          "aria-label": a.getAttribute("aria-label").replace("Play the film", "Film"),
        },
        el("source", { src: a.dataset.film, type: 'video/webm; codecs="av01.0.08M.08"' }),
        el("source", { src: a.href, type: "video/mp4" }),
      );
    v.muted = true;
    v.poster = i.currentSrc;
    a.replaceWith(v);
    v.focus({ preventScroll: true });
    v.play().catch(() => {});
  }),
);
