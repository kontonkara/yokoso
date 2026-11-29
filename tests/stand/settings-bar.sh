# The bar's page: its edge, size, parts, clock, VPN names, screens and what
# a click runs, written to overrides.toml as they are right; the shell's bar
# changes as they are.
. "${script%/*}/settings.inc"
screen_bar() { "$binary" msg dump | jq -r "[.bars[] | select(.place | startswith(\"Screen\"))][0].$1"; }
with_bar
float
niri msg action set-window-height --id "$id" 820
sleep 0.5
[ "$(dump page)" = bar ] || fail "it opened at $(dump page)"
shot page

# At the bottom: written, and the shell's bar goes there.
pick bar.position 1
grep -q '^position = "bottom"$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
sleep 0.6
shot bottom
[ "$(pixel 700 872)" != "$(pixel 700 3)" ] || fail "no bar at the bottom"
press bar.position.reset
sleep 0.6
grep -q 'position' "$conf/overrides.toml" && fail "the reset left $(cat "$conf/overrides.toml")"

# Its height, from the slider's start: a whole number.
press bar.height 0.02
grep -qE '^height = 2[4-9]$' "$conf/overrides.toml" || fail "the height is written as $(grep height "$conf/overrides.toml")"

# Parts, laid out as on the bar: the bell off by its cross; the clock
# dragged from the middle to the end's last place, let go anywhere in that
# place, here below its Add; up one by the arrows;
# the bell back on at the end by that place's Add.
press module-remove.notifications
# Taken off, it fades on the shell's bar where it was a moment.
on_bar() { "$binary" msg dump | jq -r "[.bars[] | select(.place | startswith(\"Screen\"))][0] | $1"; }
fading=
for _ in $(seq 60); do
	[ "$(on_bar '(.leaving // 0) >= 1')" = true ] && fading=1 && break
	sleep 0.03
done
[ -n "$fading" ] || fail "taken off, the bell did not fade on the shell's bar"
sleep 0.6
[ "$(dump 'bar.right | index("notifications")')" = null ] || fail "the bell is still on: $(dump bar.right)"
[ "$(screen_bar notifications)" = null ] || fail "the shell's bar still has its bell"
seen module-add.2
# Held over the end, the clock shows there, the others making room, though
# nothing is written yet; Escape puts it back.
read -r cx cy <<EOT
$(at chip.clock 0.3)
EOT
read -r hx hy <<EOT
$(at chip.network 0.5)
EOT
"${binary%/*}/examples/pointer" to "$cx" "$cy" down to $((cx + 2)) $((cy + 8)) to "$hx" "$hy" wait 1500 up &
held=$!
sleep 0.8
inside() { dump "rects[\"$1\"] as \$c | .rects[\"$2\"] as \$z | \$c[1] >= \$z[1] and \$c[1] + \$c[3] <= \$z[1] + \$z[3]"; }
[ "$(inside chip.clock zone.2)" = true ] || fail "held over the end, the clock is not shown there: $(dump 'rects["chip.clock"]')"
[ "$(dump 'bar.center | index("clock")')" = 0 ] || fail "held, the clock was written: $(dump bar.center)"
wtype -k Escape
wait "$held"
sleep 0.5
[ "$(inside chip.clock zone.1)" = true ] || fail "let go by Escape, the clock is not back in the middle: $(dump 'rects["chip.clock"]')"
read -r cx cy <<EOT
$(at chip.clock 0.3)
EOT
read -r ex ey <<EOT
$(origin | { read -r wx wy; "$binary" msg --settings dump | jq -r ".rects[\"module-add.2\"] | \"\\($wx + .[0] + .[2] / 2 | floor) \\($wy + .[1] + .[3] + 3 | floor)\""; })
EOT
"${binary%/*}/examples/pointer" to "$cx" "$cy" down to $((cx + 2)) $((cy + 8)) to $(((cx + ex) / 2)) $(((cy + ey) / 2)) to "$ex" "$ey" wait 100 up
# On the shell's bar it glides there: seen on its way, then where it is laid.
gliding=
for _ in $(seq 100); do
	[ "$(on_bar '.shown.clock as $s | if $s == null or .clock == null then false else ($s[0] - .clock[0] | fabs > 1) end')" = true ] && gliding=1 && break
	sleep 0.02
done
[ -n "$gliding" ] || fail "the shell's bar clock did not glide to its new place"
sleep 0.8
[ "$(on_bar '.shown.clock[0] - .clock[0] | fabs < 0.5')" = true ] || fail "the shell's bar clock did not come to its place: $(on_bar '[.shown.clock, .clock]')"
[ "$(dump 'bar.center | length')" = 0 ] && [ "$(dump 'bar.right | last')" = clock ] || fail "the clock went to $(dump bar)"
[ "$(screen_bar clock)" != null ] || fail "the shell's bar lost its clock"
# Focused by a click, it takes the arrows: up one in its place.
press chip.clock 0.3
wtype -k Up
sleep 0.3
[ "$(dump 'bar.right | .[-2]')" = clock ] || fail "up one, the end is $(dump bar.right)"
# The power profile's part, off the bar too, is offered first.
pick module-add.2 1
[ "$(dump 'bar.right | last')" = notifications ] || fail "added, the end is $(dump bar.right)"
sleep 0.6
[ "$(screen_bar notifications)" != null ] || fail "the shell's bar has no bell back"
shot parts
# All three places back at once, the shell's bar with them.
press bar.right.reset
sleep 0.6
[ "$(dump 'bar.center' | jq -c .)" = '["clock"]' ] && ! grep -qE '^(left|center|right) =' "$conf/overrides.toml" ||
	fail "the parts' reset left $(dump bar.center) and $(grep -E '^(left|center|right)' "$conf/overrides.toml")"

# The clock: what strftime does not take is not written, what it takes is.
typed text.bar.clock.format "%H:%Q"
grep -q '^format = "%H:%Q"$' "$conf/overrides.toml" && fail "a wrong format was written: $(cat "$conf/overrides.toml")"
# Left, a wrong one goes back to what is in force.
wtype -k Tab
sleep 0.3
[ "$(dump 'typed["bar.clock.format"]')" = null ] || fail "the wrong format stayed: $(dump 'typed["bar.clock.format"]')"
typed text.bar.clock.format "%H:%M:%S"
grep -q '^format = "%H:%M:%S"$' "$conf/overrides.toml" || fail "the format is written as $(grep format "$conf/overrides.toml")"
sleep 0.6
bar time | grep -qE '^[0-9]{2}:[0-9]{2}:[0-9]{2}$' || fail "the shell's clock says $(bar time)"

# VPN names: one added, and removed.
typed vpn-new "Office"
press vpn-add
sleep 0.3
grep -q '^vpn = \["Office"\]$' "$conf/overrides.toml" || fail "the names are written as $(grep vpn "$conf/overrides.toml")"
press vpn-remove.0
sleep 0.3
grep -q '^vpn' "$conf/overrides.toml" && fail "removed, the names are $(grep vpn "$conf/overrides.toml")"

# The screen it is on, chosen and let go: as the main one, it stays.
screen=$(dump 'outputs[0][0]')
press "screen.$screen"
sleep 0.4
grep -q '^screens = \[".*"\]$' "$conf/overrides.toml" || fail "the screens are written as $(grep screens "$conf/overrides.toml")"
press "screen.$screen"
sleep 0.4
grep -q '^screens' "$conf/overrides.toml" && fail "let go, the screens are $(grep screens "$conf/overrides.toml")"

# What a click runs: out of the way until asked for; words.
[ "$(dump 'rects["text.bar.battery.on_click"]')" = null ] || fail "the commands show before they are asked for"
press advanced
sleep 0.6
# Opened, all of it comes into view as it unfolds: its last field too.
[ "$(dump 'rects["text.bar.privacy.on_click"] as $f | .rects.scroll as $s | $f[1] + $f[3] <= $s[1] + $s[3] and $f[1] >= $s[1]')" = true ] ||
	fail "opened, its last field is out of view: $(dump 'rects["text.bar.privacy.on_click"]') in $(dump rects.scroll)"
typed text.bar.battery.on_click "true now"
grep -q '^on_click = \["true", "now"\]$' "$conf/overrides.toml" || fail "the command is written as $(grep on_click "$conf/overrides.toml")"
shot advanced
