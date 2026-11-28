# The polkit agent: registered with the authority for its session; asked, a
# dialog over the screen says what for and takes the password for polkit's
# helper; a wrong one is said to be wrong and asked again, the right one
# ends the authority's call; Escape, Cancel, and the authority taking the
# request back end it as cancelled; requests wait their turn.
dump() { "$binary" msg dump; }
auth() { dump | jq -c ".polkit.$1"; }
pk() { busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit "$@"; }
said() { pk "$@" | sed -e 's/^s "//' -e 's/"$//'; }
shown() { dump | jq '[.surfaces[] | select(.key | test("Auth"))] | length'; }
# Waits up to four seconds for `jq-filter` on the dialog to say `want`.
until_says() {
	for _ in $(seq 40); do
		[ "$(auth "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(auth "$1"), not $2"
}
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the dialog's surface is $(shown), not $1"
}
until_result() {
	for _ in $(seq 40); do
		[ "$(said Result s "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 ended as '$(said Result s "$1")', not '$2'"
}
cancelled=org.freedesktop.PolicyKit1.Error.Cancelled
uid=$(id -u)
me=$(id -un)
for _ in $(seq 40); do
	[ -n "$(said Registered)" ] && break
	sleep 0.1
done
[ "$(said Registered)" = "unix-session zyxw7 /org/yokoso/PolicyKit1/AuthenticationAgent" ] || fail "registered as '$(said Registered)'"
[ "$(shown)" = 0 ] || fail "a dialog with nothing asked"

# Asked: the dialog, with the message, the action, who authenticates, and
# what the helper asks for.
pk Ask sssau zyxw-one org.zyxw.stand.run "Authentication is needed to run the zyxw stand as another user" 1 "$uid" >/dev/null
until_says open true
until_shown 1
until_says message '"Authentication is needed to run the zyxw stand as another user"'
until_says action '"org.zyxw.stand.run"'
until_says user "\"$me\""
until_says prompt '"Password:"'
sleep 0.8
shot dialog
# At rest it draws nothing but its caret's blinks, a few a second.
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 1
drawn=$(($("$binary" msg stats | jq .frames) - frames))
[ "$drawn" -le 4 ] || fail "the dialog drew $drawn frames in a second at rest"
# A wrong password: said so, asked again, the call still waiting.
wtype "zyxw-wrong"
sleep 0.3
[ "$(auth typed)" = 10 ] || fail "typed $(auth typed) characters, not 10"
wtype -k Return
until_says note '"Wrong password, try again"'
until_says prompt '"Password:"'
[ "$(auth typed)" = 0 ] || fail "the wrong password is still in the field"
[ -z "$(said Result s zyxw-one)" ] || fail "a wrong password ended the call: $(said Result s zyxw-one)"
sleep 0.5
shot wrong
# The right one: the helper tells the authority, the call ends, it closes.
wtype "zyxw-right"
sleep 0.3
wtype -k Return
until_result zyxw-one done
until_says open false
until_shown 0
[ "$(said Responded)" = zyxw-one ] || fail "the helper answered for '$(said Responded)'"
[ "$(cat "$out/helper.sh.runs")" = "$me zyxw-one
$me zyxw-one" ] || fail "the helper ran as: $(cat "$out/helper.sh.runs")"

# Escape gives it up: the authority hears it was cancelled.
pk Ask sssau zyxw-two org.zyxw.stand.run "Escape gives this up" 1 "$uid" >/dev/null
until_says open true
until_says prompt '"Password:"'
wtype -k Escape
until_result zyxw-two "$cancelled"
until_shown 0

# So does its Cancel button.
pk Ask sssau zyxw-three org.zyxw.stand.run "Cancel gives this up" 1 "$uid" >/dev/null
until_says open true
until_says prompt '"Password:"'
sleep 0.8
at=$(auth cancel)
[ "$at" != null ] || fail "no Cancel button"
move "$(echo "$at" | jq '.[0] + .[2] / 2 | floor')" "$(echo "$at" | jq '.[1] + .[3] / 2 | floor')"
click
until_result zyxw-three "$cancelled"
until_shown 0

# The authority takes a request back: the dialog goes.
pk Ask sssau zyxw-four org.zyxw.stand.run "Taken back by the authority" 1 "$uid" >/dev/null
until_says open true
until_says cookie '"zyxw-four"'
pk Cancel s zyxw-four >/dev/null
until_says open false
until_result zyxw-four "$cancelled"
until_shown 0

# Two requests: one at a time. Several who may authenticate: a choice, the
# one who runs the shell first; the helper runs for the one chosen.
pk Ask sssau zyxw-five org.zyxw.stand.run "The first of two" 2 0 "$uid" >/dev/null
until_says open true
pk Ask sssau zyxw-six org.zyxw.stand.run "The second of two" 1 "$uid" >/dev/null
until_says waiting 2
until_says cookie '"zyxw-five"'
until_says users "[\"$me\",\"root\"]"
until_says user "\"$me\""
until_says prompt '"Password:"'
sleep 0.8
shot choice
at=$(auth 'users_at[1]')
[ "$at" != null ] || fail "no choice of users"
move "$(echo "$at" | jq '.[0] + .[2] / 2 | floor')" "$(echo "$at" | jq '.[1] + .[3] / 2 | floor')"
click
until_says user '"root"'
until_says prompt '"Password:"'
wtype "zyxw-right"
sleep 0.3
wtype -k Return
until_result zyxw-five done
# The next request's helper may have started by now: the line before.
[ "$(grep zyxw-five "$out/helper.sh.runs" | tail -n 1)" = "root zyxw-five" ] || fail "the helper ran as: $(cat "$out/helper.sh.runs")"
until_says cookie '"zyxw-six"'
until_says open true
until_says prompt '"Password:"'
wtype -k Escape
until_result zyxw-six "$cancelled"
until_shown 0
