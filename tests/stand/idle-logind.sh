# logind's word, from the stand's own: told to lock, the session locks; told
# the machine is about to sleep, it locks first, and the delay held on sleep
# is let go only after, at once when the lock says it is up and a time after
# its start when it says nothing; awake again, the delay is held anew. The
# machine is asked to sleep only where the config has that step.
idle() { "$binary" msg dump | jq -r ".idle | $1"; }
until_idle() {
	for _ in $(seq "${3:-50}"); do
		[ "$(idle "$1")" = true ] && return 0
		sleep 0.1
	done
	fail "$2: $("$binary" msg dump | jq -c .idle)"
}
locks() { wc -l <"$out/locks"; }
until_locks() {
	for _ in $(seq 30); do
		[ "$(locks)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "$2: the lock command ran $(locks) times"
}
said() { grep -c "$1" "$out/logind.log" || true; }
until_said() {
	for _ in $(seq "${3:-30}"); do
		[ "$(said "$1")" -ge "${4:-1}" ] && return 0
		sleep 0.1
	done
	fail "$2: $(tr '\n' ';' <"$out/logind.log")"
}
login() { busctl --user call org.freedesktop.login1 /stand stand.Login "$@" >/dev/null; }
session() { busctl --user call org.freedesktop.login1 /org/freedesktop/login1/session/zyxw org.freedesktop.login1.Session "$@" >/dev/null; }

# The session found, and the delay on sleep held from the start.
until_idle '.session == "/org/freedesktop/login1/session/zyxw"' "the session not found"
until_idle '.inhibitor' "no delay held on sleep"
[ "$(said '^Inhibit sleep yokoso delay: lock before sleep$')" = 1 ] || fail "the delay not asked for as it is to be"
[ "$(locks)" = 0 ] || fail "locked before anything asked"

# Told to lock, it locks.
login Lock
until_locks 1 "logind's Lock did not lock"

# About to sleep: locked first, the delay still held then, and let go after.
login Sleep b true
until_locks 2 "no lock before sleep"
[ "$(said '^Released sleep$')" = 0 ] || fail "the delay let go before the lock was started"
[ "$(idle '.inhibitor')" = true ] || fail "the delay not held as the lock starts"
until_said '^Released sleep$' "the delay never let go" 80
until_idle '.inhibitor == false' "the delay let go, the dump not saying so" 20

# Awake: held anew, for the next sleep.
login Sleep b false
until_idle '.inhibitor' "the delay not held again after waking" 20
[ "$(said '^Inhibit sleep yokoso delay')" = 2 ] || fail "the delay not asked for anew"
[ "$(locks)" = 2 ] || fail "waking locked again"

# A lock that says it is up, as the lock screen does, is heard at once: the
# delay goes well before the time given to a lock that says nothing.
touch "$out/say-locked"
login Sleep b true
until_locks 3 "no lock before the second sleep"
until_said '^Released sleep$' "the delay not let go on the lock's word" 30 2
until_idle '.inhibitor == false' "the delay let go, the dump not saying so" 20
session SetLockedHint b false
login Sleep b false
until_idle '.inhibitor' "the delay not held again after the second waking" 20
[ "$(said '^Inhibit sleep yokoso delay')" = 3 ] || fail "the delay not asked for anew after the second sleep"
[ "$(locks)" = 3 ] || fail "waking from the second sleep locked again"
rm -f "$out/say-locked"

# Nothing asked the machine to sleep: the config has no such step.
[ "$(said '^Suspend')" = 0 ] || fail "asked to sleep though the config has it off"
[ "$(said '^SetIdleHint')" = 0 ] || fail "said idle with no step on"

# With the step on, 2 s with no input ask for it, not interactively, the
# session said to idle; input says it is back.
move 700 450
printf '[idle]\ndim = 0\nlock = 0\nscreens_off = 0\nsuspend = 2\nlock_command = ["%s"]\n' "$out/lock.sh" >"$XDG_CONFIG_HOME/yokoso/config.toml"
until_idle '[.steps[] | select(.counted) | .step] == ["suspend"]' "the step not counted once the config has it" 30
until_said '^Suspend false$' "not asked to sleep after 2 s" 50
until_said '^SetIdleHint true$' "the session not said to idle"
[ "$(said '^Suspend')" = 1 ] || fail "asked to sleep more than once"
move 600 400
until_said '^SetIdleHint false$' "the session not said to be back"
until_idle '.fired == [] and .idle == false' "input did not take the step back" 20
echo "logind: locked on its word and before sleep, the delay let go after, asked to sleep only when set"
