# The bar floats at the top of the screen, as tall as asked and as far from
# the edges; windows open below it; it hides and comes back on a word.
dump() { "$binary" msg dump; }
sleep 0.3
shot bar
read -r w h <<EOT
$(dump | jq -r '.surfaces[0].size | "\(.[0]) \(.[1])"')
EOT
[ "$w" = $((1400 - 16)) ] && [ "$h" = 40 ] || fail "the bar is ${w}x$h, not 1384x40"
# Its color from 8 pixels in, nothing of it in the margin above.
inside=$(pixel 700 28)
[ "$inside" != "$(pixel 700 3)" ] || fail "nothing at the bar's place: $inside"
[ "$(pixel 4 28)" = "$(pixel 700 3)" ] || fail "the bar reaches the screen's side"
# The clock says the time, in the middle.
[ "$(dump | jq -r .time)" = "$(date +%H:%M)" ] || fail "the clock says $(dump | jq -r .time)"
read -r cx cw <<EOT
$(dump | jq -r '.bars[0].clock | "\(.[0]) \(.[2])"')
EOT
middle=$(awk "BEGIN { print int($cx + $cw / 2 + 8) }")
[ $((middle - 700)) -le 1 ] && [ $((700 - middle)) -le 1 ] || fail "the clock is not in the middle: $middle"
# A window opens below the bar, not under it: as tall as the screen less
# the bar, its margin and niri's two gaps. The window's own socket goes
# elsewhere, or it would meet the bar's.
mkdir -p "$out/window-run"
display="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
XDG_RUNTIME_DIR="$out/window-run" WAYLAND_DISPLAY="$display" env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" probe --window >"$out/window.log" 2>&1 &
own $!
for _ in $(seq 50); do
	niri msg -j windows | jq -e 'length > 0' >/dev/null && break
	sleep 0.1
done
tall=$(niri msg -j windows | jq '.[0].layout.tile_size[1] | floor')
[ "$tall" -le $((900 - 48 - 2 * 16)) ] || fail "a window reaches under the bar: $tall tall"
# Hidden, and back; the wallpaper stays, as it is not the bar.
"$binary" msg bar hide >/dev/null
sleep 0.3
[ "$(dump | jq '[.surfaces[] | select(.key | test("Wallpaper") | not)] | length')" = 0 ] || fail "the hidden bar still shows"
"$binary" msg bar show >/dev/null
sleep 0.5
[ "$(dump | jq '[.surfaces[] | select(.key | test("Wallpaper") | not)] | length')" = 1 ] || fail "the bar did not come back"
# At rest, nothing is drawn: no frames but the clock's, once a minute, and
# that rolls in: measured clear of a minute's turning.
sleep 1.2
clear_of_minute
frames=$("$binary" msg stats | jq .frames)
sleep 2
now=$("$binary" msg stats | jq .frames)
[ $((now - frames)) -le 1 ] || fail "$((now - frames)) frames in 2 s at rest"

# Vertical left bar with cached weather module (zero network calls) and popup anchoring.
mkdir -p "$XDG_CACHE_HOME/yokoso"
now_epoch=$(date +%s)
cat >"$XDG_CACHE_HOME/yokoso/weather.json" <<EOT
{"fetched":$now_epoch,"lat":48.85,"lon":2.35,"temp_c":18.4,"feels_c":17.1,"humidity":62,"wind_kmh":12.6,"code":0,"is_day":true,"days":[{"date":"2026-12-08","code":0,"min_c":11.0,"max_c":19.0},{"date":"2026-12-09","code":2,"min_c":9.5,"max_c":17.5},{"date":"2026-12-10","code":61,"min_c":8.0,"max_c":14.0},{"date":"2026-12-11","code":3,"min_c":10.0,"max_c":16.0}]}
EOT
cat >"$XDG_CONFIG_HOME/yokoso/config.toml" <<'EOT'
[bar]
position = "left"
height = 46
left = ["launcher", "workspaces"]
center = ["clock", "weather"]
right = ["network", "sound", "battery", "control", "notifications"]

[bar.weather]
latitude = 48.85
longitude = 2.35
EOT
sleep 0.6
read -r vw vh <<EOT
$(dump | jq -r '.surfaces[] | select(.key | test("Screen")) | .size | "\(.[0]) \(.[1])"')
EOT
[ "$vw" = 46 ] && [ "$vh" = $((900 - 16)) ] || fail "left vertical bar is ${vw}x${vh}, not 46x884"
shot bar-left
read -r wx wy <<EOT
$(dump | jq -r '.bars[0].weather | "\((8 + .[0] + .[2] / 2) | floor) \((8 + .[1] + .[3] / 2) | floor)"')
EOT
move "$wx" "$wy"
click
sleep 0.6
read -r px py <<EOT
$(dump | jq -r '.popup.to | "\(.[0] | floor) \(.[1] | floor)"')
EOT
[ "$(dump | jq -r '.popup.open')" = true ] || fail "weather popup did not open on left vertical bar"
[ "$px" -ge 54 ] || fail "weather popup on left bar opened at x=$px, overlapping bar"
[ "$(dump | jq -r '.popup.shows.weather.temp_c')" = "18.4" ] || fail "weather popup missing cached data: $(dump | jq -c .popup.shows)"
shot bar-left-weather
# Close popup, switch to right vertical bar, open calendar popup on the left of the right bar.
move 700 450
click
sleep 0.5
sed -i 's/position = "left"/position = "right"/' "$XDG_CONFIG_HOME/yokoso/config.toml"
sleep 0.6
read -r rw rh <<EOT
$(dump | jq -r '.surfaces[] | select(.key | test("Screen")) | .size | "\(.[0]) \(.[1])"')
EOT
[ "$rw" = 46 ] && [ "$rh" = $((900 - 16)) ] || fail "right vertical bar is ${rw}x${rh}, not 46x884"
read -r rcx rcy <<EOT
$(dump | jq -r '.bars[0].clock | "\((1400 - 8 - 46 + .[0] + .[2] / 2) | floor) \((8 + .[1] + .[3] / 2) | floor)"')
EOT
move "$rcx" "$rcy"
click
sleep 0.6
read -r rpx rpw <<EOT
$(dump | jq -r '.popup.to | "\(.[0] | floor) \(.[2] | floor)"')
EOT
[ "$(dump | jq -r '.popup.open')" = true ] || fail "calendar popup did not open on right vertical bar"
[ $((rpx + rpw)) -le $((1400 - 8 - 46)) ] || fail "calendar popup on right bar overlaps bar: x=$rpx w=$rpw"
shot bar-right-calendar
