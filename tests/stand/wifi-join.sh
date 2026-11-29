# Networks joined on the stand's network manager by the Wi-Fi page's words:
# an open one, a secured one whose password is asked for again when the one
# given is wrong, one forgotten, the VPN up and down, the radio off and on.
wifi() { "$binary" msg control wifi "$@"; }
stand() { busctl --user call org.freedesktop.NetworkManager /stand stand.Network "$@" >/dev/null; }
# Waits up to five seconds for `jq-filter` on the page to say `want`.
until_says() {
	for _ in $(seq 50); do
		[ "$(wifi list | jq -c "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(wifi list | jq -c "$1"), not $2: $3"
}
net() { printf '.networks | map(select(.ssid == "%s")) | .[0]' "$1"; }
until_says .known true "NetworkManager never answered"
until_says "[.networks[].ssid] | sort" '["Stand","zyxw Cafe","zyxw Home"]' "the networks in reach, one each"
until_says "$(net Stand) | [.active, .security]" '[true,"open"]' "the one it is on"
until_says "$(net 'zyxw Home') | .security" '"personal"' "a secured one"
until_says '[.vpns[] | [.name, .up]]' '[["zyxw office",false]]' "the saved VPN"
# An open one, new: joined, and saved.
wifi connect "zyxw Cafe" >/dev/null
until_says "$(net 'zyxw Cafe') | [.active, .saved]" '[true,true]' "an open network was not joined"
until_says .trying null "a try that got there is not over"
# A secured one with the wrong password: asked again, by the agent.
stand Password ss "zyxw Home" zyxw-secret
wifi connect "zyxw Home" zyxwWrong12 >/dev/null
until_says .trying '{"ssid":"zyxw Home","step":"wrong-password","why":"Wrong password"}' "a wrong password not asked again"
# The right one, given where it is asked for.
wifi connect "zyxw Home" zyxw-secret >/dev/null
until_says "$(net 'zyxw Home') | .active" true "the right password did not join"
until_says .trying null "a try that got there is not over"
if wifi list | grep -q zyxw-secret; then fail "a password in the answer"; fi
if log | grep -q zyxw-secret; then fail "a password in the log"; fi
# Forgotten: no longer saved.
wifi forget "zyxw Cafe" >/dev/null
until_says "$(net 'zyxw Cafe') | .saved" false "a forgotten network still saved"
# Left.
wifi disconnect >/dev/null
until_says '[.networks[] | select(.active)] | length' 0 "still on a network after leaving"
# The VPN up and down.
wifi vpn "zyxw office" on >/dev/null
until_says '.vpns[0].up' true "the VPN did not come up"
wifi vpn "zyxw office" off >/dev/null
until_says '.vpns[0].up' false "the VPN did not go down"
# The radio off and on.
wifi disable >/dev/null
until_says .enabled false "the Wi-Fi was not turned off"
wifi enable >/dev/null
until_says .enabled true "the Wi-Fi was not turned on"
