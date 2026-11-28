# The launcher: opened by a command, in the middle of the screen; what is
# typed goes to its search at once and finds applications; the arrows
# choose, Return starts the one chosen and closes it; Escape, and a press
# off it, close it too.
apps=$XDG_DATA_HOME/applications
mkdir -p "$apps"
cat >"$out/started.sh" <<'EOT'
#!/bin/sh
echo "$@" >"$0.args"
EOT
chmod +x "$out/started.sh"
for name in Alpha Beta; do
	cat >"$apps/zyxw-$name.desktop" <<EOT
[Desktop Entry]
Type=Application
Name=Zyxw $name
GenericName=Zyxw thing $name
Exec=$out/started.sh $name
EOT
done
launcher() { "$binary" msg dump | jq -r ".launcher.$1"; }
shown() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Launcher"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the launcher's surface is $(shown), not $1"
}
sleep 0.3
"$binary" launcher || fail "the command failed"
until_shown 1
sleep 0.6
[ "$(launcher open)" = true ] || fail "it did not open"
# In the middle across.
read -r x w <<EOT
$(launcher 'shape | "\(.[0]) \(.[2])"')
EOT
mid=$(awk "BEGIN { print int($x + $w / 2) }")
[ "$((mid - 700))" -le 2 ] && [ "$((700 - mid))" -le 2 ] || fail "it is not in the middle: $x $w"
shot open
# Typed at once, without a click: the search has the keys.
wtype "zyxw"
sleep 0.4
[ "$(launcher query)" = zyxw ] || fail "the search has $(launcher query)"
[ "$(launcher 'hits | join(",")')" = "zyxw-Alpha,zyxw-Beta" ] || fail "it found $(launcher 'hits | join(",")')"
shot found
wtype -k Down
sleep 0.2
[ "$(launcher chosen)" = 1 ] || fail "Down chose $(launcher chosen)"
wtype -k Return
for _ in $(seq 30); do
	[ -s "$out/started.sh.args" ] && break
	sleep 0.1
done
[ "$(cat "$out/started.sh.args" 2>/dev/null)" = Beta ] || fail "Return started $(cat "$out/started.sh.args" 2>/dev/null)"
until_shown 0
[ "$(launcher open)" = false ] || fail "it stayed open after a start"
# Again, with text: Escape closes it.
"$binary" launcher open "zyxw al"
until_shown 1
sleep 0.5
[ "$(launcher query)" = "zyxw al" ] || fail "opened with text, the search has $(launcher query)"
wtype -k Escape
until_shown 0
# And a press off it.
"$binary" launcher toggle
until_shown 1
sleep 0.6
move 100 800
click
until_shown 0
