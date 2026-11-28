# Idle timers: with nothing from the user one goes off after its time, a key
# or the pointer brings it back, and it goes off again. Both kinds of timer,
# the one inhibitors hold off and the one of input alone, say so on stdout.
idle() { "$binary" msg dump | jq -r ".idle.$1"; }
said() { grep -c "^$1\$" "$out/shell.log" || true; }
# Waits up to five seconds for the line $1 to have been said $2 times.
heard() {
	for _ in $(seq 50); do
		[ "$(said "$1")" -ge "$2" ] && return 0
		sleep 0.1
	done
	fail "'$1' said $(said "$1") times, not $2: $(idle says)"
}
now() { date +%s%N; }

support=$(idle support)
[ "$support" = full ] || fail "the compositor tells: $support"
[ "$(idle 'timers | map(select(.watched and .after_ms == 30000)) | length')" = 2 ] || fail "not both timers watched: $(idle timers)"

# Set anew, it counts from now.
start=$(now)
"$binary" msg idle 2 >/dev/null
[ "$(idle 'timers | map(.after_ms) | join(" ")')" = "2000 2000" ] || fail "timers: $(idle timers)"
heard idle 1
took=$((($(now) - start) / 1000000))
[ "$took" -ge 1800 ] && [ "$took" -le 3000 ] || fail "idle after $took ms, not about 2 s"
heard "input idle" 1
[ "$(said resumed)" = 0 ] || fail "resumed with no input"
echo "idle after $took ms"

# At rest while idle: nothing drawn.
sleep 0.3
shot idle
frames() { "$binary" msg stats | jq .frames; }
before=$(frames)
sleep 1
[ "$(frames)" = "$before" ] || fail "idle drew $(($(frames) - before)) frames"
[ "$(idle says)" = "After 2 s: idle · input alone: idle" ] || fail "the card says: $(idle says)"

# A key: back. It goes in as a keyboard of niri's own, through the outer
# sway: a virtual keyboard on niri itself is not taken for the user.
WAYLAND_DISPLAY=$OUTER_DISPLAY wtype -k Shift_L
heard resumed 1
heard "input resumed" 1
[ "$(idle 'timers | map(select(.idle)) | length')" = 0 ] || fail "still idle: $(idle timers)"
[ "$(idle says)" = "After 2 s: active · input alone: active" ] || fail "the card says: $(idle says)"
shot resumed

# Nothing again: idle again.
heard idle 2
heard "input idle" 2

# The pointer: back again.
move 700 300
heard resumed 2
heard "input resumed" 2

# Idle, then dropped: owed its resumed, and no more of it.
heard idle 3
"$binary" msg idle off >/dev/null
heard resumed 3
[ "$(idle 'timers | length')" = 0 ] || fail "timers left: $(idle timers)"
sleep 2.5
[ "$(said idle)" = 3 ] || fail "a dropped timer went off"
