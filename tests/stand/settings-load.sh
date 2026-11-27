# The settings window at 1.25, as crisp and where it should be; a change to
# config.toml while it is open shows in it at once, not as one of its own;
# opened and closed fifty times from the shell, the shell's memory stays.
. "${script%/*}/settings.inc"
page() { "$binary" msg --settings dump 2>/dev/null | jq -r .page; }
open_one() {
	"$binary" msg settings "$1" >/dev/null
	for _ in $(seq 50); do
		[ "$(page)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the window did not open at $1"
}
close_one() {
	pid=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')
	[ -n "$pid" ] || fail "no window to close"
	kill "$pid"
	for _ in $(seq 50); do
		kill -0 "$pid" 2>/dev/null || return 0
		sleep 0.1
	done
	fail "the window did not close"
}
sleep 0.3

# At 1.25: its buffer at that scale, and it says so.
niri msg output winit scale 1.25
sleep 0.3
open_one bar
own "$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')"
sleep 0.5
shot scaled
"$binary" msg --settings dump >/dev/null || fail "no answer at 1.25"

# config.toml changed while it is open: there at once, as the config's.
printf '[bar]\nheight = 30\n' >"$conf/config.toml"
sleep 0.6
[ "$(dump "bar.height == 30")" = true ] || fail "the window shows the height as $(dump bar.height)"
[ "$(dump changed)" = 0 ] || fail "the config's own change counts as changed here"
rm "$conf/config.toml"
niri msg output winit scale 1
sleep 0.3
close_one

# Fifty times, opened and closed: the shell's memory stays.
open_one bar
close_one
before=$(rss)
for _ in $(seq 50); do
	open_one about
	close_one
done
sleep 1
after=$(rss)
echo "memory: $before KiB, then $after KiB after 50 windows"
[ $((after - before)) -lt 4096 ] || fail "the shell's memory grew by $((after - before)) KiB"
