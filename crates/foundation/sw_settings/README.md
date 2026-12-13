# sw_settings

Typed app settings, saved and loaded so that old files keep loading.

Layer `foundation`. `Settings` holds one part per area, each field with its default and doc line: today `mcp`, the
local socket's switch and the limits of a tool call. `tool` hands them to vhrd_cli's `vc_settings`, which merges the
defaults, the system, user and project files `scopewright.toml`, the `SCOPEWRIGHT_*` variables and the flags, and
names the origin of every value (PLAT-18).
