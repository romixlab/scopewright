# sw_portwright_update

Updates the firmware of a Portwright over USB with Portwright's own update code. Empty on the web.

Layer `domain` (DEV-4).

`PortwrightUpdater` implements `sw_dfu`'s `FirmwareUpdater` over the crate `portwright-core`, the update code that
Portwright's own program uses. That code finds the release, checks its signature, its version and the board's
revision, takes the dongle into its bootloader, writes the image, reads it back and waits for the new firmware. This
crate adds three things:

- a thread and a runtime for each update, so an update that began goes on when nobody waits for it;
- the dongles that wait in their bootloader since an update of this run of the app broke: the next try finishes them;
- errors in words of the app, without Portwright's commands.

`PortwrightFiles` names the released firmware file of the version a dongle runs, which reads its log (LOG-1). The
address is made of Portwright's repository, the version's numbers and the variant; nothing else of the device gets into
it. The file is used only after Portwright's checks of the sum, the signature, the version and the variant.

It opens its own connection to the dongle: whoever calls it closes the session's first.

The tests run against Portwright's simulated boards and a release signed with a key of their own. The
released firmware files come from a server on the loopback address. No test reaches USB or the network.
