// The links that open the app in this browser. They lead straight to it, except where the visitor should know something
// first: on a small screen, with a browser that saves data, or with one that cannot draw the app.
{
  const d = $("#run"),
    canRun = () => typeof WebAssembly === "object" && !!document.createElement("canvas").getContext("webgl2"),
    isSmall = () => innerWidth < 700 || navigator.connection?.saveData;
  document.addEventListener("click", (e) => {
    if (!e.target.closest("[data-run]") || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const say = canRun() ? (isSmall() ? "small" : "") : "fail";
    if (!say) return;
    e.preventDefault();
    $$("[data-say]", d).forEach((s) => (s.hidden = s.dataset.say !== say));
    d.setAttribute("aria-labelledby", "run-" + say);
    d.showModal();
  });
  $("[data-close]", d).addEventListener("click", () => d.close());
}
