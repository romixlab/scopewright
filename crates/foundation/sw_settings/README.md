# sw_settings

Typed app settings, saved and loaded so that old files keep loading.

Layer `foundation`. `Settings` holds one part per area, each field with its default: today `mcp`, the local socket's
switch and the limits of a tool call. The app builds the defaults and hands each part to the crate it configures.

Files and the environment are not read yet (PLAT-18).
