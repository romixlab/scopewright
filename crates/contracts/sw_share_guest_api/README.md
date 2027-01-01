# sw_share_guest_api

All that a guest of a shared project may call at the other end of a link (SHR-1): say its name, list the files of the
project, read ranges of them, tell where it looks and learn where the others do (SHR-3).

Layer `contracts`. `sw_share` serves it over iroh and calls it at the guest's end. It is an API root of its own, apart from
the command API, so a guest cannot reach a command by a mistake in a policy. All but `knock` is refused until the owner
says yes.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
