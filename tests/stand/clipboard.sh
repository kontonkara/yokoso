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
await '.content.head == "hello" and .content.end == "Whole"' "the text of wl-copy hello was not read"
log | grep -q 'content selection=1 bytes=5 end=Whole head="hello"' || fail "the text is not in the log"
shot told

# A password manager's copy: flagged a secret by its hint.
wl-copy -t x-kde-passwordManagerHint secret
await '.told == 2 and .selection.secret == true' "the hinted selection is not flagged a secret"

# At rest: told of nothing more.
sleep 1
[ "$(heard .told)" = 2 ] || fail "told of a selection nobody made: $(heard)"

# Set by the probe, no keyboard needed: another program pastes it, and it
# is not told back as new.
"$binary" msg clipboard set zyxw copied >/dev/null
for _ in $(seq 60); do
	pasted=$(timeout 2 wl-paste -n 2>/dev/null || true)
	[ "$pasted" = "zyxw copied" ] && break
	sleep 0.05
done
[ "$pasted" = "zyxw copied" ] || fail "wl-paste read '$pasted', not what the probe set"
await '.own == true' "our own selection is not recognised"
[ "$(heard .told)" = 2 ] || fail "our own selection was told back: $(heard)"

# A large one: cut at the limit, and the probe answers all along.
head -c 5242880 /dev/zero | tr '\0' a | wl-copy
started=$(date +%s%N)
for _ in $(seq 60); do
	[ "$("$binary" msg ping)" = pong ] || fail "the probe stalled reading a large selection"
	[ "$("$binary" msg dump | jq '.clipboard | .told == 3 and .content.end == "Cut"')" = true ] && break
	sleep 0.05
done
[ "$(heard .content.bytes)" = 1048576 ] || fail "a 5 MB selection was not cut at the limit: $(heard .content)"
echo "5 MB selection cut at 1 MiB in $((($(date +%s%N) - started) / 1000000)) ms"
