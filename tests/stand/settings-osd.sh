# The OSD page: what it shows and for how long, written to overrides.toml
# and taken by the shell at once; a pill on a press shows what it would.
conf=$XDG_CONFIG_HOME/yokoso
dump() { "$binary" msg --settings dump | jq -r ".$1"; }
bar() { "$binary" msg dump | jq -r ".$1"; }
at() { # the middle of a thing in the window, on the screen
	read -r wx wy <<EOT2
$(niri msg -j windows | jq -r '.[] | select(.app_id == "yokoso-settings") | .layout.tile_pos_in_workspace_view | "\(.[0] | floor) \(.[1] | floor)"')
EOT2
	"$binary" msg --settings dump | jq -r ".rects[\"$1\"] | \"\\($wx + .[0] + .[2] * ${2:-0.5} | floor) \\($wy + .[1] + .[3] / 2 | floor)\""
}
press() {
	# shellcheck disable=SC2046 # the words are x and y
	move $(at "$@")
	click
}
env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" shell >"$out/bar.log" 2>&1 &
own $!
for _ in $(seq 50); do
	grep -q 'first frame' "$out/bar.log" && break
	sleep 0.1
done
sleep 0.5
id=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .id')
niri msg action move-window-to-floating --id "$id"
sleep 0.4
[ "$(dump page)" = osd ] || fail "it opened at $(dump page)"

# The pill as it is: the volume first.
press try-osd
sleep 0.3
bar osd.shows | grep -q '^Volume' || fail "the pill shows $(bar osd.shows)"
shot volume

# The volume hidden: written, the shell takes it, the pill shows the next.
press show.volume
sleep 0.5
grep -q '^hidden = \["volume"\]$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
sleep 2
press try-osd
sleep 0.3
bar osd.shows | grep -q '^Mic' || fail "with the volume hidden the pill shows $(bar osd.shows)"
shot mic
[ "$(dump 'rects["osd.hidden.reset"]')" != null ] || fail "no way back on what is hidden"

# Shown again: the key is gone, as it is the default.
press show.volume
sleep 0.4
grep -q 'hidden' "$conf/overrides.toml" && fail "shown again, overrides.toml has: $(cat "$conf/overrides.toml")"

# How long: near the slider's start, in tenths of a second.
press osd.duration 0.02
sleep 0.4
grep -qE '^duration = 0\.[5-9]$' "$conf/overrides.toml" || fail "the duration is written as $(grep duration "$conf/overrides.toml")"
shot changed
