# The settings window from the shell: the right button on the bar where
# nothing takes it, the gear in the history, and `msg settings`; the window
# killed, the shell does not notice.
dump() { "$binary" msg dump; }
popup() { dump | jq -c ".popup${1:+.$1}"; }
centre() { jq -r "\"\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)\""; }
on_bar() { dump | jq -c ".bars[0].$1" | jq -r '"\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"'; }
page() { "$binary" msg --settings dump 2>/dev/null | jq -r .page; }
until_page() {
	for _ in $(seq 50); do
		[ "$(page)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the settings window is at $(page), not $1"
}
sleep 0.3

# The right button on the bar between its parts: its own menu.
move 450 28
click right
sleep 0.6
[ "$(popup 'shows.menu')" = '["Bar settings…"]' ] || fail "the bar's menu came as $(popup shows)"
shot menu
read -r x y <<EOT
$(popup 'rows[0]' | centre)
EOT
move "$x" "$y"
click
until_page bar
[ "$(popup)" = null ] || [ "$(popup open)" = false ] || fail "the menu stayed: $(popup)"
pid=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')
[ -n "$pid" ] || fail "no settings window"
own "$pid"
shot window

# The right button on a part is the part's, not the bar's.
read -r bx by <<EOT
$(on_bar clock)
EOT
move "$bx" "$by"
click right
sleep 0.6
[ "$(popup 'shows.menu')" != '["Bar settings…"]' ] || fail "the bar's menu came from the clock"
# Close the clock's panel if right-click opened one.
if [ "$(popup)" != null ]; then
	click
	sleep 0.4
fi

# The gear in the history: the same window, at notifications.
read -r nx ny <<EOT
$(on_bar notifications)
EOT
move "$nx" "$ny"
click
sleep 0.8
read -r gx gy <<EOT
$(popup 'shows.settings' | centre)
EOT
move "$gx" "$gy"
click
until_page notifications
[ "$(niri msg -j windows | jq '[.[] | select(.app_id == "yokoso-settings")] | length')" = 1 ] || fail "a second window"

# The gear in the control center: the same window, at control.
"$binary" msg control open >/dev/null
sleep 0.8
read -r cx cy <<EOT
$(dump | jq -c '.control.settings' | centre)
EOT
move "$cx" "$cy"
click
until_page control
[ "$(niri msg -j windows | jq '[.[] | select(.app_id == "yokoso-settings")] | length')" = 1 ] || fail "a second window"

# By a word to the shell.
"$binary" msg settings look >/dev/null
until_page look

# Killed: the shell goes on as if nothing happened.
[ "$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')" = "$pid" ] ||
	fail "the window opened at first is gone"
kill -9 "$pid"
sleep 0.5
[ "$(dump | jq -r .notifications.serving)" = true ] || fail "the shell stopped serving notifications"
"$binary" msg ping >/dev/null || fail "the shell does not answer"
sleep 1
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 1.5
[ $(($("$binary" msg stats | jq .frames) - frames)) -le 1 ] || fail "the shell draws on after the window was killed"
