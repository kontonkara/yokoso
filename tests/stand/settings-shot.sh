# The screenshots' page: the toast after each, the folders they and the
# recordings go to, the delay and the recorder, written to overrides.toml as
# they are right; the shell takes each at once.
. "${script%/*}/settings.inc"
with_bar
float
sleep 0.4
[ "$(dump page)" = screenshots ] || fail "it opened at $(dump page)"
shot page

# No toast after each, where none is wanted.
press shot.notify
grep -q '^notify = false$' "$conf/overrides.toml" || fail "the toast is written as $(grep notify "$conf/overrides.toml")"
[ "$(dump 'rects["shot.notify.reset"]')" != null ] || fail "no way back on the toast"

# Where they go: a folder of its own, written; one from nowhere, not.
typed shot.folder "$HOME/Shots"
grep -q "^folder = \"$HOME/Shots\"$" "$conf/overrides.toml" || fail "the folder is written as $(grep folder "$conf/overrides.toml")"
typed shot.folder "Shots"
sleep 0.3
grep -qE '^folder = "Shots"$' "$conf/overrides.toml" && fail "a folder that is not absolute was written: $(cat "$conf/overrides.toml")"

# Delayed by: a whole number of seconds.
press shot.delay 0.02
sleep 0.3
grep -qE '^delay = [0-9]$' "$conf/overrides.toml" || fail "the delay is written as $(grep delay "$conf/overrides.toml")"

# The recordings' folder, and what records them.
typed shot.videos "$HOME/Clips"
grep -q "^videos = \"$HOME/Clips\"$" "$conf/overrides.toml" || fail "the videos are written as $(grep videos "$conf/overrides.toml")"
typed shot.recorder "true"
grep -q '^recorder = "true"$' "$conf/overrides.toml" || fail "the recorder is written as $(grep recorder "$conf/overrides.toml")"
# Empty is the one the shell finds itself: written, as what is beneath.
press shot.recorder
wtype -M ctrl a -m ctrl
wtype -k BackSpace
sleep 0.4
grep -q '^recorder' "$conf/overrides.toml" && fail "empty, the recorder is written: $(cat "$conf/overrides.toml")"
shot changed
