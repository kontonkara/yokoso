# The backdrop: the wallpaper blurred on a layer of its own, which niri puts
# behind its overview by the rule yokoso writes for it; there only while it
# is asked for, and never over the sharp wallpaper.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
pics=$HOME/zyxw-pictures
mkdir -p "$pics"
# Black on the left half, white on the right: an edge to blur.
magick -size 700x900 xc:black -size 700x900 xc:white +append "$pics/half.png"
layers() { niri msg --json layers | jq "[.[] | select(.namespace == \"$1\")] | length"; }
until_layers() {
	for _ in $(seq 50); do
		[ "$(layers yokoso-backdrop)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "backdrop layers: $(layers yokoso-backdrop), not $1"
}
made() {
	for _ in $(seq 50); do
		[ "$("$binary" msg wallpaper backdrop | jq -r '.[0].shows')" = picture ] && return 0
		sleep 0.1
	done
	fail "the backdrop shows no picture: $("$binary" msg wallpaper backdrop)"
}
grep -q 'yokoso-backdrop' "$XDG_STATE_HOME/yokoso/niri.kdl" || fail "no rule for the backdrop in niri.kdl"
# None without being asked for.
printf '[wallpaper]\npath = "%s"\n' "$pics/half.png" >"$conf"
sleep 0.8
[ "$(layers yokoso-backdrop)" = 0 ] || fail "a backdrop not asked for"
printf '[wallpaper]\npath = "%s"\nbackdrop = true\n' "$pics/half.png" >"$conf"
until_layers 1
made
# A quarter the size of the screen, blurred.
[ "$("$binary" msg wallpaper backdrop | jq -c '.[0].picture.size')" = "[350,225]" ] || fail "backdrop size: $("$binary" msg wallpaper backdrop | jq -c '.[0].picture.size')"
sleep 0.5
shot desktop
# On the desktop the wallpaper is on top, its edge sharp.
[ "$(pixel 697 600)" = "#000000" ] || fail "the desktop is not the sharp picture: $(pixel 697 600)"
[ "$(pixel 703 600)" = "#FFFFFF" ] || fail "the desktop is not the sharp picture: $(pixel 703 600)"
# In the overview, around the workspaces, the backdrop: grey near the edge.
niri msg action toggle-overview
sleep 1
shot overview
niri msg action toggle-overview
edge=$(pixel 700 880)
[ "$edge" != "#000000" ] && [ "$edge" != "#FFFFFF" ] || fail "the overview's backdrop is not blurred at the edge: $edge"
# Gone with the key, and with the picture.
printf '[wallpaper]\npath = "%s"\n' "$pics/half.png" >"$conf"
until_layers 0
printf '[wallpaper]\nbackdrop = true\n' >"$conf"
sleep 0.8
[ "$("$binary" msg wallpaper backdrop | jq -r '[.[] | select(.shows == "picture")] | length')" = 0 ] || fail "a backdrop without a picture: $("$binary" msg wallpaper backdrop)"
