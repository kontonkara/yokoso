# The look and the motion come from the config and change as it does: light
# and dark, the accent, the spring, and motion off; the bar draws anew once
# and then rests.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
dump() { "$binary" msg dump; }
theme() { dump | jq -c ".theme.$1"; }
on_bar() { dump | jq -c ".bars[0].$1" | jq -r '"\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"'; }
luma() {
	hex=${1#\#}
	r=$((0x$(printf %.2s "$hex"))) g=$((0x$(printf %.2s "${hex#??}"))) b=$((0x${hex#????}))
	echo $(((2126 * r + 7152 * g + 722 * b) / 10000))
}
sleep 0.3
shot dark
dark=$(pixel 500 28)
[ "$(luma "$dark")" -lt 60 ] || fail "the bar is not dark at first: $dark"
[ "$(theme dark)" = true ] || fail "the theme is not dark at first"

printf '[look]\ntheme = "light"\n' >"$conf"
sleep 0.5
shot light
light=$(pixel 500 28)
[ "$(luma "$light")" -gt 180 ] || fail "the bar did not turn light: $light"
[ "$(theme dark)" = false ] || fail "the theme is still dark"

printf '[look]\ntheme = "light"\naccent = "#3366ff"\n' >"$conf"
sleep 0.5
shot blue
[ "$(pixel 500 28)" != "$light" ] || fail "the accent did not change the bar: $light"
[ "$(theme seed | jq -c 'map(. * 255 | round)')" = '[51,102,255,255]' ] || fail "the seed is $(theme seed)"

# At rest after the change: nothing is drawn but the clock's minute, and
# that rolls in: measured clear of a minute's turning.
sleep 1.2
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 2
[ $(($("$binary" msg stats | jq .frames) - frames)) -le 1 ] || fail "frames go on after the look changed"

# The spring and speed, and motion off: the calendar is there at once.
printf '[motion]\npreset = "calm"\nspeed = 2\n' >"$conf"
sleep 0.5
[ "$(dump | jq ".theme | .stiffness == 545 and .speed == 2")" = true ] || fail "the motion is $(dump | jq -c .theme)"
printf '[motion]\nmode = "off"\n' >"$conf"
sleep 0.5
[ "$(theme mode)" = '"Off"' ] || fail "motion is not off: $(theme mode)"
read -r x y <<EOT
$(on_bar clock)
EOT
move "$x" "$y"
click
sleep 0.1
[ "$(dump | jq -c '.popup | .shape == .to')" = true ] || fail "with motion off the calendar still grows: $(dump | jq -c '.popup | [.shape, .to]')"
shot off

# Palette export, niri border sync, and palette-change hook.
state=$XDG_STATE_HOME/yokoso
[ -s "$state/palette.json" ] || fail "palette.json not written"
[ -s "$state/palette.css" ] || fail "palette.css not written"
primary=$("$binary" msg palette | jq -r .primary)
[ "$(jq -r .primary "$state/palette.json")" = "$primary" ] || fail "palette.json primary mismatch"
grep -q -- "--yokoso-primary: $primary;" "$state/palette.css" || fail "palette.css missing primary $primary"

hook_out=$XDG_STATE_HOME/palette-hook.out
printf '[look]\ntheme = "dark"\naccent = "#22aa88"\nsync_niri_colors = true\non_palette_change = "printf %%s:%%s \\"$YOKOSO_THEME\\" \\"$YOKOSO_PRIMARY\\" > %s"\n' "$hook_out" >"$conf"
i=0
while [ ! -s "$hook_out" ]; do
	i=$((i + 1))
	[ $i -lt 50 ] || fail "palette hook did not run"
	sleep 0.1
done
new_primary=$("$binary" msg palette | jq -r .primary)
[ "$(cat "$hook_out")" = "dark:$new_primary" ] || fail "hook wrote $(cat "$hook_out"), expected dark:$new_primary"
grep -q "active-color \"$new_primary\"" "$state/niri.kdl" || fail "niri.kdl missing synced active-color $new_primary"
