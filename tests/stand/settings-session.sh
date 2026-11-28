# The session's page: whether the shell asks for passwords, and polkit's
# helper, written to overrides.toml.
. "${script%/*}/settings.inc"
float
sleep 0.4
[ "$(dump page)" = session ] || fail "it opened at $(dump page)"
shot page

# Off: written, as it is not the default.
press polkit.enabled
sleep 0.4
grep -q '^enabled = false$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
# On again: the key is gone.
press polkit.enabled
sleep 0.4
grep -q 'enabled' "$conf/overrides.toml" && fail "on again, overrides.toml has: $(cat "$conf/overrides.toml")"

# The helper named: written as typed.
typed text.polkit.helper "/zyxw/polkit-agent-helper-1"
grep -q '^helper = "/zyxw/polkit-agent-helper-1"$' "$conf/overrides.toml" || fail "overrides.toml has: $(cat "$conf/overrides.toml")"
shot helper
