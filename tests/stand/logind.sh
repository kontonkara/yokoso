# The stand's logind through the bus alone, as a test drives it: what may
# be done answers as set, and what is asked is only noted; an inhibitor is
# held while its descriptor is open and released when it closes; the
# session's hints are kept, and the signals a test asks for go out.
logind() { busctl --system call org.freedesktop.login1 /org/freedesktop/login1 org.yokoso.Stand "$@"; }
manager() { busctl --system call org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager "$@"; }
session() { busctl --system call org.freedesktop.login1 /org/freedesktop/login1/session/auto org.freedesktop.login1.Session "$@"; }
hint() { busctl --system get-property org.freedesktop.login1 /org/freedesktop/login1/session/_31 org.freedesktop.login1.Session "$1"; }
inhibited() { busctl --system get-property org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager DelayInhibited; }
# Whether the calls noted so far hold `$1`, word for word.
noted() { logind Calls | grep -qF "\"$1\""; }
# Waits up to two seconds for `$1` to be noted.
until_noted() {
	for _ in $(seq 20); do
		noted "$1" && return 0
		sleep 0.1
	done
	fail "\"$1\" is not among the calls: $(logind Calls)"
}
# The stand's bus is the system's here: what follows must never reach the
# machine's logind.
[ -n "${DBUS_SYSTEM_BUS_ADDRESS:-}" ] || fail "no bus of the stand's own as the system's"

[ "$(manager CanSuspend)" = 's "yes"' ] || fail "CanSuspend says $(manager CanSuspend)"
logind Can ss Hibernate no
[ "$(manager CanHibernate)" = 's "no"' ] || fail "CanHibernate says $(manager CanHibernate), not what was set"
if logind Can ss Fly yes 2>/dev/null; then fail "an action there is none of was taken"; fi
manager Suspend b false
manager PowerOff b true
until_noted "Suspend false"
until_noted "PowerOff true"

# The session, by any of its paths.
[ "$(manager GetSessionByPID u $$)" = 'o "/org/freedesktop/login1/session/_31"' ] || fail "no session for this process"
[ "$(hint Id)" = 's "1"' ] || fail "the session is $(hint Id)"
[ "$(hint LockedHint)" = 'b false' ] || fail "locked at first"
session SetLockedHint b true
[ "$(hint LockedHint)" = 'b true' ] || fail "the locked hint was not kept"
session SetIdleHint b true
[ "$(hint IdleHint)" = 'b true' ] || fail "the idle hint was not kept"
session SetBrightness ssu backlight zyxw_backlight 400
until_noted "SetBrightness backlight zyxw_backlight 400"

# An inhibitor whose descriptor busctl closes as it leaves: taken and
# released at once.
manager Inhibit ssss sleep zyxw-once "a test" delay >/dev/null
until_noted 'Inhibit sleep delay \"zyxw-once\" \"a test\"'
until_noted 'Released sleep delay \"zyxw-once\"'
# One held while a program runs, and released when it is stopped.
systemd-inhibit --what=sleep:idle --who=zyxw-held --why="a test" --mode=delay sleep 30 &
held=$!
own $held
until_noted 'Inhibit sleep:idle delay \"zyxw-held\" \"a test\"'
# The shell's own sleep delay is held all along, when it has got that far:
# only this one is looked for.
case "$(inhibited)" in
*sleep:idle*) ;;
*) fail "held, and the manager says $(inhibited)" ;;
esac
manager ListInhibitors | grep -qF '"sleep:idle" "zyxw-held" "a test" "delay"' || fail "not listed: $(manager ListInhibitors)"
if noted 'Released sleep:idle delay \"zyxw-held\"'; then fail "released while held"; fi
kill "$held"
until_noted 'Released sleep:idle delay \"zyxw-held\"'
case "$(inhibited)" in
*sleep:idle*) fail "released, and the manager says $(inhibited)" ;;
esac

# The signals, as a listener on the bus hears them.
dbus-monitor --system "type='signal',path_namespace='/org/freedesktop/login1'" >"$out/signals.log" 2>&1 &
own $!
sleep 0.3
logind Lock
logind Unlock
logind PrepareForSleep b true
logind PrepareForSleep b false
for _ in $(seq 20); do
	[ "$(grep -c 'member=PrepareForSleep' "$out/signals.log")" = 2 ] && break
	sleep 0.1
done
grep -q 'path=/org/freedesktop/login1/session/_31; interface=org.freedesktop.login1.Session; member=Lock' "$out/signals.log" || fail "no Lock heard"
grep -q 'path=/org/freedesktop/login1/session/_31; interface=org.freedesktop.login1.Session; member=Unlock' "$out/signals.log" || fail "no Unlock heard"
[ "$(grep -A1 'member=PrepareForSleep' "$out/signals.log" | grep -o 'boolean [a-z]*' | tr '\n' ' ')" = "boolean true boolean false " ] || fail "PrepareForSleep not heard true then false: $(cat "$out/signals.log")"
logind Clear
[ "$(logind Calls)" = 'as 0' ] || fail "the calls were not forgotten"
