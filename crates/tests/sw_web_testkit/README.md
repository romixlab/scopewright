# sw_web_testkit

The harness for tests of the web build (PLAT-6) in real browsers: Chromium and Firefox, headless, with profiles of
their own. The tests are `browsers` in `sw_web_cli/tests/it`.

```sh
just web        # the folder the tests serve
just test-web   # the tests
```

- `Page` is a start page on an address of this PC: the app's own, or a stand-in of a Portwright dongle's with the
  dongle's exact policy. It serves `/ww` from a mock and takes what the page's harness tells.
- `harness.js` runs before the page's own scripts. It looks at the app's canvas after each frame, times the frames and
  reports every error of the console and every refusal of the page's policy.
- `Browser` starts a browser and ends it when dropped.

A browser that is not installed skips its tests, with a line that says so. `just test` leaves all of them out: they need
the bundle, which takes minutes to build.

`src/dongle.html` is a copy of `portwright_board/src/net/page.html` of Portwright, its app site replaced at the test's
start.
