# The control center: opened by a word and by the bar's sound part; its
# sliders ask WirePlumber and the backlight; a tile switches the radios and
# shows what they say; a page comes over the tiles by a tile's arrow, grows
# as it is used, and Escape steps back, then closes. Open and settled, it
# draws nothing.
dump() { "$binary" msg dump; }
# What the control center says, or `jq-filter` of it.
cc() { dump | jq -c ".control | ${1:-.}"; }
# Waits up to two seconds for `jq-filter` on the dump to say `want`.
until_says() {
	for _ in $(seq 20); do
		[ "$(dump | jq -c "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(dump | jq -c "$1"), not $2"
}
batch() {
	printf '[{"id":40,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"default"},"metadata":[{"subject":0,"key":"default.audio.sink","type":"Spa:String:JSON","value":{"name":"speakers"}}]},{"id":65,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Sink","node.name":"speakers","node.description":"Speakers"},"params":{"Props":[{"channelVolumes":[%s,%s],"mute":%s}]}}}]\n' "$1" "$1" "$2" >>"$out/pw.json"
}
# The pointer to a share of the way along and down the rect `jq-filter` of
# the control center gives: `at .volume 0.75 0.5`.
at() {
	read -r x y <<EOT
$(cc | jq -r "$1 | \"\(.[0] + .[2] * $2 | floor) \(.[1] + .[3] * $3 | floor)\"")
EOT
	move "$x" "$y"
}
tile() { cc | jq -c ".tiles[] | select(.id == \"$1\") | .$2"; }
frames() { "$binary" msg stats | jq .frames; }
# Waits up to two seconds for wpctl to have been asked `line`.
asked() {
	for _ in $(seq 20); do
		grep -qx "$1" "$out/wpctl.log" && return 0
		sleep 0.1
	done
	fail "wpctl was not asked '$1', but: $(cat "$out/wpctl.log")"
}

batch 0.125 false
until_says .sound.volume 0.5
echo 0.40 >&4
[ "$(cc .open)" = false ] || fail "open before it was asked for: $(cc)"

# By a word: at its tiles, all the config names, each inside the panel.
"$binary" msg control open
until_says .control.open true
[ "$(cc .page)" = null ] || fail "opened at $(cc .page), not its tiles"
sleep 0.8
shot open
[ "$(cc '[.tiles[].id]')" = '["wifi","bluetooth","airplane","night","power","awake","probe"]' ] || fail "its tiles are $(cc '[.tiles[].id]')"
cc | jq -e '.rect as $r | [.settings, .volume, .brightness, .mute, (.tiles[].rect)] | all(. != null and .[0] >= $r[0] and .[1] >= $r[1] and .[0] + .[2] <= $r[0] + $r[2] + 0.5 and .[1] + .[3] <= $r[1] + $r[3] + 0.5)' >/dev/null ||
	fail "not all of it is inside it: $(cc)"
# Pages not written yet say so on their tiles.
[ "$(cc '[.tiles[] | select(.page == null and .id != "airplane" and .id != "awake") | .line] | all(. == "Not available")')" = true ] ||
	fail "a tile with no page says more: $(cc .tiles)"
# Longer than the services out of reach take to say so again: that changes
# nothing it shows. Clear of the minute's turn all the while.
[ "$(date +%S)" -lt 50 ] || sleep $((61 - $(date +%S)))
before=$(frames)
sleep 5.5
after=$(frames)
[ "$before" = "$after" ] || fail "open and settled, it drew $((after - before)) frames"

# The volume: a click three quarters along asks for about that much, and
# what PipeWire says next is where the slider is.
at .volume 0.75 0.5
click
sleep 0.3
asked=$(sed -n 's/^set-volume -l 1.00 @DEFAULT_AUDIO_SINK@ \([0-9]*\)%$/\1/p' "$out/wpctl.log" | tail -n 1)
[ -n "$asked" ] && [ "$asked" -ge 68 ] && [ "$asked" -le 82 ] || fail "the slider asked: $(cat "$out/wpctl.log")"
batch 0.421875 false
until_says .sound.volume 0.75
at .mute 0.5 0.5
click
asked 'set-mute @DEFAULT_AUDIO_SINK@ toggle'
# The backlight: a click a quarter along is heard back as about that.
at .brightness 0.25 0.5
click
sleep 0.4
dump | jq -e '.control.level >= 0.18 and .control.level <= 0.32' >/dev/null || fail "the backlight is at $(cc .level)"
# Dragging past the panel's edge keeps moving the slider, releasing outside
# leaves the panel open and lets go of the slider so later motion does not
# move it.
read -r sx sy ox oy <<EOT
$(cc | jq -r '.brightness as $b | .rect as $r | "\($b[0] + $b[2] * 0.5 | floor) \($b[1] + $b[3] * 0.5 | floor) \($r[0] - 40 | floor) \($b[1] + $b[3] * 0.5 | floor)"')
EOT
drag "$sx" "$sy" "$ox" "$oy"
sleep 0.3
[ "$(cc .open)" = true ] || fail "releasing a dragged slider outside closed the panel"
at .brightness 0.8 0.5
sleep 0.3
dump | jq -e '.control.level <= 0.05' >/dev/null || fail "the slider stuck after releasing outside: $(cc .level)"

# Airplane mode: its tile asks the radios, waits, and says what they say.
[ "$(tile airplane on)" = false ] || fail "airplane mode on at first"
at '(.tiles[] | select(.id == "airplane") | .rect)' 0.3 0.5
click
until_says '.control.tiles[2].on' true
until_says '.control.tiles[2].pending' false
sleep 0.5
shot airplane
click
until_says '.control.tiles[2].on' false

# A tile's arrow: its page over the tiles, the way back at its head.
at '(.tiles[] | select(.id == "probe") | .rect)' 0.94 0.5
click
until_says .control.page '"probe"'
sleep 0.6
shot page
[ "$(cc .back)" != null ] || fail "no way back on the page"
tall=$(cc '.rect[3]')
# Used, it grows.
read -r x y <<EOT
$(cc | jq -r '.pages.probe.press | "\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
click
until_says .control.pages.probe.pressed 2
sleep 0.5
cc | jq -e ".rect[3] > $tall" >/dev/null || fail "two lines more, and as tall as before: $(cc .rect)"
shot grown
# The pointer off the button it pressed, and its hover gone.
move 400 600
sleep 1.5
clear_of_minute
before=$(frames)
causes=$(dump | jq -c .redrawn)
sleep 1.5
after=$(frames)
[ "$before" = "$after" ] || fail "at a page and settled, it drew $((after - before)) frames: $causes then $(dump | jq -c .redrawn)"
# Escape steps back to the tiles, then closes.
wtype -k Escape
until_says .control.page null
[ "$(cc .open)" = true ] || fail "Escape on a page closed it all"
sleep 0.5
[ "$(tile probe line)" = '"Pressed 2"' ] || fail "the probe's tile says $(tile probe line)"
wtype -k Escape
until_says .control.open false

# By the bar's sound part: at the sound page once that is written, at the
# tiles until then; the same click again puts it away. Its command in the
# config still wins.
sleep 0.5
read -r x y <<EOT
$(dump | jq -r '.bars[0].sound | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$x" "$y"
click
until_says .control.open true
sleep 0.5
shot part
click
until_says .control.open false
printf '[bar.sound]\non_click = ["true"]\n' >>"$XDG_CONFIG_HOME/yokoso/config.toml"
sleep 0.6
click
sleep 0.4
[ "$(cc .open)" = false ] || fail "a part with a command of its own opened the control center"

# By words: a page by its name, toggled away; one that is not, refused.
"$binary" msg control toggle probe
until_says .control.page '"probe"'
"$binary" msg control toggle probe
until_says .control.open false
if "$binary" msg control open zyxw 2>/dev/null; then
	fail "a page that is not was opened"
fi
"$binary" control open
until_says .control.open true
"$binary" control close
until_says .control.open false
