# The lock screen: `yokoso lock` covers the screen until PAM takes the
# password. A wrong one shakes, says so and stays locked; the right one
# unlocks, and what was under it is back. Killed, it leaves the session
# locked, and a new one takes the lock over. PAM here is the stand's own
# (lock.before.sh): the password is zyxwright.
lock() { "$binary" msg --lock dump | jq -r "$1"; }
start() {
	env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" lock >>"$out/lock.log" 2>&1 &
	lock_pid=$!
	own $lock_pid
}
until_lock() {
	for _ in $(seq 80); do
		[ "$(lock "$1" 2>/dev/null)" = "$2" ] && return 0
		sleep 0.1
	done
	fail "the lock's $1 is $(lock "$1" 2>/dev/null), not $2"
}
# The lock screen gone, with the code `$1`.
ended() {
	for _ in $(seq 80); do
		kill -0 "$lock_pid" 2>/dev/null || break
		sleep 0.1
	done
	if kill -0 "$lock_pid" 2>/dev/null; then
		fail "the lock screen is still there"
	fi
	code=0
	wait "$lock_pid" || code=$?
	[ "$code" = "$1" ] || fail "yokoso lock ended with $code, not $1"
}
# The screen in shot `$1` is covered: where the bar, the window's chosen
# page, a slider and the bare desktop were, one colour alone.
covered() {
	shot "$1"
	first=$(pixel 100 100)
	for at in "700 28" "372 201" "895 426" "1300 880"; do
		# shellcheck disable=SC2086 # two words, x and y
		[ "$(pixel $at)" = "$first" ] || fail "$1: the screen is not covered at $at: $(pixel $at), not $first"
	done
}
# How many pixels of two shots differ.
differ() { magick compare -metric AE -fuzz 3% "$out/$1.png" "$out/$2.png" null: 2>&1 | awk '{ print int($1) }'; }

# A window to lock over.
"$binary" settings >"$out/settings.log" 2>&1 &
own $!
for _ in $(seq 50); do
	if "$binary" msg --settings ping >/dev/null 2>&1; then break; fi
	sleep 0.1
done
sleep 0.6
clear_of_minute
shot before
[ "$(pixel 100 100)" != "$(pixel 372 201)" ] || fail "nothing to tell a covered screen from"

# Locked: the whole screen covered. What is typed at once is all there.
start
until_lock .locked true
wtype "zyxwwrong"
until_lock .typed 9
sleep 0.3
covered locked
[ "$(lock '.surfaces | length')" = 1 ] || fail "not one surface an output: $(lock .surfaces)"
# Escape empties the field.
wtype -k Escape
until_lock .typed 0

# A wrong password: said so, counted, still locked.
wtype "zyxwwrong"
wtype -k Return
until_lock .state wrong
[ "$(lock .failed)" = 1 ] || fail "failed tries: $(lock .failed)"
[ "$(lock .says)" = "Wrong password · 1 failed try" ] || fail "it says $(lock .says)"
[ "$(lock .locked)" = true ] || fail "a wrong password unlocked"
sleep 0.8
covered wrong

# At rest it draws nothing.
clear_of_minute
frames=$(lock '[.surfaces[].frames] | add')
sleep 1
[ "$(lock '[.surfaces[].frames] | add')" = "$frames" ] || fail "frames drawn at rest"

# Its socket answers questions only, and a second one leaves it be.
if "$binary" msg --lock unlock >/dev/null 2>&1; then
	fail "the socket took an unlock"
fi
env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" lock >>"$out/lock.log" 2>&1 || fail "a second yokoso lock failed"
[ "$(lock .failed)" = 1 ] || fail "a second yokoso lock replaced the first"

# The right one: unlocked, and the window is back.
wtype "zyxwright"
wtype -k Return
ended 0
sleep 0.4
shot unlocked
[ "$(differ before unlocked)" -lt 20000 ] || fail "what was under the lock is not back: $(differ before unlocked) pixels differ"

# Killed while locked: the session stays locked, nothing under it shows;
# a new one takes the lock over and opens it by the password.
start
until_lock .locked true
kill -9 "$lock_pid"
wait "$lock_pid" 2>/dev/null || true
sleep 0.6
covered killed
start
until_lock .locked true
sleep 0.3
shot again
wtype "zyxwright"
wtype -k Return
ended 0
sleep 0.4
shot open
[ "$(differ before open)" -lt 20000 ] || fail "not open after the lock was taken over: $(differ before open) pixels differ"

# Asked of the shell, it starts as a process of its own.
"$binary" msg lock
until_lock .locked true
wtype "zyxwright"
wtype -k Return
for _ in $(seq 80); do
	if ! "$binary" msg --lock ping >/dev/null 2>&1; then break; fi
	sleep 0.1
done
if "$binary" msg --lock ping >/dev/null 2>&1; then
	fail "the lock screen the shell started is still there"
fi
sleep 0.4
shot end
[ "$(differ before end)" -lt 20000 ] || fail "not open after the shell's lock: $(differ before end) pixels differ"
