# The battery as UPower has it, a stand-in on the stand's bus: its
# percentage and how it charges, in the part and in its words on resting,
# followed as UPower says they change; a change that shows nowhere draws
# nothing; a click runs what the config says it opens. Without a battery,
# and without UPower, there is no part; with them back, it is back.
dump() { "$binary" msg dump; }
upower() { busctl --system call org.freedesktop.UPower /org/freedesktop/UPower org.yokoso.Stand "$@"; }
frames() { "$binary" msg stats | jq .frames; }
# Waits up to `seconds`, two unless said, for `jq-filter` on the dump to
# say `want`.
until_says() {
	for _ in $(seq $((${3:-2} * 10))); do
		[ "$(dump | jq -c "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(dump | jq -c "$1"), not $2"
}
# The part's rectangle on the screen: across, down, wide, high.
part() { dump | jq -r '.bars[0].battery | "\(8 + .[0] | floor) \(8 + .[1] | floor) \(.[2] | ceil) \(.[3] | ceil)"'; }
# Whether the part's place plainly differs between two pictures.
unlike() {
	differ=$(magick compare -metric AE "$out/$1.png" "$out/$2.png" -crop "${w}x${h}+$x+$y" null: 2>&1 | cut -d' ' -f1)
	[ "$(awk "BEGIN { print ($differ > 20) }")" = 1 ]
}

until_says .battery.charge '"Discharging"'
until_says '.battery.percentage? == 70' true
until_says .battery.about '"70%, 3 h 30 min left · 12.0 W"'
[ "$(dump | jq -c '.bars[0].battery')" != null ] || fail "a battery, and no part for it"
read -r x y w h <<EOT
$(part)
EOT
sleep 0.3
shot discharging

# Plugged in: the bolt comes before the icon, and the part is wider by it.
upower Set 'a{sv}' 4 Percentage d 40 State u 1 TimeToFull x 2400 TimeToEmpty x 0
until_says .battery.charge '"Charging"'
until_says '.battery.percentage? == 40' true
until_says .battery.about '"40%, full in 40 min · 12.0 W"'
sleep 0.4
read -r _ _ wider _ <<EOT
$(part)
EOT
[ "$wider" -gt "$w" ] || fail "charging, the part is $wider wide, as the $w before: no bolt"
shot charging
unlike discharging charging || fail "the screen shows the same battery at 70% and at 40%, charging"

# Low and running down, then full.
upower Set 'a{sv}' 3 Percentage d 9 State u 2 TimeToFull x 0
until_says .battery.about '"9% · 12.0 W"'
sleep 0.4
shot low
unlike charging low || fail "the screen shows the same battery charging at 40% and at 9%"
upower Set 'a{sv}' 3 Percentage d 100 State u 4 EnergyRate d 0
until_says .battery.about '"Full"'
sleep 0.4
shot full
unlike low full || fail "the screen shows the same battery at 9% and full"

# What shows nowhere, as the power it draws, is read and draws nothing; nor
# does the same said again.
clear_of_minute
before=$(frames)
upower Set 'a{sv}' 2 State u 2 EnergyRate d 7.5
until_says .battery.about '"100% · 7.5 W"'
upower Set 'a{sv}' 1 EnergyRate d 7.5
sleep 0.3
shown=$(frames)
upower Set 'a{sv}' 1 EnergyRate d 8.5
until_says .battery.about '"100% · 8.5 W"'
sleep 0.3
[ "$(frames)" = "$shown" ] || fail "the power drawn changed, nothing to show, and the bar drew $(($(frames) - shown)) frames"
[ "$shown" != "$before" ] || fail "full to running down, and the bar did not draw"

# Its words on resting, on a strip below the bar.
upower Set 'a{sv}' 3 Percentage d 86 TimeToEmpty x 7500 EnergyRate d 8.42
until_says .battery.about '"86%, 2 h 5 min left · 8.4 W"'
read -r x y w h <<EOT
$(part)
EOT
move $((x + w / 2)) $((y + h / 2))
sleep 1.2
[ "$(dump | jq .tips)" = 1 ] || fail "no tooltip after resting"
shot tooltip
below=$((8 + 40 + 12))
[ "$(pixel $((x + w / 2)) "$below")" != "$(pixel 4 "$below")" ] || fail "nothing below the bar where the tooltip is"

# A click opens what the config says.
printf '[bar.battery]\non_click = ["touch", "%s/clicked"]\n' "$out" >"$XDG_CONFIG_HOME/yokoso/config.toml"
sleep 0.5
click
sleep 0.3
[ -e "$out/clicked" ] || fail "a click did not run what the config says"
move 700 600

# No battery, as on a desktop: no part. Back, and it is back.
upower Set 'a{sv}' 1 IsPresent b false
until_says .battery '"NoBattery"'
until_says '.bars[0].battery' null
shot none
upower Set 'a{sv}' 1 IsPresent b true
until_says '.battery.percentage? == 86' true
until_says '.bars[0].battery != null' true

# UPower gone: nothing is known, and no part. Started again, it is found
# within the few seconds the shell waits between tries.
kill "$upower_pid"
until_says .battery '"Unknown"'
until_says '.bars[0].battery' null
"$fake_upower" >"$out/fake_upower-again.log" 2>&1 &
own $!
until_says '.battery.percentage? == 70' true 8
until_says '.bars[0].battery != null' true
