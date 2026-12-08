# What the settings window's stand scripts share: `. "${script%/*}/settings.inc"`.
conf=$XDG_CONFIG_HOME/yokoso
dump() { "$binary" msg --settings dump | jq -r ".$1"; }
bar() { "$binary" msg dump | jq -r ".$1"; }
# The window, floating (niri says where a floating window is), at the top
# left and 680 wide, whatever niri chose: the scripts count on room below.
float() {
	id=$(niri msg -j windows | jq '.[] | select(.app_id == "yokoso-settings") | .id')
	niri msg action move-window-to-floating --id "$id"
	niri msg action set-window-width --id "$id" 680
	niri msg action move-floating-window --id "$id" -x 62 -y 28
	sleep 0.4
}
origin() {
	niri msg -j windows | jq -r '.[] | select(.app_id == "yokoso-settings") | .layout.tile_pos_in_workspace_view | "\(.[0] | floor) \(.[1] | floor)"'
}
# The page scrolled for a thing to be in the window, the pointer on the page.
seen() {
	# The search stays over the page: always in view.
	[ "$1" = search ] && return 0
	for _ in $(seq 50); do
		where=$("$binary" msg --settings dump | jq -r "(.rects.scroll // [0, 0, 0, .size[1]]) as \$s | (.scroll // [0, 0]) as \$at | .rects[\"$1\"] | if . == null then \"gone\" elif .[1] + .[3] > \$s[1] + \$s[3] - 8 and \$at[0] < \$at[1] then \"below\" elif .[1] < \$s[1] + 8 and \$at[0] > 0 then \"above\" else \"in\" end")
		case $where in
		in) return 0 ;;
		gone) fail "no $1 in the window" ;;
		esac
		read -r wx wy <<EOT2
$(origin)
EOT2
		# In the bar's lane: the wheel there moves the page, not a slider.
		move $("$binary" msg --settings dump | jq -r ".rects.scroll | \"\\($wx + .[0] + .[2] - 4 | floor) \\($wy + .[1] + .[3] / 2 | floor)\"")
		if [ "$where" = below ]; then wlrctl pointer scroll 160 0; else wlrctl pointer scroll -160 0; fi
		sleep 0.3
	done
	fail "$1 never came into view"
}
# The middle of a thing in the window, on the screen; `$2` of the way across.
at() {
	seen "$1"
	read -r wx wy <<EOT2
$(origin)
EOT2
	"$binary" msg --settings dump | jq -r ".rects[\"$1\"] | \"\\($wx + .[0] + .[2] * ${2:-0.5} | floor) \\($wy + .[1] + .[3] / 2 | floor)\""
}
press() {
	# shellcheck disable=SC2046 # the words are x and y
	move $(at "$@")
	click
}
# A menu opened, `$2` items down from the chosen one, or up if less than 0.
pick() {
	press "$1"
	if [ "$2" -lt 0 ]; then
		for _ in $(seq $((-$2))); do wtype -k Up; done
	else
		for _ in $(seq "$2"); do wtype -k Down; done
	fi
	wtype -k Return
	sleep 0.4
}
# Into a field, all it held gone first.
typed() {
	press "$1"
	wtype -M ctrl a -m ctrl
	wtype "$2"
	sleep 0.4
}
# The shell too, its bar up.
with_bar() {
	env -u __EGL_VENDOR_LIBRARY_FILENAMES "$binary" shell >"$out/bar.log" 2>&1 &
	own $!
	for _ in $(seq 50); do
		grep -q 'first frame' "$out/bar.log" && break
		sleep 0.1
	done
	sleep 0.5
}
