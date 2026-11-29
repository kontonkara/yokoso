# The session menu: opened by a command, in the middle of the screen; the
# arrows and an action's first letter choose, Return does it. What ends the
# session asks once and is done on a second Return in time; moving away, or
# waiting too long, takes the question back. The stand's logind hears just
# what was asked, the lock and the logging out run what the config says.
session() { "$binary" msg dump | jq -r ".session.$1"; }
shown() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Session"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the menu's surface is $(shown), not $1"
}
until_is() {
	for _ in $(seq 30); do
		[ "$(session "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(session "$1"), not $2"
}
calls() { tr '\n' ',' <"$out/logind.calls"; }
did() { tr '\n' ',' <"$out/did.sh.args"; }
until_file() {
	for _ in $(seq 30); do
		[ "$(tr '\n' ',' <"$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 has $(tr '\n' ',' <"$1"), not $2"
}
sleep 0.3
"$binary" session >/dev/null || fail "the command failed"
until_shown 1
sleep 0.7
[ "$(session open)" = true ] || fail "it did not open"
# Hibernating is not offered where logind can't, and what it refuses stays
# shown but can't be done.
until_is 'actions | join(",")' "lock,logout,suspend,reboot,poweroff"
until_is 'possible | join(",")' "lock,logout,suspend,poweroff"
sleep 0.5
# In the middle across.
read -r x w <<EOT
$(session 'shape | "\(.[0]) \(.[2])"')
EOT
mid=$(awk "BEGIN { print int($x + $w / 2) }")
[ "$((mid - 700))" -le 2 ] && [ "$((700 - mid))" -le 2 ] || fail "it is not in the middle: $x $w"
shot open
# At rest it draws nothing.
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 1
[ "$("$binary" msg stats | jq .frames)" = "$frames" ] || fail "frames go on while the menu rests"
# The keys are its own at once: an arrow, then a first letter.
[ "$(session chosen)" = lock ] || fail "it opened at $(session chosen)"
wtype -k Right
until_is chosen logout
wtype p
until_is chosen poweroff
# Powering off asks first, and nothing is asked of logind yet.
wtype -k Return
until_is asking poweroff
[ "$(session line)" = "Power off? Return to confirm" ] || fail "it asks: $(session line)"
sleep 0.4
shot asking
[ "$(calls)" = "" ] || fail "asked before the answer: $(calls)"
# Moving away takes the question back; what logind refused does nothing.
wtype -k Left
until_is chosen reboot
until_is asking null
wtype -k Return
sleep 0.4
[ "$(session asking)" = null ] || fail "a restart refused still asks"
[ "$(session open)" = true ] || fail "a restart refused closed it"
# Unanswered in time, the question goes by itself.
wtype p
wtype -k Return
until_is asking poweroff
sleep 2.5
[ "$(session asking)" = null ] || fail "the question stayed past its time"
[ "$(calls)" = "" ] || fail "done without an answer: $(calls)"
# Asked again and answered: logind hears it once, and to ask nobody.
wtype -k Return
until_is asking poweroff
wtype -k Return
until_file "$out/logind.calls" "PowerOff false,"
until_shown 0
[ "$(session open)" = false ] || fail "it stayed open after powering off"
# Suspending asks nothing.
"$binary" session open >/dev/null
until_shown 1
sleep 0.5
wtype s
until_is chosen suspend
wtype -k Return
until_file "$out/logind.calls" "PowerOff false,Suspend false,"
until_shown 0
# The lock runs what the config says, at once; logging out asks first.
"$binary" session toggle >/dev/null
until_shown 1
sleep 0.5
wtype -k Return
until_file "$out/did.sh.args" "lock,"
until_shown 0
"$binary" session >/dev/null
until_shown 1
sleep 0.5
wtype l
until_is chosen logout
wtype -k Return
until_is asking logout
[ "$(did)" = "lock," ] || fail "logged out before the answer: $(did)"
# Escape takes the question back, then closes it.
wtype -k Escape
until_is asking null
[ "$(session open)" = true ] || fail "Escape on a question closed it"
wtype -k Return
until_is asking logout
wtype -k Return
until_file "$out/did.sh.args" "lock,logout,"
until_shown 0
"$binary" session >/dev/null
until_shown 1
sleep 0.5
wtype -k Escape
until_shown 0
# A click does as Return: off it, it closes.
"$binary" session >/dev/null
until_shown 1
sleep 0.6
read -r bx by <<EOT
$(session 'buttons[2] | "\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)"')
EOT
move "$bx" "$by"
click
until_file "$out/logind.calls" "PowerOff false,Suspend false,Suspend false,"
until_shown 0
"$binary" session >/dev/null
until_shown 1
sleep 0.6
move 100 800
click
until_shown 0
# For binds: an action at once; what ends the session only with --yes.
if "$binary" msg session reboot 2>/dev/null; then
	fail "a restart went without --yes"
fi
sleep 0.3
[ "$(calls)" = "PowerOff false,Suspend false,Suspend false," ] || fail "a restart without --yes reached logind: $(calls)"
"$binary" msg session reboot --yes >/dev/null || fail "a restart with --yes failed"
until_file "$out/logind.calls" "PowerOff false,Suspend false,Suspend false,Reboot false,"
"$binary" msg session lock >/dev/null || fail "the lock by a command failed"
until_file "$out/did.sh.args" "lock,logout,lock,"
[ "$(shown)" = 0 ] || fail "an action by a command opened the menu"
