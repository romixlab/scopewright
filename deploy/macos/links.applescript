-- Hands a scopewright: address that macOS opens to Scopewright (PLAT-86). macOS gives an address to an app as an event and
-- not as an argument, so this small app, which register-links.sh builds, passes it on: one quoted word, and nothing else.

on open location link
	if link does not start with "scopewright:" then return
	set program to do shell script "cat " & quoted form of POSIX path of (path to resource "program")
	do shell script quoted form of program & " " & quoted form of link & " >/dev/null 2>&1 &"
end open location
