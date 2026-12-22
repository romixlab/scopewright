# sw_portwright

Portwright's own functions: power switches and power cycle, the meter, plug, SBU and hub state, button and switch
events, USB Power Delivery offers.

Layer `domain`. Each module is the model of one panel, a `sw_tree::live::Model`; `words` says the dongle's refusals as
text. [docs/wave.md](../../../docs/wave.md) says which module belongs to which feature.
