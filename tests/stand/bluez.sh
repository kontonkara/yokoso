# The stand's BlueZ, driven by busctl alone: devices listed as the object
# manager lists them, connected, paired through a test's agent, found by
# discovery, and all disconnected with the adapter powered off.
dev=/org/bluez/hci0/dev_AA_00_00_00_00_01
other=/org/bluez/hci0/dev_AA_00_00_00_00_02
objects() { busctl --user --json=short call org.bluez / org.freedesktop.DBus.ObjectManager GetManagedObjects | jq -c "$1"; }
prop() { busctl --user get-property org.bluez "$1" "$2" "$3" | cut -d' ' -f2-; }
# Waits up to two seconds for `$1` on the managed objects to be `$2`.
until_lists() {
	for _ in $(seq 20); do
		[ "$(objects "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(objects "$1"), not $2"
}
bz AddDevice 'sa{sv}' AA:00:00:00:00:01 3 Name s zyxw-phones Paired b true Percentage y 80 >/dev/null
until_lists '.data[0] | with_entries(select(.value | has("org.bluez.Device1") or has("org.bluez.Adapter1"))) | keys' '["/org/bluez/hci0","'$dev'"]'
until_lists '.data[0]["/org/bluez"] | has("org.bluez.AgentManager1")' true
until_lists ".data[0][\"$dev\"][\"org.bluez.Device1\"] | [.Name.data, .Alias.data, .Paired.data, .Connected.data]" '["zyxw-phones","zyxw-phones",true,false]'
until_lists '.data[0]["/org/bluez/hci0"]["org.bluez.Adapter1"].Powered.data' true
# Connect takes a moment, and says Connected changed: its battery comes
# with it.
timeout 3 busctl --user --json=short wait org.bluez "$dev" org.freedesktop.DBus.Properties PropertiesChanged >"$out/signal.json" &
waiter=$!
own "$waiter"
sleep 0.2
busctl --user call org.bluez "$dev" org.bluez.Device1 Connect || fail "Connect failed"
wait "$waiter" || fail "no PropertiesChanged after Connect"
[ "$(jq -c '.data | [.[0], .[1].Connected.data]' "$out/signal.json")" = '["org.bluez.Device1",true]' ] || fail "the signal says $(cat "$out/signal.json")"
[ "$(prop "$dev" org.bluez.Device1 Connected)" = true ] || fail "not connected after Connect"
[ "$(prop "$dev" org.bluez.Battery1 Percentage)" = 80 ] || fail "no battery while connected"
# A Connect told to fail fails, as BlueZ's does.
bz Connecting s fail
if busctl --user call org.bluez "$dev" org.bluez.Device1 Connect 2>"$out/error.txt"; then
	fail "a Connect told to fail did not"
fi
grep -q br-connection-create-socket "$out/error.txt" || fail "the failed Connect says $(cat "$out/error.txt")"
bz Connecting s works
# Discovery finds a device nearby, in a second or so, and stops when told.
bz AddNearby 'sa{sv}' AA:00:00:00:00:02 2 Name s zyxw-mouse Icon s input-mouse
busctl --user call org.bluez /org/bluez/hci0 org.bluez.Adapter1 SetDiscoveryFilter 'a{sv}' 1 Transport s le
busctl --user call org.bluez /org/bluez/hci0 org.bluez.Adapter1 StartDiscovery || fail "StartDiscovery failed"
[ "$(prop /org/bluez/hci0 org.bluez.Adapter1 Discovering)" = true ] || fail "not discovering"
until_lists ".data[0][\"$other\"][\"org.bluez.Device1\"] | [.Alias.data, .Paired.data]" '["zyxw-mouse",false]'
busctl --user call org.bluez /org/bluez/hci0 org.bluez.Adapter1 StopDiscovery || fail "StopDiscovery failed"
[ "$(prop /org/bluez/hci0 org.bluez.Adapter1 Discovering)" = false ] || fail "still discovering"
# Pairing asks the agent to confirm the passkey, and pairs on its yes.
agent yes
bz Pairing ss confirm 123456
busctl --user call org.bluez "$other" org.bluez.Device1 Pair || fail "Pair failed with an agent that says yes"
grep -q '^RequestConfirmation dev_AA_00_00_00_00_02 123456 -> yes$' "$out/agent.log" || fail "the agent was not asked: $(cat "$out/agent.log")"
[ "$(prop "$other" org.bluez.Device1 Paired)" = true ] || fail "not paired after Pair"
[ "$(prop "$other" org.bluez.Device1 Bonded)" = true ] || fail "not bonded after Pair"
# An agent that says no: the pairing is rejected, nothing changes.
busctl --user call org.bluez /org/bluez/hci0 org.bluez.Adapter1 RemoveDevice o "$other"
bz AddDevice 'sa{sv}' AA:00:00:00:00:02 1 Name s zyxw-mouse >/dev/null
agent no
bz Pairing ss confirm 654321
if busctl --user call org.bluez "$other" org.bluez.Device1 Pair 2>"$out/error.txt"; then
	fail "paired with an agent that says no"
fi
grep -q 'Authentication Rejected' "$out/error.txt" || fail "the rejected Pair says $(cat "$out/error.txt")"
grep -q '^RequestConfirmation dev_AA_00_00_00_00_02 654321 -> no$' "$out/agent.log" || fail "the second agent was not asked: $(cat "$out/agent.log")"
[ "$(prop "$other" org.bluez.Device1 Paired)" = false ] || fail "paired after a rejection"
# Power off: every device disconnected, and Connect refused until it is on.
busctl --user call org.bluez "$other" org.bluez.Device1 Connect || fail "Connect of the second failed"
busctl --user set-property org.bluez /org/bluez/hci0 org.bluez.Adapter1 Powered b false
until_lists "[.data[0][\"$dev\", \"$other\"][\"org.bluez.Device1\"].Connected.data]" '[false,false]'
until_lists '.data[0]["/org/bluez/hci0"]["org.bluez.Adapter1"].Powered.data' false
until_lists ".data[0][\"$dev\"] | has(\"org.bluez.Battery1\")" false
if busctl --user call org.bluez "$dev" org.bluez.Device1 Connect 2>/dev/null; then
	fail "connected with the adapter off"
fi
bz Power b true
until_lists '.data[0]["/org/bluez/hci0"]["org.bluez.Adapter1"].Powered.data' true
# What was asked, written down in order.
bz Calls | grep -q 'Adapter1.SetDiscoveryFilter Transport=' || fail "the filter was not written down: $(bz Calls)"
bz Calls | grep -q 'Adapter1.Set Powered false' || fail "power off was not written down: $(bz Calls)"
# A PIN asked of the agent pairs only when it is the one told.
third=/org/bluez/hci0/dev_AA_00_00_00_00_03
bz AddDevice 'sa{sv}' AA:00:00:00:00:03 1 Name s zyxw-keyboard >/dev/null
agent yes 1234
bz Pairing ss pin 0000
if busctl --user call org.bluez "$third" org.bluez.Device1 Pair 2>"$out/error.txt"; then
	fail "paired with the wrong PIN"
fi
grep -q 'Authentication Failed' "$out/error.txt" || fail "the wrong PIN says $(cat "$out/error.txt")"
bz Pairing ss pin 1234
busctl --user call org.bluez "$third" org.bluez.Device1 Pair || fail "Pair failed with the right PIN"
grep -q '^RequestPinCode dev_AA_00_00_00_00_03 1234 -> yes$' "$out/agent.log" || fail "no PIN asked: $(cat "$out/agent.log")"
[ "$(prop "$third" org.bluez.Device1 Paired)" = true ] || fail "not paired with the right PIN"
# A pairing under way stops at CancelPairing, and the agent hears it.
busctl --user call org.bluez /org/bluez/hci0 org.bluez.Adapter1 RemoveDevice o "$third"
bz AddDevice 'sa{sv}' AA:00:00:00:00:03 1 Name s zyxw-keyboard >/dev/null
if busctl --user call org.bluez "$third" org.bluez.Device1 CancelPairing 2>/dev/null; then
	fail "a pairing cancelled where there was none"
fi
busctl --user call org.bluez "$third" org.bluez.Device1 Pair 2>"$out/error.txt" &
pairing=$!
own "$pairing"
# Asked again until the pairing is there to stop: it takes 0.2 s.
cancelled=
for _ in $(seq 10); do
	if busctl --user call org.bluez "$third" org.bluez.Device1 CancelPairing 2>/dev/null; then
		cancelled=1
		break
	fi
	sleep 0.02
done
[ -n "$cancelled" ] || fail "CancelPairing failed"
if wait "$pairing"; then
	fail "a cancelled pairing paired"
fi
grep -q 'Authentication Canceled' "$out/error.txt" || fail "the cancelled Pair says $(cat "$out/error.txt")"
grep -q '^Cancel$' "$out/agent.log" || fail "the agent did not hear the cancel"
# A device asking for a service: the agent's answer.
[ "$(bz Authorize ss AA:00:00:00:00:01 0000110b-0000-1000-8000-00805f9b34fb)" = 's "yes"' ] || fail "Authorize answers $(bz Authorize ss AA:00:00:00:00:01 0000110b-0000-1000-8000-00805f9b34fb)"
grep -q '^AuthorizeService dev_AA_00_00_00_00_01 0000110b' "$out/agent.log" || fail "the agent was not asked to authorize"
