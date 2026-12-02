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
# Typed on from the end of it.
wtype "pha"
sleep 0.3
[ "$(launcher query)" = "zyxw alpha" ] || fail "typed on, the search has $(launcher query)"
wtype -k Escape
until_shown 0
# And a press off it.
"$binary" launcher toggle
until_shown 1
sleep 0.6
move 100 800
click
until_shown 0

# Modes. A window of its own to find, and one more in front of it.
display="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
for n in 1 2; do
	mkdir -p "$out/run-$n"
	XDG_RUNTIME_DIR="$out/run-$n" WAYLAND_DISPLAY="$display" env -u __EGL_VENDOR_LIBRARY_FILENAMES \
		"$binary" probe --window >"$out/window-$n.log" 2>&1 &
	own $!
	for _ in $(seq 50); do
		[ "$(niri msg -j windows | jq length)" -ge "$n" ] && break
		sleep 0.1
	done
done
sleep 0.5
first=$(niri msg -j windows | jq '[.[] | select(.is_focused | not)][0].id')
"$binary" launcher
until_shown 1
sleep 0.5
# A lone slash: the modes.
wtype "/"
sleep 0.3
[ "$(launcher 'hits | join(",")')" = "mode:Apps,mode:Windows,mode:Calc,mode:Emoji,mode:Files,mode:Settings,mode:Capture,mode:Clipboard,mode:Wallpaper" ] || fail "a slash lists $(launcher 'hits | join(",")')"
# A prefix and a space: to its mode, the rest left to type.
wtype "win "
sleep 0.4
[ "$(launcher mode)" = Windows ] && [ "$(launcher query)" = "" ] || fail "/win went to $(launcher mode) with $(launcher query)"
[ "$(launcher 'hits | length')" = 2 ] || fail "two windows, found $(launcher hits)"
shot windows
# Tab and Ctrl+1: the tabs.
wtype -k Tab
sleep 0.3
[ "$(launcher mode)" = Calc ] || fail "Tab went to $(launcher mode)"
wtype -M shift -k Tab -m shift
sleep 0.3
[ "$(launcher mode)" = Windows ] || fail "Shift+Tab went to $(launcher mode)"
wtype -M ctrl 1 -m ctrl
sleep 0.3
[ "$(launcher mode)" = Apps ] || fail "Ctrl+1 went to $(launcher mode)"
wtype -M ctrl 2 -m ctrl
sleep 0.3
[ "$(launcher mode)" = Windows ] || fail "Ctrl+2 went to $(launcher mode)"
# The window not in front, gone to: the focused one is last.
[ "$(launcher 'hits[0]')" = "window:$first" ] || fail "the first window is $(launcher 'hits[0]'), not $first"
wtype -k Return
until_shown 0
[ "$(niri msg -j focused-window | jq .id)" = "$first" ] || fail "Return did not go to window $first"
# > runs what follows; ? looks it up on the web.
"$binary" launcher open ">touch $out/ran"
until_shown 1
sleep 0.3
[ "$(launcher 'hits | join(",")')" = "run:touch $out/ran" ] || fail "> found $(launcher hits)"
wtype -k Return
until_shown 0
for _ in $(seq 20); do
	[ -e "$out/ran" ] && break
	sleep 0.1
done
[ -e "$out/ran" ] || fail "the command did not run"
"$binary" launcher open "?niri layouts"
until_shown 1
sleep 0.3
[ "$(launcher 'hits | join(",")')" = "web:niri layouts" ] || fail "? found $(launcher hits)"
wtype -k Escape
until_shown 0

# A sum: worked out, first; Return copies what it comes to.
"$binary" launcher open "2 + 2 * 3"
until_shown 1
sleep 0.3
[ "$(launcher 'hits[0]')" = "calc:8" ] || fail "the sum came to $(launcher 'hits[0]')"
shot sum
wtype -k Return
until_shown 0
[ "$(wl-paste --no-newline)" = 8 ] || fail "copied $(wl-paste --no-newline)"
# Its own tab, by its prefix: only the sum there.
"$binary" launcher open "/calc sqrt(16) ^ 2"
until_shown 1
sleep 0.3
[ "$(launcher mode)" = Calc ] && [ "$(launcher 'hits | join(",")')" = "calc:16" ] ||
	fail "/calc went to $(launcher mode) with $(launcher hits)"
wtype -k Escape
until_shown 0

# Emoji: by name; Return copies it (and types it, where wtype is); picked,
# it comes first after.
"$binary" launcher open "/emoji party popper"
until_shown 1
sleep 0.3
[ "$(launcher mode)" = Emoji ] && [ "$(launcher 'hits[0]')" = "emoji:🎉" ] ||
	fail "/emoji party popper went to $(launcher mode) with $(launcher 'hits[0]')"
shot emoji
wtype -k Return
until_shown 0
[ "$(wl-paste --no-newline)" = "🎉" ] || fail "copied $(wl-paste --no-newline)"
"$binary" launcher open "/emoji "
until_shown 1
sleep 0.3
[ "$(launcher 'hits[0]')" = "emoji:🎉" ] || fail "the one picked is not first: $(launcher 'hits[0]')"
wtype -k Escape
until_shown 0

# Files: under the folder set, found by name once listed; folders too.
mkdir -p "$out/files/notes/zyxw-old" "$out/files/.hidden"
: >"$out/files/notes/zyxw-plan.md"
: >"$out/files/zyxw-report.ods"
: >"$out/files/.hidden/zyxw-secret"
printf '[launcher]\nfiles = "%s"\n' "$out/files" >"$XDG_CONFIG_HOME/yokoso/config.toml"
sleep 1
"$binary" launcher open "/file zyxw"
until_shown 1
for _ in $(seq 30); do
	[ "$(launcher 'hits | length')" -ge 3 ] && break
	sleep 0.1
done
[ "$(launcher mode)" = Files ] || fail "/file went to $(launcher mode)"
[ "$(launcher 'hits | map(sub(".*/"; "")) | join(",")')" = "zyxw-report.ods,zyxw-old,zyxw-plan.md" ] ||
	fail "files found: $(launcher hits)"
sleep 0.4
shot files
wtype -k Escape
until_shown 0

# The shell's own settings: by their names, under the applications too;
# Return opens the settings window at the one chosen, marked.
"$binary" launcher open "height"
until_shown 1
sleep 0.3
launcher hits | grep -q '"setting:bar.height"' || fail "under the applications, no setting: $(launcher hits)"
wtype -k Escape
until_shown 0
"$binary" launcher open "/set height"
until_shown 1
sleep 0.3
[ "$(launcher mode)" = Settings ] && [ "$(launcher 'hits[0]')" = "setting:bar.height" ] ||
	fail "/set height went to $(launcher mode) with $(launcher hits)"
shot settings
wtype -k Return
until_shown 0
for _ in $(seq 50); do
	[ "$("$binary" msg --settings dump 2>/dev/null | jq -r .marked)" = bar.height ] && break
	sleep 0.1
done
[ "$("$binary" msg --settings dump | jq -r '"\(.page) \(.marked)"')" = "bar bar.height" ] ||
	fail "the settings window is at $("$binary" msg --settings dump | jq -r '"\(.page) \(.marked)"')"
wtype -k Escape
sleep 0.5

# Typed on after a turn: a prefix, Tab, a tab's digit all leave the keys
# with the search.
"$binary" launcher open
until_shown 1
sleep 0.4
wtype "/emoji "
sleep 0.3
wtype "party"
sleep 0.3
[ "$(launcher mode)" = Emoji ] && [ "$(launcher query)" = party ] ||
	fail "typed after /emoji, it is in $(launcher mode) with $(launcher query)"
wtype -k Tab
sleep 0.3
wtype "s"
sleep 0.3
[ "$(launcher mode)" = Files ] && [ "$(launcher query)" = partys ] ||
	fail "typed after Tab, it is in $(launcher mode) with $(launcher query)"
wtype -M ctrl 3 -m ctrl
sleep 0.3
wtype -k BackSpace -k BackSpace -k BackSpace -k BackSpace -k BackSpace -k BackSpace -k BackSpace "1+1"
sleep 0.3
[ "$(launcher mode)" = Calc ] && [ "$(launcher query)" = 1+1 ] ||
	fail "typed after Ctrl+3, it is in $(launcher mode) with $(launcher query)"
wtype -k Escape
until_shown 0

# A press on the panel off the search (its edge, the list's empty end)
# leaves the keys with the search.
"$binary" launcher open "zyxw"
until_shown 1
sleep 0.5
read -r x y w h <<EOT
$(launcher 'shape | "\(.[0] | floor) \(.[1] | floor) \(.[2] | floor) \(.[3] | floor)"')
EOT
move $((x + 4)) $((y + h - 4))
click
sleep 0.2
wtype "a"
sleep 0.3
move $((x + w / 2)) $((y + h - 30))
click
sleep 0.2
wtype "b"
sleep 0.3
[ "$(launcher query)" = zyxwab ] || fail "typed after a press on the panel, the search has $(launcher query)"
wtype -k Escape
until_shown 0

# The clipboard in the search: Ctrl+V pastes, Ctrl+X cuts to it.
wl-copy "2+3"
"$binary" launcher open
until_shown 1
sleep 0.4
wtype -M ctrl v -m ctrl
sleep 0.4
[ "$(launcher query)" = 2+3 ] && [ "$(launcher 'hits[0]')" = calc:5 ] ||
	fail "pasted, the search has $(launcher query) and finds $(launcher 'hits[0]')"
wtype -M ctrl a -m ctrl
wtype -M ctrl x -m ctrl
sleep 0.4
[ "$(launcher query)" = "" ] && [ "$(wl-paste --no-newline)" = 2+3 ] ||
	fail "cut, the search has $(launcher query) and the clipboard $(wl-paste --no-newline)"
wtype -k Escape
until_shown 0
