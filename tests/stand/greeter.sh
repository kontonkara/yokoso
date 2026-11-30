# The greeter against a stand-in greetd: the screen over the whole output,
# what greetd tells and asks shown, a wrong password refused and asked for
# again, the session chosen by the keyboard, and the right password
# starting it: the command greetd gets is the entry's Exec, and the greeter
# is gone.
dump() { "$binary" msg --greeter dump | jq -r "$1"; }
until_is() { # until_is FILTER VALUE WHY
	for _ in $(seq 50); do
		[ "$(dump "$1" 2>/dev/null)" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$3: $(dump "$1" 2>&1)"
}

# The login began by itself for the config's user: greetd told two things,
# then asked for the password.
until_is '.question.ask' secret "no password asked for"
[ "$(dump .user)" = zyxwuser ] || fail "the user is $(dump .user)"
[ "$(dump '.told | map(.wrong) | tostring')" = '[false,true]' ] || fail "greetd's words came as $(dump '.told | tostring')"
[ "$(dump '.told[0].text')" = "The stand-in greetd says hello" ] || fail "told: $(dump '.told[0].text')"
[ "$(dump .session)" = zyxw-alpha ] || fail "the session is $(dump .session), not the config's"
# Over the whole output, the card in its middle.
until_is '.size | tostring' '[1400,900]' "not over the whole screen"
[ "$(dump '.rects.card | (.[0] + .[2] / 2) | floor')" = 700 ] || fail "the card is not in the middle: $(dump '.rects.card | tostring')"
# No logind on the stand's bus: nothing to do to the machine.
[ "$(dump '.power | tostring')" = '[false,false,false]' ] || fail "power without logind: $(dump '.power | tostring')"
sleep 0.5
shot first
# At rest, waiting for the password: once the caret has stopped blinking,
# a while after the field was last touched, no frames but the clock's.
frames=-1
for _ in $(seq 14); do
	now=$("$binary" msg --greeter stats | jq .frames)
	[ "$now" = "$frames" ] && break
	frames=$now
	sleep 1
done
clear_of_minute
frames=$("$binary" msg --greeter stats | jq .frames)
sleep 2
now=$("$binary" msg --greeter stats | jq .frames)
[ $((now - frames)) -le 1 ] || fail "$((now - frames)) frames in 2 s at rest"

# A wrong password: refused, said so, the field empty, and asked again.
wtype "nope"
sleep 0.2
[ "$(dump .typed)" = 4 ] || fail "typed $(dump .typed) characters, not 4"
wtype -k Return
until_is .refused 1 "a wrong password was not refused"
until_is '.question.ask' secret "no password asked for again"
[ "$(dump '.told[0].text')" = "Wrong password. Try again." ] || fail "after a wrong password: $(dump '.told | tostring')"
[ "$(dump .typed)" = 0 ] || fail "the field kept $(dump .typed) characters"
[ ! -e "$out/started.json" ] || fail "a session started on a wrong password"
sleep 0.6
[ "$(dump .shaking)" = false ] || fail "it shakes on"
shot wrong

# The session by the keyboard: Shift+Tab to its menu above the field, opened, one down, taken.
wtype -M shift -k Tab -m shift
wtype -k Return
sleep 0.3
shot sessions
wtype -k Down
wtype -k Return
until_is .session zyxw-beta "the keyboard did not choose the session"

# Back on the password, the right one: the chosen session's command goes to
# greetd as its Exec says, and the greeter ends.
wtype -k Tab
wtype "zyxwpass"
sleep 0.2
[ "$(dump .typed)" = 8 ] || fail "typed $(dump .typed) characters, not 8"
wtype -k Return
for _ in $(seq 50); do
	kill -0 "$shell_pid" 2>/dev/null || break
	sleep 0.1
done
if kill -0 "$shell_pid" 2>/dev/null; then fail "let in, the greeter stayed: $(dump '.told | tostring')"; fi
[ "$(jq -c .cmd "$out/started.json")" = '["zyxw-beta","two words","--flag"]' ] || fail "started: $(cat "$out/started.json")"
[ "$(jq -c .env "$out/started.json")" = '["XDG_SESSION_TYPE=wayland","XDG_SESSION_DESKTOP=zyxw-beta","XDG_CURRENT_DESKTOP=zyxwbeta"]' ] || fail "its environment: $(jq -c .env "$out/started.json")"
# Who it was and into what, kept for the next time.
[ "$(jq -c . "$XDG_STATE_HOME/yokoso/greeter.json")" = '{"session":"zyxw-beta","user":"zyxwuser"}' ] || fail "kept: $(cat "$XDG_STATE_HOME/yokoso/greeter.json")"
