# The clipboard's history, kept from before: the launcher's /clip shows it
# newest first, typing finds in it, Return copies one of it again and
# Shift+Return forgets one; paused, the mode says so; cleared, its file
# holds nothing.
clip() { "$binary" msg dump | jq -r ".clipboard.$1"; }
launcher() { "$binary" msg dump | jq -r ".launcher.$1"; }
shown() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Launcher"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the launcher's surface is $(shown), not $1"
}
until_pasted() {
	for _ in $(seq 30); do
		[ "$(wl-paste --no-newline 2>/dev/null)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the clipboard has $(wl-paste --no-newline 2>/dev/null), not $1"
}
file=$XDG_STATE_HOME/yokoso/clipboard.json
sleep 0.3
[ "$(clip count)" = 3 ] || fail "the history kept is $(clip first)"
[ "$(clip 'first | join(",")')" = "zyxw three,zyxw two,zyxw one" ] || fail "the history is $(clip first)"
[ "$("$binary" msg clipboard list | jq -r '.[1].line')" = "zyxw two" ] || fail "the list is $("$binary" msg clipboard list)"

# The launcher's mode: its rows, and what is done to all of it after them.
"$binary" launcher open "/clip "
until_shown 1
sleep 0.6
[ "$(launcher mode)" = Clipboard ] || fail "/clip went to $(launcher mode)"
[ "$(launcher 'hits | join(",")')" = "clip:zyxw three,clip:zyxw two,clip:zyxw one,do:pause,do:clear" ] ||
	fail "/clip shows $(launcher hits)"
shot clip
# Typing finds in it.
wtype "tw"
sleep 0.3
[ "$(launcher 'hits | join(",")')" = "clip:zyxw two" ] || fail "typed, /clip shows $(launcher hits)"
wtype -k BackSpace -k BackSpace
sleep 0.3
# Return on the second: on the clipboard again, first in the history.
wtype -k Down
sleep 0.2
wtype -k Return
until_shown 0
until_pasted "zyxw two
and a second line"
sleep 0.3
[ "$(clip 'first | join(",")')" = "zyxw two,zyxw three,zyxw one" ] || fail "copied again, the history is $(clip first)"
for _ in $(seq 30); do
	[ "$(jq -r '.entries[0].text' "$file")" = "zyxw two
and a second line" ] && break
	sleep 0.1
done
[ "$(jq -r '.entries | map(.text | split("\n")[0]) | join(",")' "$file")" = "zyxw two,zyxw three,zyxw one" ] || fail "the file has $(cat "$file")"
[ "$(stat -c %a "$file")" = 600 ] || fail "the file's mode is $(stat -c %a "$file")"

# Shift+Return forgets the one chosen, the launcher staying.
"$binary" launcher open "/clip "
until_shown 1
sleep 0.5
wtype -M shift -k Return -m shift
sleep 0.3
[ "$(clip 'first | join(",")')" = "zyxw three,zyxw one" ] || fail "one forgotten, the history is $(clip first)"
[ "$(launcher open)" = true ] || fail "forgetting one closed the launcher"
[ "$(launcher 'hits | length')" = 4 ] || fail "one forgotten, /clip shows $(launcher hits)"
wtype -k Escape
until_shown 0

# Paused: the mode says so, its row turned to go on.
[ "$("$binary" msg clipboard pause on | jq .paused)" = true ] || fail "it did not pause"
[ "$(clip paused)" = true ] || fail "the dump says paused is $(clip paused)"
"$binary" launcher open "/clip "
until_shown 1
sleep 0.6
shot paused
wtype -k Escape
until_shown 0
[ "$("$binary" msg clipboard pause toggle | jq .paused)" = false ] || fail "it stayed paused"
if "$binary" msg clipboard pause maybe >/dev/null 2>&1; then fail "pause took a word it does not know"; fi

# At rest it draws nothing.
sleep 0.5
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 1
[ $(($("$binary" msg stats | jq .frames) - frames)) -le 1 ] || fail "frames go on with the history at rest"

# Cleared: nothing left, in the file neither, and the mode says so.
[ "$("$binary" msg clipboard clear | jq .count)" = 0 ] || fail "it did not clear"
for _ in $(seq 30); do
	[ "$(jq '.entries | length' "$file" 2>/dev/null)" = 0 ] && break
	sleep 0.1
done
[ "$(jq '.entries | length' "$file")" = 0 ] || fail "cleared, the file has $(cat "$file")"
"$binary" launcher open "/clip "
until_shown 1
sleep 0.5
[ "$(launcher 'hits | join(",")')" = "do:pause" ] || fail "cleared, /clip shows $(launcher hits)"
shot empty
wtype -k Escape
until_shown 0

# Another program copies: the shell watches the clipboard, reads the text
# and keeps it, newest first.
printf 'zyxw four' | wl-copy
for _ in $(seq 30); do
	[ "$(clip count)" = 1 ] && break
	sleep 0.1
done
[ "$(clip count)" = 1 ] || fail "copied, the history is $(clip first)"
[ "$(clip 'first | join(",")')" = "zyxw four" ] || fail "copied, the history is $(clip first)"
[ "$("$binary" msg clipboard list | jq -r '.[0].line')" = "zyxw four" ] || fail "copied, the list is $(clip first)"

# Paused, a copy is not read.
"$binary" msg clipboard pause on >/dev/null
printf 'zyxw paused' | wl-copy
sleep 1
[ "$(clip count)" = 1 ] || fail "paused, the copy went in: $(clip first)"
"$binary" msg clipboard pause off >/dev/null

# A secret one, as a password manager marks it, is not read at all.
printf 'zyxw secret' | wl-copy --sensitive
sleep 1
[ "$(clip count)" = 1 ] || fail "the secret went in: $(clip first)"

# Copying a PNG image records it with dimensions and shows a thumbnail in /clip.
magick -size 32x24 xc:'#f3a17a' png:- | wl-copy -t image/png
for _ in $(seq 30); do
	[ "$(clip count)" = 2 ] && break
	sleep 0.1
done
[ "$(clip count)" = 2 ] || fail "image copy was not recorded: $(clip first)"
[ "$("$binary" msg clipboard list | jq -r '.[0].image | "\(.mime) \(.width)x\(.height)"')" = "image/png 32x24" ] ||
	fail "image metadata wrong: $("$binary" msg clipboard list)"
"$binary" launcher open "/clip "
until_shown 1
sleep 0.5
shot image-clip
wtype -k Escape
until_shown 0
