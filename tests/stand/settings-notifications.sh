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

# Quiet hours: off, no day shows; switched on, ten at night to seven,
# both written at once.
[ "$(dump 'rects["quiet-day"]')" = null ] || fail "the day shows with quiet hours off"
press notifications.quiet_from
sleep 0.4
grep -q '^quiet_from = "22:00"$' "$conf/overrides.toml" && grep -q '^quiet_until = "07:00"$' "$conf/overrides.toml" ||
	fail "switched on, the quiet hours are written as $(grep quiet "$conf/overrides.toml")"
# Where `minutes` is on the day's bar, in its middle up and down.
day_at() {
	seen quiet-day
	read -r wx wy <<EOT2
$(origin)
EOT2
	"$binary" msg --settings dump | jq -r ".rects[\"quiet-day\"] | \"\\($wx + .[0] + 22 + ($1 / 1440) * (.[2] - 44) | floor) \\($wy + .[1] + 34 | floor)\""
}
shot quiet-day
# Its end dragged from seven to half past eight.
read -r sx sy <<EOT
$(day_at 420)
EOT
read -r ex ey <<EOT
$(day_at 510)
EOT
drag "$sx" "$sy" "$ex" "$ey"
grep -q '^quiet_until = "08:30"$' "$conf/overrides.toml" || fail "dragged, the end is $(grep quiet_until "$conf/overrides.toml")"
# The keys: up to its start, then an hour back.
wtype -k Up
wtype -k Page_Down
sleep 0.3
grep -q '^quiet_from = "21:00"$' "$conf/overrides.toml" || fail "by the keys, the start is $(grep quiet_from "$conf/overrides.toml")"
shot quiet-moved
# Off: neither is written, and the day goes.
press notifications.quiet_from
sleep 0.4
grep -qE '^quiet_(from|until)' "$conf/overrides.toml" && fail "switched off, still written: $(grep quiet "$conf/overrides.toml")"
[ "$(dump 'rects["quiet-day"]')" = null ] || fail "the day stayed with quiet hours off"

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
