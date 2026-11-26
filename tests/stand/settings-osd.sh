# The OSD page: what it shows and for how long, written to overrides.toml
# and taken by the shell at once; a pill on a press shows what it would.
. "${script%/*}/settings.inc"
with_bar
float
sleep 0.4
[ "$(dump page)" = osd ] || fail "it opened at $(dump page)"

# The pill as it is: the volume first.
press try-osd
sleep 0.3
bar osd.shows | grep -q '^Volume' || fail "the pill shows $(bar osd.shows)"
shot volume

# The volume hidden: written, the shell takes it, the pill shows the next.
press show.volume
sleep 0.5
grep -q '^hidden = \["volume"\]$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
sleep 2
press try-osd
sleep 0.3
bar osd.shows | grep -q '^Mic' || fail "with the volume hidden the pill shows $(bar osd.shows)"
shot mic
[ "$(dump 'rects["osd.hidden.reset"]')" != null ] || fail "no way back on what is hidden"

# Shown again: the key is gone, as it is the default.
press show.volume
sleep 0.4
grep -q 'hidden' "$conf/overrides.toml" && fail "shown again, overrides.toml has: $(cat "$conf/overrides.toml")"

# How long: near the slider's start, in tenths of a second.
press osd.duration 0.02
sleep 0.4
grep -qE '^duration = 0\.[5-9]$' "$conf/overrides.toml" || fail "the duration is written as $(grep duration "$conf/overrides.toml")"
shot changed
