# The power profile's part on the bar: there with the daemon, the next
# profile on a click, a step on the wheel; the OSD names a profile the
# daemon moves to, though not the one it starts with; gone with the daemon.
dump() { "$binary" msg dump; }
page() { "$binary" msg control power | jq -r "$1"; }
part() { dump | jq -c '.bars[0].power'; }
daemon() { busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles "$@" >/dev/null; }
until_is() {
	for _ in $(seq 50); do
		[ "$(page "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(page "$1"), not $2: $3"
}
until_is .profile balanced "the profile the daemon starts with is not read"
for _ in $(seq 30); do
	[ "$(part)" != null ] && break
	sleep 0.1
done
rect=$(part)
[ "$rect" != null ] || fail "no part for the power profile on the bar"
[ "$(dump | jq -c '.osd')" = null ] || fail "the OSD named the profile the daemon starts with: $(dump | jq -c '.osd')"
x=$(echo "$rect" | jq '.[0] + .[2] / 2 + 8 | floor')
y=$(echo "$rect" | jq '.[1] + .[3] / 2 + 8 | floor')
# A click: the next one, and the OSD names it.
move "$x" "$y"
click
until_is .profile performance "a click on the part does not take the next profile"
grep -q '^set performance$' "$out/fake_profiles.log" || fail "the daemon was not asked for the next profile"
for _ in $(seq 30); do
	dump | jq -r '.osd.shows // ""' | grep -q 'Performance' && break
	sleep 0.1
done
dump | jq -r '.osd.shows // ""' | grep -q 'Performance' || fail "the OSD does not name the profile: $(dump | jq -c '.osd')"
shot clicked
# The wheel down, one step: balanced, then the saver.
wlrctl pointer scroll 40 0
until_is .profile balanced "the wheel down does not step down"
wlrctl pointer scroll 40 0
until_is .profile power-saver "the wheel down does not step down again"
# Set from elsewhere: the OSD names it.
daemon Active s balanced
for _ in $(seq 30); do
	dump | jq -r '.osd.shows // ""' | grep -q 'Balanced' && break
	sleep 0.1
done
dump | jq -r '.osd.shows // ""' | grep -q 'Balanced' || fail "a profile set elsewhere is not named: $(dump | jq -c '.osd')"
# The daemon gone: the part with it.
kill "$fake_pid"
for _ in $(seq 50); do
	[ "$(part)" = null ] && break
	sleep 0.1
done
[ "$(part)" = null ] || fail "the part stays with no daemon"
