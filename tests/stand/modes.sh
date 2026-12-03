# Modes of the launcher made of scripts: each with its prefix and a tab
# after the launcher's own. One lists its rows by a command, once each time
# the launcher opens, and what is typed finds among them; a live one is
# listed anew as what is typed changes. Return runs the mode's command with
# the row's value, or copies it where the mode has none. A list that never
# ends holds nothing up, and one that fails is nothing found.
launcher() { "$binary" msg dump | jq -r ".launcher.$1"; }
hits() { launcher 'hits | join("|")'; }
shown() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Launcher"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the launcher's surface is $(shown), not $1"
}
# Waits till the launcher's $1 is $2.
until_is() {
	for _ in $(seq 40); do
		[ "$(launcher "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "the launcher's $1 is $(launcher "$1"), not $2"
}
until_file() {
	for _ in $(seq 40); do
		[ -s "$1" ] && return 0
		sleep 0.1
	done
	fail "no $1"
}
gone() {
	for _ in $(seq 30); do
		kill -0 "$1" 2>/dev/null || return 0
		sleep 0.1
	done
	return 1
}
sleep 0.3

# A lone slash lists them after the launcher's own; more typed, the ones
# that start so.
"$binary" launcher
until_shown 1
sleep 0.5
wtype "/"
until_is 'hits | join("|")' "mode:Apps|mode:Windows|mode:Calc|mode:Emoji|mode:Files|mode:Settings|mode:Capture|mode:Clipboard|mode:Wallpaper|mode:Zyxw-notes|mode:Zyxw-live|mode:Zyxw-slow|mode:Zyxw-broken"
sleep 0.4
shot slash
wtype "zyxw-n"
until_is 'hits | join("|")' "mode:Zyxw-notes"
# Return on it: to the mode, its list asked for with nothing, in the home.
wtype -k Return
until_is mode Zyxw-notes
until_is 'hits | join("|")' "row:Zyxw alpha|row:Zyxw beta|row:Zyxw gamma"
[ "$(launcher query)" = "" ] || fail "in the mode, the search has $(launcher query)"
[ "$(cat "$out/notes.sh.asked")" = "[] in $HOME" ] || fail "the list was asked $(cat "$out/notes.sh.asked")"
sleep 0.4
shot notes
# What is typed finds among its lines, the list not asked for again.
wtype "bet"
until_is 'hits | join("|")' "row:Zyxw beta"
shot found
[ "$(wc -l <"$out/notes.sh.asked")" = 1 ] || fail "typing asked the list again: $(cat "$out/notes.sh.asked")"
# Return: the mode's command, with the row's value and what is typed.
wtype -k Return
until_shown 0
until_file "$out/used"
[ "$(cat "$out/used")" = "value-b|bet" ] || fail "the command was run with $(cat "$out/used")"

# By its prefix; listed again, as it is opened again; a row with no value
# gives its text.
rm -f "$out/used"
"$binary" launcher open "/zyxw-notes gam"
until_shown 1
until_is mode Zyxw-notes
until_is 'hits | join("|")' "row:Zyxw gamma"
[ "$(wc -l <"$out/notes.sh.asked")" = 2 ] || fail "opened again, the list was asked $(wc -l <"$out/notes.sh.asked") times"
wtype -k Return
until_shown 0
until_file "$out/used"
[ "$(cat "$out/used")" = "Zyxw gamma|gam" ] || fail "the command was run with $(cat "$out/used")"

# Their tabs come after the launcher's own nine: Ctrl+9 is Wallpaper, and
# Tab goes on from Settings through Capture, Clipboard, and Wallpaper to it,
# and round.
"$binary" launcher
until_shown 1
sleep 0.5
wtype -M ctrl 9 -m ctrl
until_is mode Wallpaper
wtype -k Tab
until_is mode Zyxw-notes
wtype -M ctrl 6 -m ctrl
until_is mode Settings
wtype -k Tab
until_is mode Capture
wtype -k Tab
until_is mode Clipboard
wtype -k Tab
until_is mode Wallpaper
wtype -k Tab
until_is mode Zyxw-notes
wtype -M shift -k Tab -m shift
until_is mode Wallpaper
wtype -M shift -k Tab -m shift
until_is mode Clipboard
wtype -M ctrl 9 -m ctrl
wtype -k Tab
until_is mode Zyxw-notes
wtype -k Tab
until_is mode Zyxw-live
wtype -k Tab
until_is mode Zyxw-slow
wtype -k Tab
until_is mode Zyxw-broken
wtype -k Tab
until_is mode Apps

# A live one: listed with what is typed, anew as that changes, a moment
# after the last key rather than at each.
wtype -M ctrl 9 -m ctrl
wtype -k Tab
wtype -k Tab
until_is mode Zyxw-live
until_is 'hits | join("|")' "row:Typed []|row:Zyxw always"
wtype "zyxwvu"
until_is 'hits | join("|")' "row:Typed [zyxwvu]|row:Zyxw always"
sleep 0.4
shot live
[ "$(tail -n 1 "$out/live.sh.asked")" = "[zyxwvu]" ] || fail "the live list was last asked $(tail -n 1 "$out/live.sh.asked")"
[ "$(wc -l <"$out/live.sh.asked")" -le 4 ] || fail "the live list was asked at each key: $(cat "$out/live.sh.asked")"
# With no command of its own, Return copies the row's value.
wtype -k Return
until_shown 0
[ "$(wl-paste --no-newline)" = "copied:zyxwvu" ] || fail "copied $(wl-paste --no-newline)"

# A list that never ends: looked for, and nothing held up meanwhile.
"$binary" launcher open "/zyxw-slow "
until_shown 1
until_file "$out/slow.sh.pid"
slow=$(cat "$out/slow.sh.pid")
own "$slow"
[ "$(launcher listing)" = true ] || fail "the slow list is not being made"
[ "$(launcher 'hits | length')" = 0 ] || fail "the slow list has rows: $(hits)"
sleep 0.6
shot slow
# Only the caret draws while it is waited on.
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 2
now=$("$binary" msg stats | jq .frames)
[ $((now - frames)) -le 8 ] || fail "$((now - frames)) frames in 2 s waiting on a list"
# Typed in still; and another mode's list, asked for, stops it.
wtype "al"
until_is query al
wtype -M ctrl 9 -m ctrl
wtype -k Tab
until_is 'hits | join("|")' "row:Zyxw alpha"
gone "$slow" || fail "the slow list goes on after another was asked for"
# Asked for again, back in its tab; closed, it is stopped too.
rm -f "$out/slow.sh.pid"
wtype -M ctrl 9 -m ctrl
wtype -k Tab
wtype -k Tab
until_is mode Zyxw-live
wtype -k Tab
until_is mode Zyxw-slow
until_file "$out/slow.sh.pid"
slow=$(cat "$out/slow.sh.pid")
own "$slow"
wtype -k Escape
until_shown 0
gone "$slow" || fail "the slow list goes on after the launcher closed"
[ "$(launcher listing)" = false ] || fail "a list is still waited on, closed"

# One that fails: nothing found, what it complained of in the log.
"$binary" launcher open "/zyxw-broken "
until_shown 1
until_is listing false
[ "$(launcher 'hits | length')" = 0 ] || fail "a failed list has rows: $(hits)"
sleep 0.6
shot broken
log | grep -q 'zyxw-oops' || fail "what the list complained of is not in the log"
log | grep -q 'its list failed' || fail "the failed list is not in the log"
wtype -k Escape
until_shown 0

# A mode badly named is an error as any in the config, and the last good
# config stays.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
cp "$conf" "$out/good.toml"
printf '[[launcher.modes]]\nname = "Zyxw Bad"\nlist = "true"\n' >"$conf"
sleep 0.5
"$binary" msg dump | jq -r .config_error | grep -q 'Zyxw Bad' || fail "a bad name is no error: $("$binary" msg dump | jq -r .config_error)"
"$binary" validate 2>&1 | grep -q 'Zyxw Bad' || fail "validate passed a bad name"
printf '[[launcher.modes]]\nname = "calc"\nlist = "true"\n' >"$conf"
sleep 0.5
"$binary" msg dump | jq -r .config_error | grep -q 'already' || fail "a name of the launcher's own is no error: $("$binary" msg dump | jq -r .config_error)"
"$binary" launcher open "/zyxw-live "
until_shown 1
until_is mode Zyxw-live
wtype -k Escape
until_shown 0
cp "$out/good.toml" "$conf"
sleep 0.5
[ "$("$binary" msg dump | jq -r .config_error)" = null ] || fail "the error stayed: $("$binary" msg dump | jq -r .config_error)"
