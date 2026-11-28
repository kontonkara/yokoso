# The power profile, as the stand's power-profiles-daemon has it: read at
# the start, set by name and as the next one, and followed when it is set
# from elsewhere, held back or held by an application.
page() { "$binary" msg control power | jq -c "$1"; }
daemon() { busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles "$@" >/dev/null; }
has() { busctl --user get-property org.freedesktop.UPower.PowerProfiles /org/freedesktop/UPower/PowerProfiles org.freedesktop.UPower.PowerProfiles ActiveProfile | cut -d'"' -f2; }
# Waits until the page's `$1` is `$2`.
until_is() {
	for _ in $(seq 50); do
		[ "$(page "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(page "$1"), not $2: $3"
}
until_is .profile '"balanced"' "the profile the daemon starts with is not read"
until_is .profiles '["power-saver","balanced","performance"]' "the profiles there are"
until_is .tile.line '"Balanced"' "the tile does not say the profile"
# Set by name: the daemon has it, and the shell hears it back.
said=$("$binary" msg control power profile performance) || fail "a profile was not taken by name"
# Until the daemon says it has it, it is the one asked for, and waited for.
[ "$(echo "$said" | jq -c '[.asked, .tile.line, .tile.pending]')" = '["performance","Performance",true]' ] || fail "the profile asked for is not waited for: $said"
until_is .asked null "the profile asked for is waited for still"
until_is .profile '"performance"' "the profile asked for is not the one in use"
[ "$(has)" = performance ] || fail "the daemon has $(has), not the profile asked for"
grep -q '^set performance$' "$out/fake_profiles.log" || fail "the daemon was not asked for the profile"
# The next one, around from the last to the first.
"$binary" msg control power cycle >/dev/null || fail "the next profile was not taken"
until_is .profile '"power-saver"' "after performance comes the saver"
[ "$(has)" = power-saver ] || fail "the daemon has $(has) after a cycle"
# What it answers is what the page says.
[ "$("$binary" msg control power | jq -c .profile)" = '"power-saver"' ] || fail "msg control power answers $("$binary" msg control power)"
# A name that is no profile is refused, and nothing changes.
if "$binary" msg control power profile zyxw >/dev/null 2>&1; then
	fail "a profile that does not exist was taken"
fi
[ "$(has)" = power-saver ] || fail "a refused profile changed the daemon's to $(has)"
# Set from elsewhere: followed.
daemon Active s performance
until_is .profile '"performance"' "a profile set elsewhere is not followed"
until_is .why null "nothing holds it back yet"
# Performance held back says why.
daemon Degraded s high-operating-temperature
until_is .degraded '"high-operating-temperature"' "performance held back is not heard"
until_is .why '"Held back: it is hot"' "why it is held back"
daemon Degraded s ""
until_is .why null "no longer held back"
# An application holding a profile is named.
daemon Hold ss power-saver zyxw.Player
until_is .profile '"power-saver"' "a held profile is not the one in use"
until_is .why '"Held by zyxw.Player"' "who holds it"
daemon Release
until_is .holds '[]' "a hold released is still there"
# No battery on the stand: none is made up.
until_is .battery null "a battery from nowhere"
# The daemon gone: not available, and asking says so.
kill "$fake_pid"
for _ in $(seq 50); do
	busctl --user status org.freedesktop.UPower.PowerProfiles >/dev/null 2>&1 || break
	sleep 0.1
done
until_is .tile.line '"Not available"' "the daemon gone is not noticed"
if "$binary" msg control power cycle >/dev/null 2>&1; then
	fail "a profile was taken with no daemon to take it"
fi
# And back, under its older name: found again.
"$fake_profiles" --legacy >"$out/fake_profiles_legacy.log" 2>&1 &
own $!
until_is .profile '"balanced"' "the daemon under its older name is not found"
"$binary" msg control power profile performance >/dev/null || fail "a profile was not taken under the older name"
until_is .profile '"performance"' "the profile asked of the older name is not the one in use"
grep -q '^set performance$' "$out/fake_profiles_legacy.log" || fail "the older name was not asked for the profile"
