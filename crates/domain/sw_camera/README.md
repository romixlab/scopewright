# sw_camera

Recorded cameras: which track is one, the frame at a time and the ones beside it, where frames are missing, how its packets are told.

Layer `domain`. A camera is a packet track of eventfull: an item a frame, compressed, in the order a decoder takes them. An
item starts when it is decoded; when its frame shows is written in it. This crate reads the few packets around a time and
never decodes one.

| Module | Holds |
|---|---|
| `track` | Whether a track is a camera |
| `frames` | The frame at a time, the ones beside it, and gaps |
| `picture` | `Pictures`: where the picture of a frame comes from |
| `describe` | How a packet is told as text, without its bytes |
| `fixtures` | A camera made up in memory (feature `test-support`) |

A frame is on until the next one begins. Where the next is two frame times away or more, at least one is missing: the frame
is on for one frame time, and then there is none.
