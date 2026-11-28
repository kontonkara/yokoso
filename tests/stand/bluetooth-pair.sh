# The Bluetooth page over the stand's BlueZ: a paired device connected,
# with its battery; one nearby found while the page shows, paired on the
# code confirmed, then trusted and connected; forgotten; the adapter off.
page() { "$binary" msg control bluetooth | jq -c "$1"; }
ask() { "$binary" msg control bluetooth "$@" >/dev/null || fail "control bluetooth $* was refused"; }
# Waits until the page's `$1` is `$2`.
until_is() {
	for _ in $(seq 50); do
		[ "$(page "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(page "$1"), not $2: $3"
}
until_is .state '"up"' "BlueZ on the stand is not read"
until_is '.paired | map(.name)' '["zyxw-phones"]' "the paired device is not listed"
until_is .tile '{"line":"On","on":true,"pending":false}' "the tile with the adapter on"
until_is .paired[0].line '"Not connected"' "a paired device's line"
# Connected: its battery comes with it, and the tile names it.
ask connect AA:00:00:00:00:01
until_is .paired[0].line '"Connected, battery 80%"' "the device was not connected"
until_is .tile.line '"zyxw-phones"' "the tile does not name what is connected"
# Devices nearby are looked for only while the page shows.
bz AddNearby 'sa{sv}' AA:00:00:00:00:02 2 Name s zyxw-mouse Icon s input-mouse >/dev/null
until_is .nearby '[]' "devices nearby listed while the page does not show"
ask discover on
until_is .discovering true "no looking for devices while the page shows"
until_is '.nearby | map(.name)' '["zyxw-mouse"]' "the device nearby is not found"
# Paired: the code to confirm is asked on the page, and on its yes the
# device is paired, trusted and connected.
bz Pairing ss confirm 123456 >/dev/null
ask pair AA:00:00:00:00:02
until_is .prompt.code '"123456"' "the code to confirm is not asked"
until_is .prompt.question '"Is this the code zyxw-mouse shows?"' "the question"
ask confirm yes
until_is .prompt null "the question stays after its answer"
until_is '.paired | map([.name, .trusted, .connected])' '[["zyxw-mouse",true,true],["zyxw-phones",false,true]]' "the device was not paired, trusted and connected"
until_is .tile.line '"2 devices"' "the tile with two connected"
ask discover off
until_is .discovering false "looking for devices goes on after the page"
# Forgotten: gone from the list.
ask forget AA:00:00:00:00:02
until_is '.paired | map(.name)' '["zyxw-phones"]' "the device was not forgotten"
# Off: the tile says so.
ask power off
until_is .tile '{"line":"Off","on":false,"pending":false}' "the tile with the adapter off"
until_is .paired[0].connected false "a device connected with the adapter off"
