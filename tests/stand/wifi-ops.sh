# Wi-Fi as the control center will drive it, against the stand's network
# manager, by busctl alone: the networks in reach and a scan, an open one
# joined, a secured one with its passphrase given and with an agent asked
# for it, a wrong one and a refused one failing as the manager fails them,
# one forgotten, a VPN up and down, and the radio off and on again.
fake_nm=$(dirname "$binary")/examples/fake_nm
R=/org/freedesktop/NetworkManager
D=$R/Devices/1
N=org.freedesktop.NetworkManager
W=$N.Device.Wireless
call() { busctl --user call $N "$@"; }
get() { busctl --user get-property $N "$@"; }
stand() { call /stand stand.Network "$@"; }
# Waits up to three seconds for a property to read `want`.
until_reads() {
	for _ in $(seq 30); do
		[ "$(get "$1" "$2" "$3")" = "$4" ] && return 0
		sleep 0.1
	done
	fail "$1 $3 reads $(get "$1" "$2" "$3"), not $4"
}
# Signals since the mark.
mark() { mark=$(wc -l <"$out/bus.json"); }
since() { tail -n +$((mark + 1)) "$out/bus.json"; }
# Waits up to three seconds for a signal `member` of `face` whose data
# makes the jq test `test` true.
until_signal() {
	for _ in $(seq 30); do
		since | jq -e -s "any(.[]; .interface == \"$1\" and .member == \"$2\" and (.payload.data | $3))" >/dev/null 2>&1 && return 0
		sleep 0.1
	done
	fail "no $2 from $1 where $3; got: $(since | jq -c -s "[.[] | select(.member == \"$2\") | .payload.data]")"
}
device_went() { until_signal $N.Device StateChanged "$1"; }
# The path in a reply that has one: the `n`th.
nth() { tr -d '"' | awk -v n="$1" '{ print $(n + 1) }'; }
until_reads $D $N.Device State "u 100"

# Three networks in reach, named in bytes, by how they are protected.
[ "$(call $D $W GetAllAccessPoints | awk '{ print $2 }')" = 3 ] || fail "not three points: $(call $D $W GetAllAccessPoints)"
[ "$(get $R/AccessPoint/2 $N.AccessPoint Ssid)" = "ay 9 122 121 120 119 32 72 111 109 101" ] || fail "the ssid: $(get $R/AccessPoint/2 $N.AccessPoint Ssid)"
[ "$(get $R/AccessPoint/2 $N.AccessPoint RsnFlags)" = "u 392" ] || fail "wpa2 flags: $(get $R/AccessPoint/2 $N.AccessPoint RsnFlags)"
[ "$(get $R/AccessPoint/3 $N.AccessPoint Flags)" = "u 0" ] || fail "the open one is protected"
[ "$(get $D $N.Device State)" = "u 100" ] || fail "the device is not up at first"

# A scan takes a moment, then says when it ended.
[ "$(get $D $W LastScan)" = "x -1" ] || fail "scanned before asked"
call $D $W RequestScan a{sv} 0
[ "$(get $D $W LastScan)" = "x -1" ] || fail "the scan was over at once"
for _ in $(seq 30); do
	[ "$(get $D $W LastScan)" != "x -1" ] && break
	sleep 0.1
done
[ "$(get $D $W LastScan)" != "x -1" ] || fail "the scan never ended"

# A point comes into reach and goes, with the signals for it.
mark
lab=$(stand AddPoint sys "zyxw Lab" 50 wpa2 | nth 1)
until_signal $W AccessPointAdded ". == [\"$lab\"]"
[ "$(call $D $W GetAllAccessPoints | awk '{ print $2 }')" = 4 ] || fail "the new point is not seen"
stand PointStrength sy "zyxw Lab" 20
until_reads "$lab" $N.AccessPoint Strength "y 20"

# An open network joined: the one before goes, this one comes up.
mark
reply=$(call $R $N AddAndActivateConnection a{sa{sv}}oo 0 $D $R/AccessPoint/3)
cafe=$(echo "$reply" | nth 1)
up=$(echo "$reply" | nth 2)
until_reads $D $N.Device State "u 100"
until_reads $R $N PrimaryConnection "o \"$up\""
until_reads $D $W ActiveAccessPoint "o \"$R/AccessPoint/3\""
[ "$(get "$up" $N.Connection.Active Id)" = 's "zyxw Cafe"' ] || fail "its name: $(get "$up" $N.Connection.Active Id)"
device_went '.[0] == 70'
[ "$(get $R $N ActiveConnections | awk '{ print $2 }')" = 1 ] || fail "the one before is still up: $(get $R $N ActiveConnections)"

# A secured one with its passphrase given: kept as a secret, apart from
# what anyone may read.
stand Password ss "zyxw Home" zyxw-secret
reply=$(call $R $N AddAndActivateConnection a{sa{sv}}oo 1 802-11-wireless-security 1 psk s zyxw-secret $D $R/AccessPoint/2)
home=$(echo "$reply" | nth 1)
until_reads $D $W ActiveAccessPoint "o \"$R/AccessPoint/2\""
until_reads $D $N.Device State "u 100"
call "$home" $N.Settings.Connection GetSettings | grep -q '"key-mgmt" s "wpa-psk"' || fail "no key management: $(call "$home" $N.Settings.Connection GetSettings)"
if call "$home" $N.Settings.Connection GetSettings | grep -q zyxw-secret; then fail "the passphrase among the settings"; fi
call "$home" $N.Settings.Connection GetSecrets s 802-11-wireless-security | grep -q '"psk" s "zyxw-secret"' || fail "the secret not kept"

# An agent of the test's own, answering in turn the passphrases it is
# given, in place of the shell's: the last registered is the one asked.
agent() {
	"$fake_nm" agent "$@" >"$out/agent.log" 2>&1 &
	own $!
	for _ in $(seq 30); do
		grep -q registered "$out/agent.log" && break
		sleep 0.1
	done
	grep -q registered "$out/agent.log" || fail "the agent did not register: $(cat "$out/agent.log")"
}

# A wrong one, and an agent that has none to give: the manager asks for a
# new one, then fails for want of secrets.
agent
stand Password ss "zyxw Lab" right-pass-1
mark
reply=$(call $R $N AddAndActivateConnection a{sa{sv}}oo 1 802-11-wireless-security 1 psk s wrong-pass-1 $D "$lab")
labsaved=$(echo "$reply" | nth 1)
labup=$(echo "$reply" | nth 2)
device_went '. == [120, 60, 7]'
until_reads $D $N.Device State "u 30"
until_signal $N.Connection.Active StateChanged '. == [4, 9]'
if get $R $N ActiveConnections | grep -q "$labup"; then fail "a failed connection left up"; fi
[ "$(since | jq -s '[.[] | select(.interface == "'$N.Device'" and .member == "StateChanged" and .payload.data[0] == 60)] | length')" = 1 ] || fail "not asked anew once"

# With an agent: asked twice for a new one, wrong then right, and up.
agent wrong-pass-2 right-pass-1
mark
call $R $N ActivateConnection ooo "$labsaved" $D / >/dev/null
until_reads $D $W ActiveAccessPoint "o \"$lab\""
until_reads $D $N.Device State "u 100"
[ "$(grep -c "asked $labsaved 802-11-wireless-security 3" "$out/agent.log")" = 2 ] || fail "the agent not asked twice for a new one: $(cat "$out/agent.log")"
call "$labsaved" $N.Settings.Connection GetSecrets s 802-11-wireless-security | grep -q '"psk" s "right-pass-1"' || fail "the right one not kept"

# Forgotten while up: down, and gone from the list.
mark
call "$labsaved" $N.Settings.Connection Delete
until_signal $N.Settings ConnectionRemoved ". == [\"$labsaved\"]"
until_reads $D $N.Device State "u 30"
until_reads $R $N PrimaryConnection 'o "/"'
if call $R/Settings $N.Settings ListConnections | grep -q "$labsaved"; then fail "forgotten, and still listed"; fi

# A secret the agent refuses: failed for want of secrets.
den=$(stand AddPoint sys "zyxw Den" 40 wpa3 | nth 1)
mark
call $R $N AddAndActivateConnection a{sa{sv}}oo 0 $D "$den" >/dev/null
device_went '. == [120, 60, 7]'
grep -q "802-11-wireless-security 1" "$out/agent.log" || fail "the agent not asked: $(cat "$out/agent.log")"

# The next activation made to fail, as the stand says.
stand FailNext u 8
mark
call $R $N ActivateConnection ooo "$cafe" $D / >/dev/null
device_went '. == [120, 50, 8]'
until_reads $D $N.Device State "u 30"

# The VPN, up and down.
vpn=""
for path in $(call $R/Settings $N.Settings ListConnections | tr -d '"' | cut -d' ' -f3-); do
	call "$path" $N.Settings.Connection GetSettings | grep -q '"zyxw office"' && vpn=$path
done
[ -n "$vpn" ] || fail "no VPN saved"
tunnel=$(call $R $N ActivateConnection ooo "$vpn" / / | nth 1)
until_reads "$tunnel" $N.Connection.Active State "u 2"
[ "$(get "$tunnel" $N.Connection.Active Vpn)" = "b true" ] || fail "not a VPN"
[ "$(get "$tunnel" $N.VPN.Connection VpnState)" = "u 5" ] || fail "its VPN state: $(get "$tunnel" $N.VPN.Connection VpnState)"
call $R $N DeactivateConnection o "$tunnel"
for _ in $(seq 30); do
	get $R $N ActiveConnections | grep -q "$tunnel" || break
	sleep 0.1
done
if get $R $N ActiveConnections | grep -q "$tunnel"; then fail "the VPN still up"; fi

# Up on a network the bar follows, then the radio off: nothing seen, no
# scan; on again, the last network used comes back by itself.
call $R $N ActivateConnection ooo "$home" $D / >/dev/null
until_reads $D $N.Device State "u 100"
for _ in $(seq 30); do
	[ "$("$binary" msg dump | jq -r .network.name)" = "zyxw Home" ] && break
	sleep 0.1
done
[ "$("$binary" msg dump | jq -r .network.name)" = "zyxw Home" ] || fail "the bar does not follow: $("$binary" msg dump | jq -c .network)"
shot home
busctl --user set-property $N $R $N WirelessEnabled b false
until_reads $D $N.Device State "u 20"
[ "$(call $D $W GetAllAccessPoints)" = "ao 0" ] || fail "points seen with Wi-Fi off"
if call $D $W RequestScan a{sv} 0 2>/dev/null; then fail "a scan with Wi-Fi off"; fi
busctl --user set-property $N $R $N WirelessEnabled b true
until_reads $D $N.Device State "u 100"
until_reads $D $W ActiveAccessPoint "o \"$R/AccessPoint/2\""

# What was asked, in order of asking.
stand Calls | grep -q '"Register zyxw.stand.agent"' || fail "the agent's registration not recorded: $(stand Calls)"
stand Calls | grep -q '"WirelessEnabled false"' || fail "the radio not recorded"
