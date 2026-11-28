# The sound page's state and what it asks: three outputs, a microphone, an
# application playing and one recording, as PipeWire says them; the default,
# a volume and a mute asked of WirePlumber by id, a volume held under the
# limit.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
state() { "$binary" msg control sound state; }
sound() { "$binary" msg control sound "$@"; }
# Waits for `wpctl` to have been asked exactly $1.
asked() {
	for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
		if grep -qxF -- "$1" "$out/wpctl.log"; then return 0; fi
		sleep 0.1
	done
	return 1
}
# Waits for the jq filter $1 to hold of the state.
heard() {
	for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
		if [ "$(state | jq -c "$1")" = true ]; then return 0; fi
		sleep 0.1
	done
	return 1
}
node() {
	printf '{"id":%s,"type":"PipeWire:Interface:Node","info":{"state":"running","props":%s,"params":{"Props":[{"channelVolumes":[%s,%s],"mute":%s}]}}}' "$1" "$2" "$3" "$3" "$4"
}
default() {
	printf '{"id":40,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"default"},"metadata":[{"subject":0,"key":"default.audio.%s","type":"Spa:String:JSON","value":{"name":"%s"}}]}' "$1" "$2"
}
say() { printf '[%s]\n' "$1" >>"$out/pw.json"; }

heard '[.outputs, .inputs, .streams] | map(length) == [0,0,0]' || fail "nothing said, and still: $(state)"

say "$(default sink zyxw-speakers),$(default source zyxw-mic),\
$(node 65 '{"media.class":"Audio/Sink","node.name":"zyxw-speakers","node.description":"Zyxw Speakers"}' 0.125 false),\
$(node 70 '{"media.class":"Audio/Sink","node.name":"zyxw-phones","node.description":"Zyxw Headphones"}' 1.0 true),\
$(node 72 '{"media.class":"Audio/Sink","node.name":"zyxw-hdmi","node.description":"Zyxw HDMI"}' 0.343 false),\
$(node 80 '{"media.class":"Audio/Source","node.name":"zyxw-mic","node.description":"Zyxw Microphone"}' 1.0 false),\
$(node 101 '{"media.class":"Stream/Output/Audio","application.name":"Zyxw Player","application.icon-name":"zyxw-player","media.name":"A song"}' 0.027 false),\
$(node 102 '{"media.class":"Stream/Input/Audio","application.name":"Zyxw Call","application.process.binary":"zyxwcall"}' 1.0 false)"

# The devices by name, the default of each marked, volumes as heard.
heard '.outputs | map([.id, .description, .volume, .muted, .default]) ==
	[[72,"Zyxw HDMI",70,false,false],[70,"Zyxw Headphones",100,true,false],[65,"Zyxw Speakers",50,false,true]]' ||
	fail "the outputs: $(state | jq -c .outputs)"
heard '.inputs | map([.id, .description, .default]) == [[80,"Zyxw Microphone",true]]' ||
	fail "the inputs: $(state | jq -c .inputs)"
heard '.streams | map([.id, .app, .icon, .title, .volume, .muted, .recording]) ==
	[[101,"Zyxw Player","zyxw-player","A song",30,false,false],[102,"Zyxw Call","zyxwcall","",100,false,true]]' ||
	fail "the streams: $(state | jq -c .streams)"
heard '.max == 100' || fail "the limit: $(state | jq .max)"
# The dump has the same, and the bar still its default output.
[ "$("$binary" msg dump | jq -c .mixer)" = "$(state | jq -c .)" ] || fail "the dump's mixer is another"
[ "$("$binary" msg dump | jq -r .sound.name)" = zyxw-speakers ] || fail "the bar lost its output"

# Another output chosen, a volume set, an application muted: each by its id.
sound default 70 >/dev/null || fail "choosing the headphones failed"
asked 'set-default 70' || fail "the default asked: $(cat "$out/wpctl.log")"
sound default 80 >/dev/null || fail "choosing the microphone failed"
asked 'set-default 80' || fail "the input asked: $(cat "$out/wpctl.log")"
[ "$(sound volume 65 45 | jq -c '[.id, .volume, .limit] == [65,45,100]')" = true ] || fail "a volume answered: $(sound volume 65 45)"
asked 'set-volume -l 1.00 65 0.45' || fail "the volume asked: $(cat "$out/wpctl.log")"
sound volume 101 20% >/dev/null
asked 'set-volume -l 1.00 101 0.20' || fail "the player's volume asked: $(cat "$out/wpctl.log")"
sound mute 101 >/dev/null
asked 'set-mute 101 1' || fail "the player's mute asked: $(cat "$out/wpctl.log")"
sound mute 70 >/dev/null
asked 'set-mute 70 0' || fail "the muted headphones toggled asked: $(cat "$out/wpctl.log")"
sound mute 80 on >/dev/null
asked 'set-mute 80 1' || fail "the microphone's mute asked: $(cat "$out/wpctl.log")"

# The limit holds: no louder than full unless the config lets it, then no
# louder than that; a microphone never past full; nothing past 150.
sound volume 65 140 >/dev/null
asked 'set-volume -l 1.00 65 1.00' || fail "past the limit asked: $(cat "$out/wpctl.log")"
printf '[bar.sound]\nmax = 130.0\n' >"$conf"
heard '.max == 130' || fail "the limit did not follow the config: $(state | jq .max)"
sound volume 65 140 >/dev/null
asked 'set-volume -l 1.30 65 1.30' || fail "past the raised limit asked: $(cat "$out/wpctl.log")"
sound volume 101 120 >/dev/null
asked 'set-volume -l 1.30 101 1.20' || fail "under the raised limit asked: $(cat "$out/wpctl.log")"
sound volume 80 140 >/dev/null
asked 'set-volume -l 1.00 80 1.00' || fail "the microphone past full asked: $(cat "$out/wpctl.log")"
printf '[bar.sound]\nmax = 400.0\n' >"$conf"
heard '.max == 150' || fail "a limit past the loudest: $(state | jq .max)"
sound volume 65 400 >/dev/null
asked 'set-volume -l 1.50 65 1.50' || fail "past the loudest asked: $(cat "$out/wpctl.log")"

# What is not there is asked nothing, and a stream is no default.
before=$(wc -l <"$out/wpctl.log")
if sound volume 999 10 >/dev/null 2>&1; then fail "a volume for nothing passed"; fi
if sound default 101 >/dev/null 2>&1; then fail "a stream made the default"; fi
if sound volume 65 >/dev/null 2>&1; then fail "a volume with no number passed"; fi
if sound louder >/dev/null 2>&1; then fail "a made-up word passed"; fi
sleep 0.3
[ "$(wc -l <"$out/wpctl.log")" = "$before" ] || fail "wpctl was asked for nothing there: $(tail -n 3 "$out/wpctl.log")"

# What PipeWire says next shows: the default moved, a volume changed, the
# player gone.
say "$(default sink zyxw-phones),\
$(node 70 '{"media.class":"Audio/Sink","node.name":"zyxw-phones","node.description":"Zyxw Headphones"}' 0.216 false),\
{\"id\":101,\"info\":null}"
heard '.outputs | map(select(.default) | [.id, .volume, .muted]) == [[70,60,false]]' ||
	fail "the default did not move: $(state | jq -c .outputs)"
heard '.streams | map(.id) == [102]' || fail "the player stayed: $(state | jq -c .streams)"
shot mixer
