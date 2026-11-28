# Bluetooth with no BlueZ on the stand's bus: the page says so, its tile is
# off and switches nothing, and nothing asked of it is kept for later.
page() { "$binary" msg control bluetooth | jq -c "$1"; }
# Waits until the page's `$1` is `$2`.
until_is() {
	for _ in $(seq 50); do
		[ "$(page "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(page "$1"), not $2: $3"
}
until_is .state '"absent"' "no BlueZ is not said"
until_is .tile '{"line":"Not available","on":false,"pending":false}' "the tile with no BlueZ"
until_is .devices '[]' "devices with no BlueZ"
if "$binary" msg control bluetooth power on >/dev/null 2>&1; then
	fail "the adapter was switched on with no BlueZ"
fi
until_is .tile.pending false "a switch with no BlueZ is waited for"
if "$binary" msg control bluetooth connect AA:00:00:00:00:01 >/dev/null 2>&1; then
	fail "a device that is not there was connected"
fi
if "$binary" msg control bluetooth dance >/dev/null 2>&1; then
	fail "words that ask nothing were taken"
fi
# Discovery as if the page showed asks nothing of a BlueZ not there.
until_is '.shown' false "the page is not shown at the start"
"$binary" msg control bluetooth discover on >/dev/null || fail "discover on was refused"
until_is '[.shown, .discovering]' '[true,false]' "discovery with no BlueZ"
"$binary" msg control bluetooth discover off >/dev/null || fail "discover off was refused"
