# The notifications page: toasts, quiet times and rules, written to
# overrides.toml as they are right and no sooner; a rule added, changed,
# moved and removed; a test from a rule's app comes to what the rule says.
. "${script%/*}/settings.inc"
until_bar() {
	for _ in $(seq 30); do
		[ "$(bar "$1")" = "$2" ] && return 0
		sleep 0.1
	done
	fail "$1 is $(bar "$1"), not $2"
}
with_bar
until_bar notifications.serving true
float
niri msg action set-window-height --id "$id" 820
sleep 0.5
[ "$(dump page)" = notifications ] || fail "it opened at $(dump page)"
shot page

# One at a time: a whole number.
press notifications.visible 0.02
sleep 0.3
grep -q '^visible = 1$' "$conf/overrides.toml" || fail "visible is written as $(grep visible "$conf/overrides.toml")"

# Quiet times: what is not a time is not written; a time is.
typed time.notifications.quiet_from "25:61"
grep -q 'quiet_from' "$conf/overrides.toml" && fail "a wrong time was written: $(cat "$conf/overrides.toml")"
shot wrong-time
# Left, it goes back to what is in force.
wtype -k Tab
sleep 0.3
[ "$(dump 'typed["notifications.quiet_from"]')" = null ] ||
	fail "the wrong time stayed: $(dump 'typed["notifications.quiet_from"]')"
typed time.notifications.quiet_from "23:00"
grep -q '^quiet_from = "23:00"$' "$conf/overrides.toml" || fail "the time was not written: $(cat "$conf/overrides.toml")"
# Picked from the list a click on the field opens, the hours scrolled to 23:
# the hour 07 written at once, the light gone across to the minutes; the
# minute :15 then, and the list closed.
wtype -k Escape
sleep 0.2
press time.notifications.quiet_from
sleep 0.3
[ "$(dump popover)" = 23 ] || fail "the list opened at $(dump popover), not at 23"
shot time-list
for _ in $(seq 16); do wtype -k Up; done
wtype -k Return
sleep 0.3
grep -q '^quiet_from = "07:00"$' "$conf/overrides.toml" || fail "the hour was not written: $(cat "$conf/overrides.toml")"
[ "$(dump popover)" = 24 ] || fail "after the hour, the light is at $(dump popover), not on :00"
wtype -k Down
wtype -k Return
sleep 0.3
grep -q '^quiet_from = "07:15"$' "$conf/overrides.toml" || fail "the minute was not written: $(cat "$conf/overrides.toml")"
[ "$(dump popover)" = null ] || fail "the list stayed open at $(dump popover)"

# A rule: from Chat, hidden; its test is gone, as the rule says.
press rule-add
sleep 0.3
[ "$(dump 'notifications.rules | length')" = 1 ] || fail "no rule added: $(dump notifications.rules)"
typed rule-app.0 "Chat"
pick rule-act.0 -1
[ "$(dump 'notifications.rules[0].action')" = hide ] || fail "the rule is $(dump 'notifications.rules[0]')"
grep -q '^\[\[notifications.rules\]\]$' "$conf/overrides.toml" && grep -q '^app = "Chat"$' "$conf/overrides.toml" ||
	fail "the rule is written as $(cat "$conf/overrides.toml")"
sleep 0.4
press rule-try.0
sleep 1
[ "$(bar 'notifications.list | length')" = 0 ] || fail "a hidden test was kept: $(bar notifications.list)"
shot rule
# Kept quiet instead: in the history, no toast.
pick rule-act.0 0
pick rule-act.0 1
[ "$(dump 'notifications.rules[0].action')" = quiet ] || fail "the rule is $(dump 'notifications.rules[0]')"
sleep 0.4
press rule-try.0
until_bar 'notifications.list | length' 1
[ "$(bar 'notifications.list[0].app')" = Chat ] || fail "the test came from $(bar 'notifications.list[0].app')"
[ "$(bar 'notifications.toasts | length')" = 0 ] || fail "a quiet test is a toast"

# A command: none is not written; one is.
pick rule-act.0 2
typed rule-run.0 "true "
grep -q '^run = \["true"\]$' "$conf/overrides.toml" || fail "the command is written as $(grep run "$conf/overrides.toml")"
[ "$(dump "rects[\"rule-run.0\"] != null")" = true ] || fail "no field for a command"

# A second rule, moved before the first, and removed.
press rule-add
sleep 0.3
typed rule-app.1 "Mail"
press rule-up.1
sleep 0.3
[ "$(dump 'notifications.rules | map(.app) | join(",")')" = "Mail,Chat" ] || fail "moved, the rules are $(dump 'notifications.rules | map(.app)')"
press rule-delete.0
sleep 0.3
[ "$(dump 'notifications.rules | map(.app) | join(",")')" = "Chat" ] || fail "removed, the rules are $(dump 'notifications.rules | map(.app)')"
shot rules

# All the rules back to the config's: none.
press notifications.rules.reset
sleep 0.3
grep -q 'rules' "$conf/overrides.toml" && fail "the rules stayed: $(cat "$conf/overrides.toml")"
[ "$(dump 'notifications.rules | length')" = 0 ] || fail "$(dump 'notifications.rules | length') rules after the reset"
