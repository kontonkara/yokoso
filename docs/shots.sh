#!/bin/sh
# Regenerates the documentation screenshots in docs/pictures/ on the headless
# stand using the default dark Material theme and peach accent.
#
#   nix develop -c docs/shots.sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

cargo build -q --release --bin yokoso --example fake_greetd

binary=$root/target/release/yokoso
pics=$root/docs/pictures
mkdir -p "$pics"

work=$(mktemp -d "${XDG_RUNTIME_DIR:-/tmp}/yokoso-docs-shots.XXXXXX")
cleanup() { rm -rf "$work"; }
trap cleanup EXIT

# A subtle dark gradient wallpaper (SVG) so surfaces and frosted fills stand out.
wall=$work/wallpaper.svg
cat >"$wall" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1400 900">
  <defs>
    <radialGradient id="g1" cx="22%" cy="28%" r="65%">
      <stop offset="0%" stop-color="#3a2d28"/>
      <stop offset="55%" stop-color="#1b1817"/>
      <stop offset="100%" stop-color="#111010"/>
    </radialGradient>
    <radialGradient id="g2" cx="82%" cy="76%" r="55%">
      <stop offset="0%" stop-color="#36241d" stop-opacity="0.75"/>
      <stop offset="100%" stop-color="#111010" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="1400" height="900" fill="url(#g1)"/>
  <rect width="1400" height="900" fill="url(#g2)"/>
</svg>
SVG

# --- 1. Shell screenshots: desktop, launcher, notifications, settings ---
cat >"$work/shell.before.sh" <<EOF
cat >"\$XDG_CONFIG_HOME/yokoso/config.toml" <<TOML
[look]
palette = "material"
theme = "dark"

[wallpaper]
path = "$wall"
fit = "cover"
TOML

mkdir -p "\$XDG_DATA_HOME/applications"
for app in \
  "firefox|Firefox|Web Browser|firefox" \
  "kitty|Kitty|Terminal Emulator|kitty" \
  "code|Visual Studio Code|Code Editor|code" \
  "files|Files|File Manager|nautilus" \
  "music|Music|Audio Player|music" \
  "notes|Notes|Markdown Notes|notes"; do
  IFS='|' read -r id name comment exec_cmd <<APP
\$app
APP
  cat >"\$XDG_DATA_HOME/applications/\$id.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=\$name
Comment=\$comment
Exec=\$exec_cmd
DESKTOP
done
EOF

cat >"$work/shell.sh" <<'EOF'
notify() {
	busctl --user call org.freedesktop.Notifications /org/freedesktop/Notifications \
		org.freedesktop.Notifications Notify 'susssasa{sv}i' "$@" >/dev/null
}

# Let the wallpaper and bar settle.
sleep 0.8

# Desktop hero: bar + control center.
"$binary" msg control open >/dev/null
move 1399 899
sleep 0.6
shot desktop

# Close control center, send two notifications (one expires into history, one stays as a toast),
# then open notification history to show both.
"$binary" msg control close >/dev/null
sleep 0.4
notify Mail 0 "" "Release 0.2.0" "All checks passed on main." 2 default Open 0 500
notify Chat 0 "" "Alex" "Are we still on for coffee at four?" 4 default Open reply Reply 0 500
sleep 0.9
read -r nx ny <<POS
$("$binary" msg dump | jq -r '.bars[0].notifications | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
POS
move "$nx" "$ny"
click
move 1399 899
sleep 0.6
shot notifications
move "$nx" "$ny"
click
move 1399 899
sleep 0.4

# Launcher.
"$binary" msg launcher open >/dev/null
move 1399 899
sleep 0.6
shot launcher
"$binary" msg launcher close >/dev/null
sleep 0.4

# Settings window.
"$binary" msg settings look >/dev/null
for _ in $(seq 50); do
	[ "$("$binary" msg --settings dump 2>/dev/null | jq -r .page)" = "look" ] && break
	sleep 0.1
done
pid=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .pid')
[ -n "$pid" ] && own "$pid"
move 1399 899
sleep 0.6
shot settings
[ -n "$pid" ] && kill "$pid" 2>/dev/null || true
sleep 0.3

# Live toasts.
notify Mail 0 "" "Release 0.2.0" "All checks passed on main." 2 default Open 0 0
notify Chat 0 "" "Alex" "Are we still on for coffee at four?" 4 default Open reply Reply 0 0
sleep 0.6
shot toasts
EOF

tests/stand.sh "$binary" "$work/out-shell" "$work/shell.sh"

# --- 2. Greeter screenshot ---
cat >"$work/greeter.before.sh" <<EOF
export GREETD_SOCK="\$XDG_RUNTIME_DIR/docs-greetd.sock"
"\$(dirname "\$binary")/examples/fake_greetd" "\$GREETD_SOCK" "\$out/started.json" >"\$out/fake_greetd.log" 2>&1 &
others="\${others:-} \$!"
for _ in \$(seq 50); do
	[ -S "\$GREETD_SOCK" ] && break
	sleep 0.1
done
mkdir -p "\$XDG_DATA_HOME/wayland-sessions"
printf '[Desktop Entry]\nName=niri\nExec=niri-session\nType=Application\n' >"\$XDG_DATA_HOME/wayland-sessions/niri.desktop"
cat >"\$XDG_CONFIG_HOME/yokoso/config.toml" <<TOML
[look]
palette = "material"
theme = "dark"

[wallpaper]
path = "$wall"
fit = "cover"

[greeter]
user = "alex"
session = "niri"
show_users = false
TOML
shell_args="greeter"
may_quit=1
EOF

cat >"$work/greeter.sh" <<'EOF'
move 1399 899
sleep 1.0
shot greeter
EOF

tests/stand.sh "$binary" "$work/out-greeter" "$work/greeter.sh"

for name in desktop toasts notifications launcher settings; do
	cp "$work/out-shell/$name.png" "$pics/$name.png"
done
cp "$work/out-greeter/greeter.png" "$pics/greeter.png"

ls -lh "$pics"
