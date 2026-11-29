# The clipboard's page: whether what is copied is remembered, how much of
# it and where, written to overrides.toml and taken by the shell at once.
. "${script%/*}/settings.inc"
with_bar
float
sleep 0.4
[ "$(dump page)" = clipboard ] || fail "it opened at $(dump page)"
shot page
file=$XDG_STATE_HOME/yokoso/clipboard.json
[ "$(bar clipboard.count)" = 1 ] || fail "the history kept is $(bar clipboard)"
[ -s "$file" ] || fail "the history is not on disk"

# Not to outlast the shell: the file goes, what is remembered stays.
press clipboard.keep
sleep 0.5
grep -q '^keep = false$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
for _ in $(seq 40); do
	[ ! -e "$file" ] && break
	sleep 0.1
done
[ ! -e "$file" ] || fail "kept in memory alone, the file stays"
[ "$(bar clipboard.count)" = 1 ] || fail "kept in memory alone, the history is $(bar clipboard)"
[ "$(dump 'rects["clipboard.keep.reset"]')" != null ] || fail "no way back on what is kept"

# Fewer texts: near the slider's start, a whole number.
press clipboard.size 0.02
sleep 0.4
grep -qE '^size = [0-9]+$' "$conf/overrides.toml" || fail "the size is written as $(grep size "$conf/overrides.toml")"

# Off: what was kept is forgotten.
press clipboard.enabled
sleep 0.5
grep -q '^enabled = false$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
for _ in $(seq 40); do
	[ "$(bar clipboard.count)" = 0 ] && break
	sleep 0.1
done
[ "$(bar clipboard.count)" = 0 ] && [ "$(bar clipboard.enabled)" = false ] || fail "off, the history is $(bar clipboard)"
shot off
