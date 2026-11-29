# Without activation tokens, where the compositor knows none: everything
# goes on as it would with one. What the launcher starts has no
# token in its environment, not even the one the shell itself was started
# with; a tray item hears the click alone, a notification's app its action
# alone.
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
apps=$XDG_DATA_HOME/applications
mkdir -p "$apps"
cat >"$out/env.sh" <<'EOT'
#!/bin/sh
echo "${XDG_ACTIVATION_TOKEN-none} ${DESKTOP_STARTUP_ID-none}" >"$0.said"
EOT
chmod +x "$out/env.sh"
printf '[Desktop Entry]\nType=Application\nName=Zyxw Env\nExec=%s\n' "$out/env.sh" >"$apps/zyxw-env.desktop"
sleep 0.3
"$binary" launcher open "zyxw env"
until_shown 1
for _ in $(seq 30); do
	[ "$(launcher 'hits[0]')" = zyxw-env ] && break
	sleep 0.1
done
[ "$(launcher 'hits[0]')" = zyxw-env ] || fail "the launcher found $(launcher hits)"
sleep 0.4
wtype -k Return
for _ in $(seq 30); do
	[ -s "$out/env.sh.said" ] && break
	sleep 0.1
done
[ "$(cat "$out/env.sh.said" 2>/dev/null)" = "none none" ] || fail "it was started with: $(cat "$out/env.sh.said" 2>/dev/null)"
until_shown 0

# A tray item: the click, and no token before it.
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
[ "$(grep -v registered "$out/tray.log" | tr '\n' ' ')" = "activate " ] || fail "the item heard: $(cat "$out/tray.log")"

# A toast's action: the action, then that it closed, and no token.
busctl --user call org.freedesktop.Notifications /org/freedesktop/Notifications \
	org.freedesktop.Notifications Notify 'susssasa{sv}i' Chat 0 "" "Ann" "Are we still on?" 2 default Open 0 0 >/dev/null
for _ in $(seq 40); do
	[ "$(dump | jq '.notifications.toasts | length')" = 1 ] && break
	sleep 0.1
done
sleep 0.5
read -r x y <<EOT
$(dump | jq -r '.notifications.toast_rects[0] | "\(.[0] + 1400 - 380 + 100 | floor) \(.[1] + 8 + 40 + 40 | floor)"')
EOT
move "$x" "$y"
click
said() { sed -n 's/.*member=\(ActivationToken\|ActionInvoked\|NotificationClosed\)$/\1/p' "$out/signals.log" | tr '\n' ' '; }
for _ in $(seq 30); do
	[ "$(said)" = "ActionInvoked NotificationClosed " ] && break
	sleep 0.1
done
[ "$(said)" = "ActionInvoked NotificationClosed " ] || fail "the app heard: $(said)"
