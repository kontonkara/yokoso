# The settings window keeps up: scrolling its longest page and typing in it,
# no frame takes more than a few milliseconds. Scrolling moves what is laid
# out, and text laid out once is not laid out again.
. "${script%/*}/settings.inc"
budget=4
float
niri msg action set-window-height --id "$id" 820
sleep 1
ms() { "$binary" msg --settings stats | jq -r .last_frame_ms; }
worst() { sort -g | tail -n 1; }
read -r wx wy <<EOT
$(origin)
EOT
# shellcheck disable=SC2046 # the words are x and y
move $("$binary" msg --settings dump | jq -r ".rects.scroll | \"\\($wx + .[0] + .[2] - 4 | floor) \\($wy + .[1] + .[3] / 2 | floor)\"")
(for _ in $(seq 20); do
	wlrctl pointer scroll 15 0
	sleep 0.05
done) &
scrolling=$(for _ in $(seq 25); do
	ms
	sleep 0.04
done | worst)
wait "$!"
echo "scrolling: the longest frame $scrolling ms"
[ "$(dump 'scroll[0] > 0')" = true ] || fail "the page did not scroll"
awk "BEGIN { exit !($scrolling < $budget) }" || fail "a frame took $scrolling ms while scrolling"

press text.bar.clock.format
wtype -k End
(wtype -d 40 " %S %S") &
typing=$(for _ in $(seq 12); do
	ms
	sleep 0.04
done | worst)
wait "$!"
echo "typing: the longest frame $typing ms"
awk "BEGIN { exit !($typing < $budget) }" || fail "a frame took $typing ms while typing"
