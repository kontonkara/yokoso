# The wallpaper's page: the color around the picture, how it fits, the
# picture itself—written only once it reads as one—and the blurred copy for
# the overview; the shell's screen takes each at once.
. "${script%/*}/settings.inc"
until_pixel() {
	for _ in $(seq 40); do
		shot screen
		[ "$(pixel 1200 700)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the screen is $(pixel 1200 700), not $1"
}
with_bar
float
sleep 0.4
[ "$(dump page)" = wallpaper ] || fail "it opened at $(dump page)"
shot page
[ "$(dump 'rects["wallpaper.path.reset"]')" = null ] || fail "a way back on what was not changed"

# Around it: a color, and the screen behind every window is it.
typed wallpaper.color "#112233"
grep -q '^color = "#112233"$' "$conf/overrides.toml" || fail "the color is written as $(grep color "$conf/overrides.toml")"
until_pixel '#112233'
# What is not a color is not written.
typed wallpaper.color "#zzzzzz"
sleep 0.3
grep -q '#zzzzzz' "$conf/overrides.toml" && fail "a wrong color was written: $(cat "$conf/overrides.toml")"
[ "$(dump 'rects["wallpaper.color.reset"]')" != null ] || fail "no way back on the color"

# The picture: all over the screen, red.
typed wallpaper.path "$HOME/red.png"
grep -q "^path = \"$HOME/red.png\"$" "$conf/overrides.toml" || fail "the picture is written as $(grep path "$conf/overrides.toml")"
until_pixel '#FF0000'
shot picture
# A file that does not read as a picture: not written, the red stays.
typed wallpaper.path "$HOME/note.txt"
sleep 0.3
grep -q 'note.txt' "$conf/overrides.toml" && fail "a file that is not a picture was written: $(cat "$conf/overrides.toml")"
[ "$(pixel 1200 700)" = '#FF0000' ] || fail "the screen is $(pixel 1200 700), not the picture"
# A path from nowhere in particular: not taken either.
typed wallpaper.path "red.png"
sleep 0.3
grep -q '"red.png"' "$conf/overrides.toml" && fail "a path that is not absolute was written: $(cat "$conf/overrides.toml")"

# How it fits: tiled, the little picture again and again.
pick wallpaper.fit 4
grep -q '^fit = "tile"$' "$conf/overrides.toml" || fail "the fit is written as $(grep fit "$conf/overrides.toml")"
sleep 0.4
shot tiled

# The blurred copy behind the overview: on.
press wallpaper.backdrop
grep -q '^backdrop = true$' "$conf/overrides.toml" || fail "the backdrop is written as $(grep backdrop "$conf/overrides.toml")"
shot backdrop
