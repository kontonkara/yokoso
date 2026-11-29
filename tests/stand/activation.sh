# Activation tokens: what the shell starts, or sends an application to
# show, takes the focus. An application with a window open and not in
# front is started again from the launcher: the token in the new one's
# environment, handed to the one running, brings its window to the front;
# by Return and by a click on its row. A command and the settings window
# are started with one too. A tray item is given a token before a click
# reaches it, a notification's app before its action, from a toast and
# from the history: each good for the same. A token made up brings
# nothing anywhere.
dump() { "$binary" msg dump; }
launcher() { dump | jq -r ".launcher.$1"; }
shown() { dump | jq '[.surfaces[] | select(.key | test("Launcher"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the launcher's surface is $(shown), not $1"
}
# The launcher open with `text`, its first row the one named.
find() {
	"$binary" launcher open "$1"
	until_shown 1
	for _ in $(seq 30); do
		[ "$(launcher 'hits[0]')" = "$2" ] && break
		sleep 0.1
	done
	[ "$(launcher 'hits[0]')" = "$2" ] || fail "for $1 the launcher found $(launcher hits)"
	sleep 0.4
}
until_there() {
	for _ in $(seq 40); do
		[ -s "$1" ] && return 0
		sleep 0.1
	done
	fail "$1 was not written"
}
focused() { niri msg -j windows | jq -r '.[] | select(.is_focused) | .app_id'; }
until_focused() {
	for _ in $(seq 40); do
		[ "$(focused)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "$2: the focus is on $(focused), not $1"
}
# The other window in front again, by niri itself.
back() {
	niri msg action focus-window --id "$(niri msg -j windows | jq '.[] | select(.app_id == "zyxw-two") | .id')"
	until_focused zyxw-two "sent back"
}
# The last token the window running was handed.
handed() { sed -n 's/^token //p' "$out/zyxw-one.log" | tail -n 1; }
# The window running handed `token`, as its application started again
# with it would: it comes to the front, and not before, the other one in
# front still once a panel that had the keys has given them back.
front_by() {
	[ -n "$1" ] || fail "$2: an empty token"
	until_focused zyxw-two "$2: before its token is used"
	XDG_ACTIVATION_TOKEN=$1 "$window" zyxw-one
	until_focused zyxw-one "$2"
}
# What the shell said to apps since `mark`, by name, in order.
mark() { marked=$(wc -l <"$out/signals.log"); }
said() {
	tail -n "+$((marked + 1))" "$out/signals.log" |
		sed -n 's/.*member=\(ActivationToken\|ActionInvoked\|NotificationClosed\)$/\1/p' | tr '\n' ' '
}
until_said() {
	for _ in $(seq 30); do
		[ "$(said)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "$2: the app heard '$(said)', not '$1'"
}
told() { tail -n "+$((marked + 1))" "$out/signals.log" | grep -A2 'member=ActivationToken' | sed -n 's/^ *string "\(.*\)"$/\1/p'; }
notify() {
	busctl --user call org.freedesktop.Notifications /org/freedesktop/Notifications \
		org.freedesktop.Notifications Notify 'susssasa{sv}i' "$@" >/dev/null
}

# Two windows, the second in front.
for name in zyxw-one zyxw-two; do
	"$window" "$name" >"$out/$name.log" 2>&1 &
	own $!
	until_focused "$name" "a window just opened"
done
apps=$XDG_DATA_HOME/applications
mkdir -p "$apps"
cat >"$out/env.sh" <<'EOT'
#!/bin/sh
echo "${XDG_ACTIVATION_TOKEN-none} ${DESKTOP_STARTUP_ID-none}" >"$0.said"
EOT
chmod +x "$out/env.sh"
printf '[Desktop Entry]\nType=Application\nName=Zyxw One\nExec=%s zyxw-one\n' "$window" >"$apps/zyxw-one.desktop"
printf '[Desktop Entry]\nType=Application\nName=Zyxw Env\nExec=%s\n' "$out/env.sh" >"$apps/zyxw-env.desktop"

# From the launcher, by Return.
find "zyxw one" zyxw-one
wtype -k Return
until_focused zyxw-one "started again from the launcher"
[ -n "$(handed)" ] || fail "the launcher gave it no token: $(cat "$out/zyxw-one.log")"
until_shown 0
shot front
# And by a click on its row, the first of the list at the panel's foot.
back
first=$(handed)
find "zyxw one" zyxw-one
read -r x y <<EOT
$(launcher 'shape | "\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] - 8 - 8 * 48 + 24 | floor)"')
EOT
move "$x" "$y"
click
until_focused zyxw-one "started again by a click in the launcher"
[ -n "$(handed)" ] && [ "$(handed)" != "$first" ] || fail "a click gave it no token of its own: $(cat "$out/zyxw-one.log")"
until_shown 0
# The token is in both variables, the same; a command is run with one.
find "zyxw env" zyxw-env
wtype -k Return
until_there "$out/env.sh.said"
read -r token id <"$out/env.sh.said"
[ "$token" != none ] && [ -n "$token" ] && [ "$token" = "$id" ] || fail "it was started with: $(cat "$out/env.sh.said")"
until_shown 0
find ">printenv XDG_ACTIVATION_TOKEN >$out/command.said" "run:printenv XDG_ACTIVATION_TOKEN >$out/command.said"
wtype -k Return
until_there "$out/command.said"
until_shown 0

# A token made up, and none at all: nothing comes to the front.
back
XDG_ACTIVATION_TOKEN=zyxw-made-up "$window" zyxw-one
env -u XDG_ACTIVATION_TOKEN "$window" zyxw-one
sleep 0.5
[ "$(tail -n 2 "$out/zyxw-one.log" | tr '\n' ' ')" = "token zyxw-made-up token  " ] || fail "it heard: $(cat "$out/zyxw-one.log")"
[ "$(focused)" = zyxw-two ] || fail "a token made up moved the focus to $(focused)"

# A tray item: the token first, then the click; and the token is good.
"$fake_tray" "$out/tray.log" >"$out/fake_tray.log" 2>&1 &
own $!
for _ in $(seq 50); do
	[ "$(dump | jq '.tray | length')" = 1 ] && break
	sleep 0.1
done
sleep 0.3
read -r x y <<EOT
$(dump | jq -r '.bars[0].tray[0] | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
for _ in $(seq 30); do
	grep -qx activate "$out/tray.log" && break
	sleep 0.1
done
[ "$(grep -v registered "$out/tray.log" | sed 's/^token ..*/token/' | tr '\n' ' ')" = "token activate " ] ||
	fail "the item heard: $(cat "$out/tray.log")"
front_by "$(sed -n 's/^token //p' "$out/tray.log")" "by a tray item's token"

# A toast's action: the token, then the action, then that it closed; and
# the token is good.
back
notify Chat 0 "" "Ann" "Are we still on?" 2 default Open 0 0
for _ in $(seq 40); do
	[ "$(dump | jq '.notifications.toasts | length')" = 1 ] && break
	sleep 0.1
done
sleep 0.5
shot toast
read -r x y <<EOT
$(dump | jq -r '.notifications.toast_rects[0] | "\(.[0] + 1400 - 380 + 100 | floor) \(.[1] + 8 + 40 + 40 | floor)"')
EOT
mark
move "$x" "$y"
click
until_said "ActivationToken ActionInvoked NotificationClosed " "a toast pressed"
front_by "$(told)" "by a toast's token"
# The same from the history, once the toast has gone by itself.
back
notify Mail 0 "" "Letter" "From the bank" 2 default Open 0 300
for _ in $(seq 40); do
	[ "$(dump | jq -c '[.notifications.toasts, (.notifications.list | length)]')" = '[[],1]' ] && break
	sleep 0.1
done
sleep 0.5
read -r x y <<EOT
$(dump | jq -r '.bars[0].notifications | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
for _ in $(seq 40); do
	[ "$(dump | jq '.popup.shows.history')" = 2 ] && break
	sleep 0.1
done
sleep 0.5
read -r x y <<EOT
$(dump | jq -r '.popup.to | "\(.[0] + .[2] - 200 | floor) \(.[1] + 10 + 52 + 52 + 26 | floor)"')
EOT
mark
move "$x" "$y"
click
until_said "ActivationToken ActionInvoked NotificationClosed " "a row of the history pressed"
front_by "$(told)" "by the history's token"

# The settings window, started from the launcher, has one as well.
find "/set height" setting:bar.height
wtype -k Return
until_focused yokoso-settings "the settings window"
pid=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')
tr '\0' '\n' <"/proc/$pid/environ" | grep -q '^XDG_ACTIVATION_TOKEN=.' || fail "the settings window was started with no token"
wtype -k Escape
sleep 0.5
