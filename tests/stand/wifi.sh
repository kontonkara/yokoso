# The Wi-Fi page by words, against the stand's network manager: it answers
# with what it knows, a network not in reach fails with why, a try given up
# is gone, and a word it doesn't know is turned down. Nothing of it draws.
wifi() { "$binary" msg control wifi "$@"; }
# Waits up to three seconds for `jq-filter` on the page to say `want`.
until_says() {
	for _ in $(seq 30); do
		[ "$(wifi list | jq -c "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(wifi list | jq -c "$1"), not $2"
}
sleep 0.5
# Unasked, it has read nothing; the first word makes it look.
[ "$(wifi list | jq -c .watching)" = true ] || fail "asked, and not looking"
until_says .known true
wifi list | jq -e '.networks | type == "array"' >/dev/null || fail "no list of networks"
wifi list | jq -e '.vpns | type == "array"' >/dev/null || fail "no list of VPNs"
# A network nobody announces can't be joined, and the page says so.
wifi connect zyxwNowhere >/dev/null
until_says .trying.ssid '"zyxwNowhere"'
until_says .trying.step '"failed"'
[ "$(wifi list | jq -r .trying.why)" != null ] || fail "failed, and no word why"
wifi cancel >/dev/null
until_says .trying null
# A password typed is never told back.
wifi connect zyxwNowhere zyxwSecret12 >/dev/null
until_says .trying.step '"failed"'
if wifi list | grep -q zyxwSecret12; then fail "a password in the answer"; fi
if log | grep -q zyxwSecret12; then fail "a password in the log"; fi
wifi cancel >/dev/null
until_says .trying null
if wifi bogus >/dev/null 2>&1; then fail "a word it doesn't know, taken"; fi
if wifi connect >/dev/null 2>&1; then fail "connect with no network named, taken"; fi
# At rest the page's thread wakes nothing: no frame drawn for it.
clear_of_minute
sleep 0.5
frames=$("$binary" msg stats | jq .frames)
wifi list >/dev/null
sleep 0.5
[ "$("$binary" msg stats | jq .frames)" = "$frames" ] || fail "the Wi-Fi asked by words, and something drew"
