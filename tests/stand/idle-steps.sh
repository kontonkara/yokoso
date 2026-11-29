# With no input the screens dim, then the lock is called, then the screens
# are asked off; input in between starts the count anew; kept awake, nothing
# is counted. The stand's niri is nested: of the screens going off only the
# asking is seen here, in the dump and in niri not refusing it.
idle() { "$binary" msg dump | jq -r ".idle | $1"; }
# until_idle FILTER WHY [TENTHS]: polls until the dump's idle says so.
until_idle() {
	for _ in $(seq "${3:-50}"); do
		[ "$(idle "$1")" = true ] && return 0
		sleep 0.1
	done
	fail "$2: $("$binary" msg dump | jq -c .idle)"
}
dims() { "$binary" msg dump | jq '[.surfaces[] | select(.key | startswith("Dim"))] | length'; }
dim_frames() { "$binary" msg dump | jq '[.surfaces[] | select(.key | startswith("Dim")) | .frames] | add'; }
locks() { wc -l <"$out/locks"; }
red() { printf '%d' "0x$(echo "$1" | cut -c2-3)"; }

# The config's steps are the ones counted, and none is due with input fresh.
move 700 450
[ "$(idle '[.steps[] | select(.counted) | .step] | join(" ")')" = "dim lock screens_off" ] || fail "not the three steps counted"
[ "$(idle '.steps[] | select(.step == "suspend") | .counted')" = false ] || fail "suspend counted though it is 0"
[ "$(idle '.steps | map(.after) | join(" ")')" = "2 3 4 0" ] || fail "not the config's seconds"
[ "$(idle '.awake or .idle')" = false ] || fail "awake or idle at the start"
[ "$(dims)" = 0 ] || fail "dimmed with input fresh"
shot fresh
lit=$(red "$(pixel 350 28)")
[ "$lit" -gt 0 ] || fail "the bar is black where it was to be compared"

# Dimmed first: a surface over the screen, dark once it has come, and then
# drawing nothing.
until_idle '.fired == ["dim"]' "no dimming after 2 s"
[ "$(locks)" = 0 ] || fail "locked as soon as dimmed"
[ "$(dims)" = 1 ] || fail "no surface for the dimming"
sleep 0.6
drawn=$(dim_frames)
shot dimmed
dark=$(red "$(pixel 350 28)")
[ "$dark" -lt "$lit" ] || fail "the screen is no darker dimmed: $dark, lit $lit"
[ "$(idle '.dim')" = 0.7 ] || fail "not as dark as the config says: $(idle '.dim')"

# Then the lock is called, once; then the screens are asked off, once.
until_idle '.fired == ["dim", "lock"] or .fired == ["dim", "lock", "screens_off"]' "no lock after 3 s"
for _ in $(seq 20); do
	[ "$(locks)" = 1 ] && break
	sleep 0.1
done
[ "$(locks)" = 1 ] || fail "the lock command ran $(locks) times, not once"
until_idle '.fired == ["dim", "lock", "screens_off"]' "the screens not asked off after 4 s"
[ "$(idle '.screens_off')" = 1 ] || fail "the screens asked off $(idle '.screens_off') times"
[ "$(idle '.idle')" = true ] || fail "not idle with every step due"
sleep 0.3
if log | grep -q "niri refused\|niri not reached"; then fail "niri did not take the screens off"; fi
[ "$(dim_frames)" = "$drawn" ] || fail "the dimming drew at rest: $(dim_frames) frames, $drawn before"

# Input: the dimming goes at once, nothing is due, the screens are back.
move 600 400
until_idle '.fired == [] and .idle == false and .dim == null' "input did not take the steps back" 20
[ "$(dims)" = 0 ] || fail "the dimming stayed after input"
sleep 0.3
shot back
[ "$(red "$(pixel 350 28)")" = "$lit" ] || fail "the screen is not as it was after input"

# Input in between starts the count anew: 1.6 s after the last of it
# nothing is due, though the first was 2.6 s ago.
sleep 1
move 700 450
sleep 1.5
[ "$(idle '.fired == []')" = true ] || fail "a step due 1.6 s after input"
until_idle '.fired == ["dim"]' "no dimming after input stopped again" 20

# Kept awake: the dimming goes, nothing is counted, and nothing comes.
[ "$("$binary" msg idle awake on | jq .awake)" = true ] || fail "not kept awake"
[ "$(idle '.awake and .fired == [] and .dim == null')" = true ] || fail "kept awake, still dimmed"
[ "$(idle '[.steps[] | select(.counted)] | length')" = 0 ] || fail "steps counted while kept awake"
"$binary" msg idle awake nonsense 2>/dev/null && fail "a made-up word passed"
called=$(locks)
sleep 3.5
[ "$(idle '.fired == []')" = true ] || fail "a step came while kept awake"
[ "$(locks)" = "$called" ] || fail "locked while kept awake"
[ "$(dims)" = 0 ] || fail "dimmed while kept awake"

# Let go, the steps count from then.
[ "$("$binary" msg idle awake toggle | jq .awake)" = false ] || fail "still kept awake"
[ "$(idle '[.steps[] | select(.counted)] | length')" = 3 ] || fail "the steps not counted again"
sleep 1.5
[ "$(idle '.fired == []')" = true ] || fail "a step due 1.5 s after being let go"
until_idle '.fired == ["dim"]' "no dimming after being let go" 20
move 500 500
until_idle '.fired == []' "input did not take the dimming back" 20

# The steps follow the config as it changes: all off, none is counted.
printf '[idle]\ndim = 0\nlock = 0\nscreens_off = 0\n' >"$XDG_CONFIG_HOME/yokoso/config.toml"
until_idle '[.steps[] | select(.counted)] | length == 0' "steps counted with all of them 0" 30
echo "idle: dimmed, locked once, screens asked off, back on input, held while kept awake"
