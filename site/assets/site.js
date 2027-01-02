// Shows what needs a script: the buttons that copy a command, and a mark at the visitor's system.
for (const button of document.querySelectorAll("button[data-copy]")) {
  button.hidden = false;
  button.addEventListener("click", async () => {
    const command = document.getElementById(button.dataset.copy);
    try {
      await navigator.clipboard.writeText(command.textContent);
      button.textContent = "Copied";
    } catch {
      getSelection().selectAllChildren(command);
      button.textContent = "Selected: copy it with Ctrl+C";
    }
  });
}

const agent = navigator.userAgent;
const systems = { windows: /Windows/, macos: /Macintosh/, linux: /Linux(?!; Android)/ };
for (const [name, pattern] of Object.entries(systems)) {
  const mark = document.querySelector(`[data-system="${name}"] .yours`);
  if (mark && pattern.test(agent)) mark.hidden = false;
}
