# sw_take

What every take on a thread of its own shares: a sound card's (`sw_sound_take`), a camera's (`sw_camera_in`) and the live
traffic's (`sw_traffic`).

- `TakeThread`: the thread, asked to stop and waited for. Dropping it asks it to stop.
- `tied`: a take and its owner without a thread, for a camera whose thread also shows its preview.
- `keep`: what the person must know, the oldest going first.
- `TRY_AFTER`, `longer`: the pauses between two tries to open a device that went (REC-19).

Layer `domain`. It knows no device and no session.
