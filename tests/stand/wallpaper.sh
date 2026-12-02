# The wallpaper: behind everything, a picture by each fit, told apart by
# a picture of four colored quarters; a JPEG and a WebP; the change by the
# config and by msg; a screen's own; a missing file shows the color alone.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
pics=$HOME/zyxw-pictures
mkdir -p "$pics"
# 400 by 200: red, green at the top; blue, yellow at the bottom.
magick -size 200x100 xc:'#ff0000' xc:'#00ff00' +append \
	\( -size 200x100 xc:'#0000ff' xc:'#ffff00' +append \) -append "$pics/q.png"
magick "$pics/q.png" -quality 95 "$pics/q.jpg"
magick "$pics/q.png" -define webp:lossless=true "$pics/q.webp"

said() { "$binary" msg wallpaper | jq -r ".[0].$1"; }
# Waits until the screen shows `want` from `path`, or fails.
shows() {
	i=0
	while [ "$(said shows):$(said picture.path):$(said picture.fit)" != "$1" ]; do
		i=$((i + 1))
		[ $i -lt 50 ] || fail "not $1: $("$binary" msg wallpaper)"
		sleep 0.1
	done
	sleep 0.3
}
# Within a little of a color: what JPEG makes of a flat one.
near() {
	got=$(pixel "$1" "$2")
	r=$(printf '%d' "0x$(echo "$got" | cut -c2-3)")
	g=$(printf '%d' "0x$(echo "$got" | cut -c4-5)")
	b=$(printf '%d' "0x$(echo "$got" | cut -c6-7)")
	set -- "$3" "$r" "$g" "$b" "$got"
	wr=$(printf '%d' "0x$(echo "$1" | cut -c2-3)")
	wg=$(printf '%d' "0x$(echo "$1" | cut -c4-5)")
	wb=$(printf '%d' "0x$(echo "$1" | cut -c6-7)")
	for d in $(($2 - wr)) $(($3 - wg)) $(($4 - wb)); do
		[ "${d#-}" -le 24 ] || return 1
	done
}
# Each "x y #rrggbb" in the last shot, exactly.
expect() {
	name=$1
	shift
	while [ $# -ge 3 ]; do
		[ "$(pixel "$1" "$2")" = "$3" ] || fail "$name: $(pixel "$1" "$2") at $1 $2, not $3"
		shift 3
	done
}

# No picture: the color alone, all over the screen, and the bar over it.
printf '[wallpaper]\ncolor = "#123456"\n' >"$conf"
i=0
while [ "$(said color)" != "#123456" ]; do
	i=$((i + 1))
	[ $i -lt 50 ] || fail "no color: $("$binary" msg wallpaper)"
	sleep 0.1
done
sleep 0.3
shot color
expect color 100 300 '#123456' 1300 850 '#123456'

# Each fit, on 1400 by 900.
fit() { printf '[wallpaper]\npath = "%s"\nfit = "%s"\ncolor = "#123456"\n' "$pics/q.png" "$1" >"$conf"; }
fit cover
shows "picture:$pics/q.png:cover"
shot cover
# 1800 by 900, cut 200 at each side.
expect cover 100 150 '#FF0000' 1300 150 '#00FF00' 100 800 '#0000FF' 1300 800 '#FFFF00'
fit contain
shows "picture:$pics/q.png:contain"
shot contain
# 1400 by 700, the color 100 above and below.
expect contain 100 150 '#FF0000' 1300 750 '#FFFF00' 100 850 '#123456' 1300 850 '#123456'
fit stretch
shows "picture:$pics/q.png:stretch"
shot stretch
expect stretch 100 150 '#FF0000' 100 850 '#0000FF' 1300 850 '#FFFF00'
fit center
shows "picture:$pics/q.png:center"
shot center
# At its own size, from 500, 350.
expect center 100 800 '#123456' 510 360 '#FF0000' 890 540 '#FFFF00' 495 360 '#123456'
fit tile
shows "picture:$pics/q.png:tile"
shot tile
# Again from the top left: a red quarter at 0 and at 400 across.
expect tile 100 250 '#FF0000' 300 250 '#00FF00' 500 250 '#FF0000' 100 350 '#0000FF' 700 350 '#FFFF00'

# At rest it draws nothing, though the rest of the shell does.
frames() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Wallpaper")) | .frames] | add'; }
before=$(frames)
printf '[wallpaper]\npath = "%s"\nfit = "tile"\ncolor = "#123456"\n[probe]\nradius = 11\n' "$pics/q.png" >"$conf"
sleep 0.8
[ "$(frames)" = "$before" ] || fail "the wallpaper drew $(($(frames) - before)) frames for nothing of its own"

# A JPEG, covering.
printf '[wallpaper]\npath = "%s"\n' "$pics/q.jpg" >"$conf"
shows "picture:$pics/q.jpg:cover"
shot jpeg
near 100 150 '#ff0000' || fail "jpeg: $(pixel 100 150) at 100 150"
near 1300 800 '#ffff00' || fail "jpeg: $(pixel 1300 800) at 1300 800"

# A WebP, by msg: written as the settings window writes it.
"$binary" msg wallpaper set "$pics/q.webp" >/dev/null || fail "msg wallpaper set failed"
shows "picture:$pics/q.webp:cover"
grep -q 'q.webp' "$XDG_CONFIG_HOME/yokoso/overrides.toml" || fail "no override written"
grep -q 'q.jpg' "$conf" || fail "config.toml was written"
shot webp
expect webp 100 150 '#FF0000' 1300 800 '#FFFF00'
"$binary" msg wallpaper set zyxw.png 2>/dev/null && fail "a relative path was taken"
"$binary" msg wallpaper set "" >/dev/null || fail "msg wallpaper set to none failed"
i=0
while [ "$(said shows)" != color ]; do
	i=$((i + 1))
	[ $i -lt 50 ] || fail "set to none, still: $("$binary" msg wallpaper)"
	sleep 0.1
done
# Its override taken out again, as the settings window resets it.
rm "$XDG_CONFIG_HOME/yokoso/overrides.toml"
"$binary" msg reload || fail "reload failed"

# This screen's own, by its connector: centered, the rest covering.
name=$(said output)
printf '[wallpaper]\npath = "%s"\ncolor = "#123456"\n[wallpaper.outputs."%s"]\nfit = "center"\n' "$pics/q.png" "$name" >"$conf"
shows "picture:$pics/q.png:center"
sleep 0.5
shot own
expect own 100 800 '#123456' 510 360 '#FF0000'

# Slideshow advance (`msg wallpaper next`) cycles images in the folder.
printf '[wallpaper]\npath = "%s"\nfolder = "%s"\nfade = 0\n' "$pics/q.jpg" "$pics" >"$conf"
shows "picture:$pics/q.jpg:cover"
next=$("$binary" msg wallpaper next)
[ "$next" = "$pics/q.png" ] || fail "wallpaper next picked $next, not $pics/q.png"
shows "picture:$pics/q.png:cover"
rm -f "$XDG_CONFIG_HOME/yokoso/overrides.toml"
"$binary" msg reload || fail "reload failed"

# A missing file: the color, why, and one line in the log however often.
printf '[wallpaper]\npath = "/nonexistent/zyxw.png"\ncolor = "#654321"\n' >"$conf"
i=0
while [ "$(said shows):$(said color)" != "color:#654321" ] || [ "$(said error)" = null ]; do
	i=$((i + 1))
	[ $i -lt 50 ] || fail "missing file: $("$binary" msg wallpaper)"
	sleep 0.1
done
sleep 0.3
shot missing
expect missing 100 300 '#654321' 1300 850 '#654321'
printf '[wallpaper]\npath = "/nonexistent/zyxw.png"\ncolor = "#654322"\n' >"$conf"
sleep 0.8
[ "$(log | grep -c 'wallpaper not shown')" = 1 ] || fail "a missing file logged $(log | grep -c 'wallpaper not shown') times"
true
