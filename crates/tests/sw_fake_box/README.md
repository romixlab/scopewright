# sw_fake_box

A fake device with mount slots and the module a test loads in them, in two versions, for tests without hardware.

Layer `tests`. `FakeBox` has mount slots: `hub`, and `ext` with the two of `EXT_NAMES`. A test loads a `FakeModule` there, in
its first version (`FakeModule::cast`) or its second (`FakeModule::tone`), takes it out, and hands `FakeBox::slots` to the hub
in memory. The module feeds a stream (`FakeModule::beat`) and a number a host observes (`FakeModule::work`).
