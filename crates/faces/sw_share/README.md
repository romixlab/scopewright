# sw_share

Sharing by link (SHR-1, SHR-2, SHR-3): a saved project of this PC shown to another one, and the project of another PC opened here.

Layer `faces`: guests of other PCs come in here, by an API of their own. `Shares` is what the app gives `sw_commands` as its `Sharer`; the commands of the `share` area call it.

- A link holds the address of an endpoint made for it alone, and a secret of 16 random bytes. The gate of `ww_iroh` lets a
  connection through by that secret; the person then answers each newcomer. A wrong, an ended and an expired link are refused
  the same way.
- A guest calls `sw_share_guest_api` and nothing else: the list of the project's files and ranges of them. Every request is
  held against the limits of the `[share]` settings before a byte is read.
- The files are read here by one thread, up to where they are final, and sent no faster than the upload set for all guests.
- At the guest's end the files are those of a store that is only read, through `eventfull_remote_store`; what came is kept in a
  private folder until the link is left.
- Where the owner and the guests look goes both ways, the newest look alone and at most 20 a second; nothing of it is kept.
- A link the person keeps past the app lies in a private file of the app's folder until it ends.

It is not built for the web: a page shares nothing.
