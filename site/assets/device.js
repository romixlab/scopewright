// Released firmware of the Portwright sends its visitors to /?device=ADDRESS, and the app is at /run/. This runs before
// anything of the front page is drawn, and keeps the address as the device wrote it.
if (new URLSearchParams(location.search).has("device")) {
  document.documentElement.hidden = true;
  location.replace("/run/" + location.search + location.hash);
}
