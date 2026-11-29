# Screenshots and recording. A screen asked for: niri is asked with a path
# in the folder set, the file lands there and a notification of the shell's
# own tells of it. The launcher's capture mode lists what may be taken. A
# recording starts the recorder set with its file, shows its part on the
# bar, and a click there stops it: the file is told of. A recorder that
# dies by itself is noticed.
dump() { "$binary" msg dump; }
state() { dump | jq -r ".shot.$1"; }
told() { dump | jq -c '[.notifications.list[] | select(.app == "Capture") | .summary]'; }
until_state() {
	for _ in $(seq 50); do
		[ "$(state "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "shot.$1 is $(state "$1"), not $2"
}
until_told() {
	for _ in $(seq 50); do
		[ "$(told)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "told $(told), not $1"
}
sleep 0.3
[ "$(state recording)" = false ] || fail "a recording at the start"

# A screenshot of the screen, by the command.
"$binary" shot screen >/dev/null || fail "the command failed"
[ "$(state asked.ScreenshotScreen.write_to_disk)" = true ] || fail "niri was asked $(state asked)"
asked=$(state asked.ScreenshotScreen.path)
case $asked in
"$out/shots/Screenshot from "*.png) ;;
*) fail "the path asked is $asked" ;;
esac
for _ in $(seq 50); do
	[ -s "$asked" ] && break
	sleep 0.1
done
[ -s "$asked" ] || fail "niri saved no screenshot: $(grep -i 'niri\|capture' "$out/shell.log" | tail -n 3)"
until_state last "$asked"
until_told '["Screenshot saved"]'
[ "$(dump | jq -r '[.notifications.list[] | select(.app == "Capture")][0].body')" = "${asked##*/}" ] || fail "the notification does not name the file"
sleep 0.5
shot saved
# Its button Copy path puts the file's path on the clipboard.
left=$((1400 - 380))
top=$((8 + 40))
for _ in $(seq 30); do
	rect=$(dump | jq -r '[.notifications.toast_actions[] | select(.key == "copy")][0].rect')
	[ "${rect:-null}" != null ] && break
	sleep 0.1
done
[ "${rect:-null}" != null ] ||
	fail "the toast has no Copy path button: $(dump | jq -c '{toasts: .notifications.toasts, actions: .notifications.toast_actions, notes: [.notifications.list[] | {id, actions}]}')"
read -r x y <<EOT
$(printf '%s' "$rect" | jq -r "\"\(.[0] + $left + .[2] / 2 | floor) \(.[1] + $top + .[3] / 2 | floor)\"")
EOT
move "$x" "$y"
click
for _ in $(seq 30); do
	[ "$(wl-paste --no-newline 2>/dev/null)" = "$asked" ] && break
	sleep 0.1
done
[ "$(wl-paste --no-newline 2>/dev/null)" = "$asked" ] ||
	fail "Copy path put $(wl-paste --no-newline 2>/dev/null | head -c 40) on the clipboard, not the path"
"$binary" msg shot all >/dev/null 2>&1 && fail "a kind unknown was taken"

# The launcher's capture mode: what may be taken, and after the delay set.
"$binary" msg notifications clear >/dev/null
"$binary" launcher open "/shot " >/dev/null
for _ in $(seq 40); do
	[ "$(dump | jq -r .launcher.mode)" = Capture ] && break
	sleep 0.1
done
rows=$(dump | jq -c .launcher.hits)
[ "$rows" = '["shot:area","shot:screen","shot:window","shot:record","shot:area 3","shot:screen 3","shot:window 3","shot:folder"]' ] || fail "the rows are $rows"
sleep 0.6
shot capture
# Its tab fits in the launcher beside the others.
dump | jq -e '.shot.tab != null and .shot.tab[0] + .shot.tab[2] <= .launcher.shape[0] + .launcher.shape[2] - 8' >/dev/null || fail "the tab $(state tab) is cut off in $(dump | jq -c .launcher.shape)"
# Its recording row, found by name and used: the recorder runs with its file.
wtype "rec"
sleep 0.3
[ "$(dump | jq -c .launcher.hits)" = '["shot:record"]' ] || fail "typing found $(dump | jq -c .launcher.hits)"
wtype -k Return
until_state recording true
video=$(state file)
case $video in
"$out/videos/Recording from "*.mp4) ;;
*) fail "the recording's file is $video" ;;
esac
for _ in $(seq 30); do
	[ -s "$out/zyxw-recorder.args" ] && break
	sleep 0.1
done
[ "$(cat "$out/zyxw-recorder.args")" = "$video" ] || fail "the recorder ran with $(cat "$out/zyxw-recorder.args")"
for _ in $(seq 30); do
	[ "$(state part)" != null ] && break
	sleep 0.1
done
[ "$(state part)" != null ] || fail "no part on the bar while recording"
sleep 0.5
shot recording
# The launcher offers to stop it now.
"$binary" launcher open "/shot " >/dev/null
for _ in $(seq 40); do
	[ "$(dump | jq -r .launcher.mode)" = Capture ] && break
	sleep 0.1
done
dump | jq -e '.launcher.hits | index("shot:stop") != null and index("shot:record") == null' >/dev/null || fail "recording, the rows are $(dump | jq -c .launcher.hits)"
"$binary" launcher close >/dev/null
sleep 0.5
# A click on the part stops it: the recorder ends its file, told of.
read -r x y <<EOT
$(dump | jq -r '.shot.part | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
until_state recording false
[ "$(cat "$video")" = recorded ] || fail "the recorder was not interrupted to end its file"
until_state last "$video"
until_told '["Recording saved"]'
move 700 600
for _ in $(seq 30); do
	[ "$(state part)" = null ] && break
	sleep 0.1
done
[ "$(state part)" = null ] || fail "the part stayed after the recording"

# A recorder that dies leaves no file: noticed, and said.
"$binary" msg notifications clear >/dev/null
"$binary" msg shot record >/dev/null || fail "the recording did not start again"
until_state recording true
sleep 0.3
kill -TERM "$(cat "$out/zyxw-recorder.pid")"
until_state recording false
until_told '["Recording failed"]'
sleep 0.5
shot failed

# At rest again, the toasts gone, nothing is drawn.
"$binary" msg notifications clear >/dev/null
for _ in $(seq 150); do
	[ "$(dump | jq -c '.surfaces | map(select(.key | test("Toasts"))) | length')" = 0 ] && break
	sleep 0.1
done
sleep 1
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 2
now=$("$binary" msg stats | jq .frames)
[ $((now - frames)) -le 1 ] || fail "$((now - frames)) frames in 2 s at rest"
