# The control center's page: the panel's tiles, in their order, off and back;
# its width; and the night light's warmth, its moment, and its stretch of the
# day—all written to overrides.toml and taken by the shell at once.
. "${script%/*}/settings.inc"
tiles() { bar 'control.tiles | map(.id) | join(",")'; }
until_tiles() {
	for _ in $(seq 30); do
		[ "$(tiles)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the shell's tiles are $(tiles), not $1"
}
with_bar
float
sleep 0.4
[ "$(dump page)" = control ] || fail "it opened at $(dump page)"
until_tiles "wifi,bluetooth,airplane,night,power,awake"
shot page

# One off the panel by its cross: gone from the shell's too.
press tile-remove.night
grep -q '^tiles = \["wifi", "bluetooth", "airplane", "power", "awake"\]$' "$conf/overrides.toml" ||
	fail "the tiles are written as $(grep tiles "$conf/overrides.toml")"
until_tiles "wifi,bluetooth,airplane,power,awake"

# One moved down by the arrows: the next takes its place.
press tile.wifi 0.3
wtype -k Down
sleep 0.3
[ "$(dump 'control.tiles | join(",")')" = "bluetooth,wifi,airplane,power,awake" ] ||
	fail "moved, the page's tiles are $(dump 'control.tiles | join(",")')"
until_tiles "bluetooth,wifi,airplane,power,awake"

# Back, at the end, from the Add menu.
pick tile-add 0
sleep 0.3
[ "$(dump 'control.tiles | join(",")')" = "bluetooth,wifi,airplane,power,awake,night" ] ||
	fail "added, the page's tiles are $(dump 'control.tiles | join(",")')"
until_tiles "bluetooth,wifi,airplane,power,awake,night"
shot tiles

# Its width, near the slider's start: as wide as the slider steps.
press control.width 0.02
grep -qE '^width = [0-9]+\.0$' "$conf/overrides.toml" || fail "the width is written as $(grep width "$conf/overrides.toml")"

# The night light: warmer, and for a moment on, then back by itself.
press night.temperature 0.02
grep -qE '^temperature = [0-9]{4}$' "$conf/overrides.toml" || fail "the warmth is written as $(grep temperature "$conf/overrides.toml")"
press try-night
for _ in $(seq 20); do
	[ "$(bar night.active)" = true ] && break
	sleep 0.1
done
[ "$(bar night.active)" = true ] || fail "the night light did not come on for a moment"
shot warm
for _ in $(seq 60); do
	[ "$(bar night.active)" = false ] && break
	sleep 0.1
done
[ "$(bar night.active)" = false ] || fail "the night light stayed on"

# On a schedule, its stretch of the day moved: the end from seven to half
# past eight.
pick night.mode 1
grep -q '^mode = "schedule"$' "$conf/overrides.toml" || fail "the mode is written as $(grep mode "$conf/overrides.toml")"
day_at() {
	seen night-day
	read -r wx wy <<EOT2
$(origin)
EOT2
	"$binary" msg --settings dump | jq -r ".rects[\"night-day\"] | \"\\($wx + .[0] + 22 + ($1 / 1440) * (.[2] - 44) | floor) \\($wy + .[1] + 34 | floor)\""
}
read -r sx sy <<EOT
$(day_at 420)
EOT
read -r ex ey <<EOT
$(day_at 510)
EOT
drag "$sx" "$sy" "$ex" "$ey"
grep -q '^until = "08:30"$' "$conf/overrides.toml" || fail "dragged, the end is $(grep until "$conf/overrides.toml")"
for _ in $(seq 30); do
	[ "$(bar night.until)" = "08:30" ] && break
	sleep 0.1
done
[ "$(bar night.until)" = "08:30" ] || fail "the shell's night light ends at $(bar night.until)"
shot schedule
