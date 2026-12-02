# Media, on the stand's own bus: nothing without a player; a player with a
# track shows; a click opens the player popup (play/pause, next, shuffle,
# repeat); right-click on the bar toggles play/pause and middle-click skips.
dump() { "$binary" msg dump; }
media() { dump | jq -c '.media'; }
popup_btn() { dump | jq -r ".popup.shows.$1 | \"\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)\""; }

sleep 0.3
[ "$(media)" = null ] || fail "no player, and still media: $(media)"
"$fake_player" "$out/player.log" >"$out/fake_player.log" 2>&1 &
own $!
for _ in $(seq 50); do
	[ "$(media)" != null ] && break
	sleep 0.1
done
[ "$(media)" = '{"playing":true,"title":"First song"}' ] || fail "the player came as $(media)"
sleep 0.3
shot playing

# Click media on bar: opens popup.
read -r mx my <<EOT
$(dump | jq -r '.bars[0].media | "\(8 + .[0] + .[2] / 2 | floor) \(8 + .[1] + .[3] / 2 | floor)"')
EOT
move "$mx" "$my"
click
sleep 0.6
[ "$(dump | jq -r '.popup.open')" = true ] || fail "media popup did not open: $(dump | jq -c .popup)"
move 1399 899
sleep 0.2
shot popup

# Click play/pause inside popup.
read -r x y <<EOT
$(popup_btn play_pause)
EOT
move "$x" "$y"
click
sleep 0.4
[ "$(media)" = '{"playing":false,"title":"First song"}' ] || fail "popup play/pause left $(media)"

# Toggle shuffle and repeat inside popup.
read -r x y <<EOT
$(popup_btn shuffle)
EOT
move "$x" "$y"
click
sleep 0.3
[ "$(dump | jq -r '.popup.shows.media.shuffle')" = true ] || fail "shuffle did not turn on"

read -r x y <<EOT
$(popup_btn loop)
EOT
move "$x" "$y"
click
sleep 0.3
[ "$(dump | jq -r '.popup.shows.media.loop_status')" = Playlist ] || fail "loop status did not cycle"

# Close popup, then middle-click on bar skips track and right-click resumes.
move "$mx" "$my"
click
sleep 0.4
[ "$(dump | jq -r '.popup.open')" = false ] || [ "$(dump | jq -r '.popup')" = null ] || fail "popup stayed open"

click middle
sleep 0.4
[ "$(dump | jq -r .media.title)" = "Second song" ] || fail "middle button left $(media)"

click right
sleep 0.4
[ "$(dump | jq -r .media.playing)" = true ] || fail "right button left $(media)"
[ "$(tr '\n' ' ' <"$out/player.log")" = "play-pause shuffle:true loop:Playlist next play-pause " ] || fail "the player heard: $(cat "$out/player.log")"
