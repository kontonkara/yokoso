# The clipboard watched: every selection any program makes is told with its
# kinds.
heard() { "$binary" msg dump | jq -c ".clipboard$1"; }
# await FILTER WHY: waits until the dump's clipboard is as the jq FILTER
# says, or fails with WHY.
await() {
	for _ in $(seq 60); do
		[ "$("$binary" msg dump | jq ".clipboard | $1")" = true ] && return 0
		sleep 0.05
	done
	fail "$2: $(heard)"
}
log | grep -q 'clipboard watched protocol="ext-data-control-v1"' || fail "not watched through ext-data-control"
[ "$(heard .watched)" = true ] || fail "the clipboard is not watched"
[ "$(heard .told)" = 0 ] || fail "told of a selection before there was one: $(heard)"

# A copy in another program: told, with the kinds text goes by.
wl-copy hello
await '.told == 1 and .selection.secret == false and (.selection.kinds | any(. == "text/plain;charset=utf-8"))' "wl-copy hello was not told"
log | grep -q 'selection id=1 kinds=\[.*"text/plain;charset=utf-8".*\] secret=false' || fail "the selection is not in the log"
shot told

# A password manager's copy: flagged a secret by its hint.
wl-copy -t x-kde-passwordManagerHint secret
await '.told == 2 and .selection.secret == true' "the hinted selection is not flagged a secret"

# At rest: told of nothing more.
sleep 1
[ "$(heard .told)" = 2 ] || fail "told of a selection nobody made: $(heard)"
