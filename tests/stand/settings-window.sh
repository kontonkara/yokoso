# The settings window: a window of its own at the page asked for; a second
# call turns it to another page and raises it, never a second window; it
# looks as the config says, rests without frames, and comes back where it
# was left.
dump() { "$binary" msg --settings dump | jq -r ".$1"; }
ours() { niri msg -j windows | jq '[.[] | select(.app_id == "yokoso-settings")] | length'; }
focused() { niri msg -j focused-window | jq -r .app_id; }
[ "$(dump page)" = osd ] || fail "it opened at $(dump page), not osd"
[ "$(ours)" = 1 ] || fail "$(ours) settings windows"
# It floats, by the rule it wrote for niri's config to take in; this
# first time, the rule came after it opened, and it floated itself.
grep -q 'open-floating true' "$XDG_STATE_HOME/yokoso/niri.kdl" || fail "no rules for niri"
floating() { niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .is_floating'; }
for _ in $(seq 30); do
	[ "$(floating)" = true ] && break
	sleep 0.1
done
[ "$(floating)" = true ] || fail "the window does not float"
shot osd

# Another window comes in front; a second call turns the page and raises it.
mkdir -p "$out/window-run"
display="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
XDG_RUNTIME_DIR="$out/window-run" WAYLAND_DISPLAY="$display" env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" probe --window >"$out/probe.log" 2>&1 &
own $!
for _ in $(seq 50); do
	[ "$(focused)" = yokoso ] && break
	sleep 0.1
done
[ "$(focused)" = yokoso ] || fail "the other window did not come in front: $(focused)"
start=$(date +%s%N)
"$binary" settings look || fail "the second call failed"
took=$((($(date +%s%N) - start) / 1000000))
[ "$took" -lt 1000 ] || fail "the second call took $took ms"
sleep 0.5
[ "$(dump page)" = look ] || fail "the second call left it at $(dump page)"
[ "$(ours)" = 1 ] || fail "a second call made $(ours) windows"
[ "$(focused)" = yokoso-settings ] || fail "the window was not raised: $(focused) is in front"
"$binary" settings sound 2>/dev/null && fail "a page that is not there was taken"
"$binary" settings about
sleep 0.3
shot about

# A page by a click; it is kept.
read -r x y <<EOT
$("$binary" msg --settings dump | jq -r '.pages.notifications | "\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)"')
EOT
wx=$(niri msg -j focused-window | jq '.layout.tile_pos_in_workspace_view[0] // 0 | floor')
wy=$(niri msg -j focused-window | jq '.layout.tile_pos_in_workspace_view[1] // 0 | floor')
move $((wx + x)) $((wy + y))
click
sleep 0.3
[ "$(dump page)" = notifications ] || fail "the click went to $(dump page)"
shot notifications
grep -q '"page":"notifications"' "$XDG_STATE_HOME/yokoso/settings-window.json" || fail "the page was not kept"

# As the config says, at once.
printf '[look]\ntheme = "light"\n' >"$XDG_CONFIG_HOME/yokoso/config.toml"
sleep 0.5
[ "$(dump dark)" = false ] || fail "the window did not turn light"
shot light

# Narrow, the pages show by their icons, and wide again by their names.
[ "$(dump narrow)" = false ] || fail "narrow at $(dump size)"
niri msg action set-column-width 35%
sleep 0.5
[ "$(dump narrow)" = true ] || fail "not narrow at $(dump size)"
shot narrow
niri msg action set-column-width 50%
sleep 0.5
[ "$(dump narrow)" = false ] || fail "still narrow at $(dump size)"

# At rest: no frames.
sleep 1
frames=$("$binary" msg --settings stats | jq .frames)
sleep 2
[ "$("$binary" msg --settings stats | jq .frames)" = "$frames" ] || fail "frames go on at rest"

# Another page comes in moving: its parts rise one after another and the
# mark under its item glides there; then all rests again.
"$binary" settings osd
sleep 0.5
moved=$(($("$binary" msg --settings stats | jq .frames) - frames))
[ "$moved" -ge 8 ] || fail "the page came in $moved frames, without moving"
sleep 1.5
frames=$("$binary" msg --settings stats | jq .frames)
sleep 1
[ "$("$binary" msg --settings stats | jq .frames)" = "$frames" ] || fail "frames go on after the page came in"
"$binary" settings notifications
sleep 1

# Escape closes it; opened again, it is where it was left.
wtype -k Escape
sleep 0.5
kill -0 "$shell_pid" 2>/dev/null && fail "Escape did not close it"
env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" settings >"$out/again.log" 2>&1 &
own $!
for _ in $(seq 50); do
	grep -q 'first frame' "$out/again.log" && break
	sleep 0.1
done
[ "$(dump page)" = notifications ] || fail "opened again, it is at $(dump page)"
# The rules were there before it opened: niri floated it by them alone.
[ "$(floating)" = true ] ||
	fail "opened again, it does not float: $(niri msg -j windows | jq -c "[.[] | {app_id, is_floating}]")"
may_quit=1
