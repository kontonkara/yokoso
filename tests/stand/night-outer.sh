# Night light on the outer compositor, which has wlr-gamma-control: an
# output's tables are taken while it is on, set where the output can have
# them, taken for an output that comes meanwhile, and given back when off.
night() { "$binary" msg dump | jq -r ".night.$1"; }
ask() { "$binary" msg night "$@" >/dev/null || fail "night $* failed"; }
comes() {
	tries=0
	while [ "$(night "$1")" != "$2" ]; do
		tries=$((tries + 1))
		[ "$tries" -le 60 ] || fail "$3: $1 is $(night "$1"), not $2"
		sleep 0.1
	done
}
# Waits until the compositor has said of every output taken either how long
# its tables are or that it will not have them set.
answered() {
	tries=0
	until "$binary" msg dump | jq -e '.night.outputs | all(.size > 0 or .failed)' >/dev/null; do
		tries=$((tries + 1))
		[ "$tries" -le 30 ] || fail "the compositor said nothing of an output's tables: $(night outputs)"
		sleep 0.1
	done
}

[ "$(night offered)" = true ] || fail "the outer compositor's gamma control was not found"
[ "$(night outputs | jq length)" = 0 ] || fail "outputs held while off"
shot day
day=$(pixel 700 450)

ask temperature 3000
ask on
comes 'outputs | length' 1 "an output taken"
answered
comes shown 3000 "on"
comes stepping false "on"
if [ "$(night 'outputs[0].failed')" = true ]; then
	[ "$(night available)" = false ] || fail "refused, and still available"
	[ "$(night sets)" = 0 ] || fail "tables set for an output that refused them"
	echo "gamma control: offered, refused for this output: not available here"
else
	size=$(night 'outputs[0].size')
	[ "$(night available)" = true ] || fail "tables taken, and not available"
	[ "$(night sets)" -ge 2 ] || fail "a fade set $(night sets) tables"
	shot warm
	if [ "$(pixel 700 450)" = "$day" ]; then
		echo "gamma control: $(night sets) tables of $size set; the screenshot does not show them"
	else
		echo "gamma control: $(night sets) tables of $size set; the screenshot shows them: $day to $(pixel 700 450)"
	fi
fi
log | grep -qi 'protocol error\|panicked' && fail "the compositor or the shell broke: $(log | tail -n 5)"

# An output that comes while it is on is taken too, and let go with it.
swaymsg -q create_output
comes 'outputs | length' 2 "an output added"
answered
added=$(swaymsg -t get_outputs | jq -r '.[-1].name')
swaymsg -q output "$added" unplug
comes 'outputs | length' 1 "the output gone"

# Off: every output given back; settled, nothing wakes.
ask off
comes shown 6500 "off"
comes stepping false "off"
[ "$(night outputs | jq length)" = 0 ] || fail "outputs held after off: $(night outputs)"
"$binary" msg ping >/dev/null || fail "the shell went with its outputs' tables"
clear_of_minute
before=$("$binary" msg stats | jq .wakeups)
sleep 2
woke=$(($("$binary" msg stats | jq .wakeups) - before))
[ "$woke" -le 8 ] || fail "settled, it woke $woke times in 2 s"
