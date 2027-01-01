# sw_share_ui

The Share panel (SHR-1, SHR-2): makes a link to the saved project in front, lets those who ask look or not, and ends a
guest, a link or all of them. Below it stand the links of other PCs opened here.

Every button is a command of the `share` area, sent through the gate as the person at the window. The panel never shows
the text of a link: Copy link puts it on the clipboard.

`SharePanel::ui` draws the panel, `SharePanel::dialog_ui` the question before a link of another PC is opened, and
`SharePanel::summary` gives the bottom bar its words.
