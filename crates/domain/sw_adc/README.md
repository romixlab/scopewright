# sw_adc

Analog-to-digital converter channels as series tracks.

Layer `domain`.

- `channels` reads what channels a converter has (ADC-1).
- `converter` finds the converter of a device and serves its channels as properties a host observes.
- `polling` reads a channel again and again, as often as asked.
- `tracks` is the API the recorded channels are described with: a converter's own API states no unit per channel.
