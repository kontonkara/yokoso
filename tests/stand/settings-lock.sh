# The lock and idle page: when the screens dim, the session locks, the
# screens go off and the machine sleeps; the lock screen's formats; and in
# the advanced part what checks the password; all written to overrides.toml
# and taken by the shell at once.
. "${script%/*}/settings.inc"
after() { "$binary" msg dump | jq -r --arg step "$1" '(.idle.steps[] | select(.step == $step)).after'; }
until_after() {
	for _ in $(seq 30); do
		[ "$(after "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "the shell takes the $1 after $(after "$1") s, not $2"
}
with_bar
float
sleep 0.4
[ "$(dump page)" = lock ] || fail "it opened at $(dump page)"
shot page
[ "$(dump 'rects["lock-now"]')" != null ] || fail "no Lock now"
[ "$(dump 'rects["lock.idle.dim.reset"]')" = null ] || fail "a way back on what was not changed"

# A warning from: near the slider's start, a whole number of minutes, and
# the shell's idle timers go by it.
press idle.dim 0.02
minutes=$(sed -n 's/^dim = \([0-9]*\)$/\1/p' "$conf/overrides.toml")
[ -n "$minutes" ] || fail "the dimming is written as $(grep dim "$conf/overrides.toml")"
[ $((minutes % 60)) -eq 0 ] || fail "the dimming is $minutes s, not whole minutes"
until_after dim "$minutes"
[ "$(dump 'rects["idle.dim.reset"]')" != null ] || fail "no way back on the dimming"

# Out of the way: what checks the password, once shown.
[ "$(dump 'rects["lock.pam_service"]')" = null ] || fail "the advanced part is out before asked"
press lock-advanced
sleep 0.3
[ "$(dump 'rects["lock.pam_service"]')" != null ] || fail "the advanced part did not come out"
typed lock.pam_service "login"
grep -q '^pam_service = "login"$' "$conf/overrides.toml" || fail "the PAM service is written as $(grep pam_service "$conf/overrides.toml")"
press lock-advanced
sleep 0.3
[ "$(dump 'rects["lock.pam_service"]')" = null ] || fail "the advanced part stayed out"

# The lock screen: its own time, as strftime has it.
typed lock.clock_format "%H:%M:%S"
grep -q '^clock_format = "%H:%M:%S"$' "$conf/overrides.toml" || fail "the time is written as $(grep clock_format "$conf/overrides.toml")"
# What strftime does not take is not written.
typed lock.clock_format "%H:%Q"
sleep 0.3
grep -q '%H:%Q' "$conf/overrides.toml" && fail "a wrong format was written: $(cat "$conf/overrides.toml")"

# The battery, in a corner where there is one.
press lock.show_battery
grep -q '^show_battery = false$' "$conf/overrides.toml" || fail "the battery is written as $(grep show_battery "$conf/overrides.toml")"

# Locked before sleep: not, where it was.
press idle.lock_before_sleep
grep -q '^lock_before_sleep = false$' "$conf/overrides.toml" || fail "the lock before sleep is written as $(grep lock_before_sleep "$conf/overrides.toml")"
shot changed
