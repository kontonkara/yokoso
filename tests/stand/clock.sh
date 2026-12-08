# The clock's format changed to one with seconds while the shell runs: it
# ticks every second from then on, not from the next minute.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
says() { "$binary" msg dump | jq -r .time; }
sleep 0.3
# Clear of a minute's turning, which would tick the clock all the same.
if [ "$(date -u +%S)" -ge 50 ]; then
	sleep "$(awk "BEGIN { print 61 - $(date -u +%S) - $(date +%N) / 1e9 }")"
fi
printf '[bar.clock]\nformat = "%%H:%%M:%%S"\n' >"$conf"
sleep 0.5
first=$(says)
echo "$first" | grep -Eq '^[0-9]{2}:[0-9]{2}:[0-9]{2}$' || fail "the clock says $first, without seconds"
sleep 1.2
then=$(says)
[ "$then" != "$first" ] || fail "the clock stood at $first"
sleep 1.1
[ "$(says)" != "$then" ] || fail "the clock stood at $then"

# On the screen too, every second: each one's digits rolled in, never
# standing where they started.
read -r cx cw <<EOT
$("$binary" msg dump | jq -r '[.bars[] | select(.place | startswith("Screen")) | .clock][0] | "\(.[0] | floor) \(.[2] | ceil)"')
EOT
clock_seen() {
	# Past the half of a second: a roll begun at its start has ended.
	sleep "$(awk "BEGIN { f = $(date +%N) / 1e9; print (f < 0.6 ? 0.6 : 1.6) - f }")"
	shot "clock-$1"
	magick "$last_shot" -crop "$((cw + 40))x64+$((cx - 20))+0" +repage "$out/clock-$1-cut.png"
}
# Pixels plainly unlike between two: a digit that changed, not a sliver of
# one rolling in.
unlike() { magick compare -metric AE -fuzz 30% "$out/clock-$1-cut.png" "$out/clock-$2-cut.png" null: 2>&1 | cut -d" " -f1; }
clock_seen 0
for second in 1 2 3 4; do
	clock_seen "$second"
	[ "$(awk "BEGIN { print ($(unlike $((second - 1)) "$second") > 1) }")" = 1 ] ||
		fail "the screen showed the same clock two seconds running: clock-$second.png"
done

# Local .ics calendar events: marker dot and selected-day agenda in the calendar popup.
caldir=$HOME/zyxw-calendars
mkdir -p "$caldir"
today_ics=$(date +%Y%m%d)
cat >"$caldir/demo.ics" <<EOT
BEGIN:VCALENDAR
BEGIN:VEVENT
SUMMARY:Standup Sync
DTSTART:${today_ics}T103000
END:VEVENT
END:VCALENDAR
EOT
printf '[bar.clock]\ncalendars = ["%s"]\n' "$caldir" >"$conf"
sleep 0.5
read -r x y <<EOT
$("$binary" msg dump | jq -r '.bars[0].clock | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
sleep 0.5
shot calendar-events
[ "$("$binary" msg dump | jq -r '.popup.shows.events[0]')" = "Standup Sync" ] ||
	fail "calendar popup events: $("$binary" msg dump | jq -c .popup)"
