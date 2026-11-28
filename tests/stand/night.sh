# Night light: by msg and by the config its state changes as asked, the
# schedule turns it on and off at its times by the wall clock, and where the
# compositor will not have the outputs' colours set the state says so.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
night() { "$binary" msg dump | jq -r ".night.$1"; }
ask() { "$binary" msg night "$@" >/dev/null || fail "night $* failed"; }
# KEY VALUE WHY: waits a few seconds for the state to say so.
comes() {
	tries=0
	while [ "$(night "$1")" != "$2" ]; do
		tries=$((tries + 1))
		[ "$tries" -le 60 ] || fail "$3: $1 is $(night "$1"), not $2"
		sleep 0.1
	done
}

# As it starts: off, by hand, the screens as they are, nothing by the clock.
[ "$(night enabled)" = false ] || fail "enabled as it starts"
[ "$(night active)" = false ] || fail "active as it starts"
[ "$(night mode)" = manual ] || fail "the mode is $(night mode)"
[ "$(night temperature)" = 4000 ] || fail "the temperature is $(night temperature)"
[ "$(night shown)" = 6500 ] || fail "it shows $(night shown) as it starts"
[ "$(night next)" = null ] || fail "a timer by hand: $(night next)"
[ "$(night outputs | jq length)" = 0 ] || fail "outputs held while off"

printf '[night]\nfade = 0.5\n' >"$conf"
comes fade 0.5 "the config's fade"

offered=$(night offered)
shot day
day=$(pixel 700 450)

# On by msg: the state at once, the screens within the fade.
ask on
[ "$(night enabled)" = true ] || fail "not enabled after on"
[ "$(night active)" = true ] || fail "not active after on"
comes shown 4000 "on"
comes fading false "on"
if [ "$offered" = true ]; then
	comes 'outputs | length' 1 "an output taken"
	tries=0
	while [ "$(night 'outputs[0].size')" = 0 ] && [ "$(night 'outputs[0].failed')" = false ]; do
		tries=$((tries + 1))
		[ "$tries" -le 30 ] || fail "the compositor said nothing of the output's tables"
		sleep 0.1
	done
	if [ "$(night 'outputs[0].failed')" = true ]; then
		[ "$(night available)" = false ] || fail "refused, and still available"
		echo "gamma control: offered, refused for the output: not available here"
	else
		[ "$(night available)" = true ] || fail "tables taken, and not available"
		[ "$(night sets)" -ge 1 ] || fail "no tables set"
		shot warm
		if [ "$(pixel 700 450)" = "$day" ]; then
			echo "gamma control: $(night sets) tables of $(night 'outputs[0].size') set; the screenshot does not show them"
		else
			echo "gamma control: $(night sets) tables of $(night 'outputs[0].size') set; the screenshot shows them: $day to $(pixel 700 450)"
		fi
	fi
else
	[ "$(night available)" = false ] || fail "not offered, and available"
	[ "$(night sets)" = 0 ] || fail "tables set with no protocol"
	[ "$(night stepping)" = false ] || fail "a fade's timer with nothing to fade"
	echo "gamma control: not offered by this compositor: not available here"
fi

# Another temperature; one out of range, and a word it does not know, refused.
ask temperature 3000
[ "$(night temperature)" = 3000 ] || fail "the temperature is $(night temperature)"
comes shown 3000 "temperature"
"$binary" msg night temperature 500 >/dev/null 2>&1 && fail "500 K passed"
"$binary" msg night dim >/dev/null 2>&1 && fail "a made-up word passed"
[ "$(night temperature)" = 3000 ] || fail "a refused temperature changed it"

# Off: daylight again, the outputs given back. Toggled on and off.
ask off
[ "$(night active)" = false ] || fail "active after off"
comes shown 6500 "off"
comes fading false "off"
[ "$(night outputs | jq length)" = 0 ] || fail "outputs held after off: $(night outputs)"
ask toggle
[ "$(night active)" = true ] || fail "toggle did not turn it on"
ask toggle
[ "$(night active)" = false ] || fail "toggle did not turn it off"
comes shown 6500 "toggled off"

# By the config: on at its temperature; a temperature there is not, refused.
printf '[night]\nenabled = true\ntemperature = 3500\nfade = 0.5\n' >"$conf"
comes enabled true "the config"
[ "$(night active)" = true ] || fail "the config did not turn it on"
[ "$(night temperature)" = 3500 ] || fail "the config's temperature: $(night temperature)"
comes shown 3500 "the config"
printf '[night]\ntemperature = 500\n' >"$out/zyxw-cold.toml"
"$binary" validate "$out/zyxw-cold.toml" >/dev/null 2>&1 && fail "validate passed 500 K"

# A schedule over midnight, the clock pretended five seconds before each of
# its times: off before the evening, on as it comes, off in the morning.
printf '[night]\nenabled = true\nmode = "schedule"\nfrom = "20:00"\nuntil = "07:00"\nfade = 0.5\n' >"$conf"
comes mode schedule "the config's mode"
ask clock 19:59:55
[ "$(night active)" = false ] || fail "on before the evening"
comes shown 6500 "before the evening"
[ "$(night next)" -le 5 ] || fail "the evening is $(night next) s away"
comes active true "the evening"
comes shown 4000 "the evening"
[ "$(night next)" -gt 39000 ] || fail "the morning is $(night next) s away"
ask clock 06:59:55
[ "$(night active)" = true ] || fail "off before the morning"
comes active false "the morning"
comes shown 6500 "the morning"

# By hand against the schedule: on by day holds until the evening, where
# the schedule has it on anyway; off at night holds, the state saying so.
ask on
[ "$(night active)" = true ] || fail "on by day did nothing"
[ "$(night over)" = true ] || fail "on by day is not against the schedule: $(night over)"
ask clock 19:59:58
comes over null "the evening after a hand"
[ "$(night active)" = true ] || fail "off in the evening after on by day"
ask off
[ "$(night active)" = false ] || fail "off at night did nothing"
[ "$(night over)" = false ] || fail "off at night is not against the schedule: $(night over)"
[ "$(night enabled)" = true ] || fail "off at night took the schedule away"
comes shown 6500 "off at night"
comes fading false "off at night"

# Settled, with the schedule's timer hours away, it wakes nothing: only
# the asking itself does.
clear_of_minute
before=$("$binary" msg stats | jq .wakeups)
sleep 2
woke=$(($("$binary" msg stats | jq .wakeups) - before))
[ "$woke" -le 8 ] || fail "settled, it woke $woke times in 2 s"
echo "night light settled: $woke wakeups in 2 s (the asking included)"
