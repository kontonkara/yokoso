# Search: words found in the settings' names, lines and keys on every page;
# Return or a click goes to the setting, brought into view and marked;
# Escape clears the search before it closes the window.
. "${script%/*}/settings.inc"
float
niri msg action set-window-height --id "$id" 600
sleep 0.5
search() {
	typed search "$1"
	sleep 0.3
}
for word in bright height quiet; do
	search "$word"
	[ "$(dump 'found | length')" -gt 0 ] || fail "$word finds nothing"
done
[ "$(dump 'found | join(",")')" = "notifications.quiet_from,notifications.quiet_until,notifications.quiet_sharing" ] ||
	fail "quiet finds $(dump 'found | join(",")')"
shot found

# Return: to the first, on its page, marked, in view.
wtype -k Return
sleep 0.8
[ "$(dump page)" = notifications ] && [ "$(dump marked)" = notifications.quiet_from ] && [ "$(dump query)" = "" ] ||
	fail "Return went to $(dump page), marked $(dump marked), the search is $(dump query)"
seen notifications.quiet_from
[ "$(dump 'scroll[0] > 0')" = true ] || fail "the page did not scroll to it: $(dump scroll)"
shot marked

# A click on one found: what a click runs, out of the way, comes out.
search "click battery"
[ "$(dump 'found | join(",")')" = "bar.battery.on_click" ] || fail "click battery finds $(dump 'found | join(",")')"
press found.0
sleep 0.8
[ "$(dump page)" = bar ] && [ "$(dump marked)" = bar.battery.on_click ] || fail "the click went to $(dump page), $(dump marked)"
[ "$(dump 'rects["text.bar.battery.on_click"]')" != null ] || fail "the advanced part did not come out"

# Nothing found says so; Escape clears the search, and then closes.
search "nothing like this"
[ "$(dump 'found | length')" = 0 ] || fail "found $(dump found)"
shot nothing
wtype -k Escape
sleep 0.3
[ "$(dump query)" = "" ] || fail "Escape left the search as $(dump query)"
kill -0 "$shell_pid" || fail "Escape with a search closed the window"
wtype -k Escape
sleep 0.5
kill -0 "$shell_pid" 2>/dev/null && fail "the second Escape did not close it"
may_quit=1
