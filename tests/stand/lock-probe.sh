# The session locked by the probe: its card on the locked output, over a
# window opened before; keys go to it and to nothing else; Escape opens the
# session, and the window is back with the keyboard. A locker killed leaves
# the session locked, and a new one takes its lock over.
display="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
# A lock is only ever asked of the stand's own niri.
case $display in "$work"/run/wayland-*) ;; *) fail "not the stand's display: $display" ;; esac
dump() { "$binary" msg dump | jq -r ".$1"; }
# What the window opened before, and the lockers started here, say: each
# answers in its own runtime dir.
of() {
	XDG_RUNTIME_DIR="$work/run-$1" WAYLAND_DISPLAY="$display" "$binary" msg dump | jq -r ".$2"
}
lock() {
	mkdir -p "$work/run-$1"
	XDG_RUNTIME_DIR="$work/run-$1" WAYLAND_DISPLAY="$display" env -u __EGL_VENDOR_LIBRARY_FILENAMES \
		"$binary" probe --lock >"$out/locker-$1.log" 2>&1 &
	locker=$!
	own "$locker"
}
until_locked() {
	for _ in $(seq 50); do
		[ "$(of "$1" lock 2>/dev/null)" = locked ] && return 0
		sleep 0.1
	done
	fail "locker $1 never held the lock: $(cat "$out/locker-$1.log")"
}
# Waits for a process to end; its exit code is the answer.
ended() {
	for _ in $(seq 50); do
		kill -0 "$1" 2>/dev/null || break
		sleep 0.1
	done
	kill -0 "$1" 2>/dev/null && fail "$2 never ended"
	wait "$1"
}
focused() { niri msg -j focused-window | jq -r '"\(.title) \(.is_focused)"'; }
# A spot of the window opened before, and one of the lock's card.
window=350
card=635
last_shot=$out/before.png
[ "$(pixel $window 600)" = "#1D1B20" ] || fail "no window before the lock: $(pixel $window 600)"

# Locked: the card and the line over it, and nothing of the window.
[ "$(dump lock)" = locked ] || fail "not locked at the start: $(dump lock)"
shot locked
[ "$(pixel $window 600)" = "#0F0D13" ] || fail "the window shows through the lock: $(pixel $window 600)"
[ "$(pixel $card 320)" = "#1D1B20" ] || fail "no card on the lock: $(pixel $card 320)"
[ "$(dump 'surfaces | length')" = 1 ] || fail "not one lock surface: $(dump surfaces)"
[ "$(dump 'surfaces[0].size | join("x")')" = 1400x900 ] || fail "the lock surface is not the output: $(dump surfaces)"

# Keys reach the lock and nothing else.
wtype "zyxw"
for _ in $(seq 20); do [ "$(dump typed)" = zyxw ] && break; sleep 0.1; done
[ "$(dump typed)" = zyxw ] || fail "keys never reached the lock: $(dump typed)"
[ -z "$(of window typed)" ] || fail "keys reached the window under the lock: $(of window typed)"

# At rest, locked: no frames.
frames=$("$binary" msg stats | jq .frames)
sleep 1
[ "$("$binary" msg stats | jq .frames)" = "$frames" ] || fail "the lock draws at rest"

# A second locker is refused while the first holds, and says so.
lock 2
if ended "$locker" "the second locker"; then fail "a second locker was let in"; fi
grep -q 'would not lock' "$out/locker-2.log" || fail "the refused locker said nothing: $(cat "$out/locker-2.log")"
[ "$(dump lock)" = locked ] || fail "the first lock went with the refusal: $(dump lock)"

# The output scaled: the lock surface follows, sized by the compositor.
niri msg output winit scale 1.5
for _ in $(seq 20); do [ "$(dump 'surfaces[0].scale')" = 1.5 ] && break; sleep 0.1; done
[ "$(dump 'surfaces[0].size | join("x")')" = 933x600 ] || fail "the lock surface did not follow the scale: $(dump surfaces)"
shot locked-scaled
niri msg output winit scale 1
for _ in $(seq 20); do [ "$(dump 'surfaces[0].scale')" = 1.0 ] && break; sleep 0.1; done

# Escape unlocks: the locker goes, the window is back with the keyboard.
wtype -k Escape
ended "$shell_pid" "the locker" || fail "the locker failed: $(log)"
shot unlocked
[ "$(pixel $window 600)" = "#1D1B20" ] || fail "the window is not back: $(pixel $window 600)"
[ "$(focused)" = "yokoso probe true" ] || fail "the window is not focused: $(focused)"
wtype "ab"
for _ in $(seq 20); do [ "$(of window typed)" = ab ] && break; sleep 0.1; done
[ "$(of window typed)" = ab ] || fail "keys never reached the window again: $(of window typed)"

# Locked again and the locker killed: the session stays locked, nothing of
# the window shows and no key reaches it.
lock 3
until_locked 3
shot locked-again
[ "$(pixel $card 320)" = "#1D1B20" ] || fail "no card on the second lock: $(pixel $card 320)"
kill -9 "$locker"
wait "$locker" 2>/dev/null || true
sleep 0.5
shot dead
[ "$(pixel $window 600)" != "#1D1B20" ] || fail "the window shows after the locker died"
[ "$(pixel $card 320)" = "$(pixel $window 600)" ] || fail "something shows after the locker died: $(pixel $card 320)"
wtype "cd"
sleep 0.3
[ "$(of window typed)" = ab ] || fail "keys reached the window after the locker died: $(of window typed)"

# A new locker takes the lock over, and Escape opens the session.
lock 4
until_locked 4
shot taken-over
[ "$(pixel $card 320)" = "#1D1B20" ] || fail "no card on the lock taken over: $(pixel $card 320)"
wtype -k Escape
ended "$locker" "the last locker" || fail "the last locker failed: $(cat "$out/locker-4.log")"
shot open-again
[ "$(pixel $window 600)" = "#1D1B20" ] || fail "the window is not back after the take-over: $(pixel $window 600)"
[ "$(focused)" = "yokoso probe true" ] || fail "the window is not focused after the take-over: $(focused)"
may_quit=1
