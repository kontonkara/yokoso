# The look and the motion changed in the settings window: written to
# overrides.toml, that key and no other, config.toml never; the shell takes
# it at once. A dot and a way back on what is changed, all back at once,
# and a config that can't be read said over the page.
. "${script%/*}/settings.inc"
with_bar
float
[ "$(dump page)" = look ] && [ "$(dump changed)" = 0 ] || fail "it opened at $(dump page) with $(dump changed) changed"
shot dark

# Light: that key alone, and the shell turns with it.
pick look.theme 1
[ "$(dump theme)" = light ] || fail "the theme is $(dump theme)"
[ "$(grep -c '=' "$conf/overrides.toml")" = 1 ] && grep -q '^theme = "light"$' "$conf/overrides.toml" ||
	fail "overrides.toml has: $(cat "$conf/overrides.toml")"
[ ! -e "$conf/config.toml" ] || fail "config.toml was written"
sleep 0.4
[ "$(bar theme.dark)" = false ] || fail "the shell did not turn light"
[ "$(dump 'rects["look.theme.reset"]')" != null ] || fail "no way back on a changed setting"
shot light

# Back by its reset: the key is gone, and the dot and the reset with it.
press look.theme.reset
sleep 0.4
[ "$(dump theme)" = dark ] && [ "$(dump changed)" = 0 ] || fail "the reset left $(dump theme), $(dump changed) changed"
grep -q '\[look\]' "$conf/overrides.toml" && fail "the reset left $(cat "$conf/overrides.toml")"
[ "$(dump 'rects["look.theme.reset"]')" = null ] || fail "a way back on what is not changed"

# The accent: a swatch, then typed; what is not a color is not written.
press blue
sleep 0.3
[ "$(dump accent)" = "#64b5f6" ] || fail "the swatch gave $(dump accent)"
press accent-field
wtype -M ctrl a -m ctrl
wtype "#12zz00"
sleep 0.3
grep -q '^accent = "#64b5f6"$' "$conf/overrides.toml" || fail "a wrong color was written: $(cat "$conf/overrides.toml")"
shot accent-wrong
wtype -M ctrl a -m ctrl
wtype "#2a9d8f"
sleep 0.4
grep -q '^accent = "#2a9d8f"$' "$conf/overrides.toml" || fail "the typed color was not written: $(cat "$conf/overrides.toml")"
[ "$(bar 'theme.seed | map(. * 255 | round) | @csv')" = "42,157,143,255" ] || fail "the shell's accent is $(bar theme.seed)"

# The speed, by the slider: two decimals at most.
press motion.speed 0.25
sleep 0.4
grep -qE '^speed = [0-9]+(\.[0-9]{1,2})?$' "$conf/overrides.toml" || fail "the speed is written as $(grep speed "$conf/overrides.toml")"
shot changed

# A config that can't be read: said over the page; the last good one stays.
printf '[bar\n' >"$conf/config.toml"
sleep 0.5
[ "$(dump 'rects.banner')" != null ] || fail "no banner for a broken config"
dump error | grep -q 'config.toml:1:' || fail "the banner says $(dump error)"
shot broken
[ "$(bar theme.dark)" = true ] && [ "$(bar config_error)" != null ] || fail "the shell did not keep its config"
rm "$conf/config.toml"
sleep 0.5
[ "$(dump 'rects.banner')" = null ] || fail "the banner stayed: $(dump error)"

# All back, asked once first.
"$binary" settings about
sleep 0.4
# What is changed, copied: Nix that Nix reads, TOML that yokoso takes.
press copy-nix
sleep 0.4
nix-instantiate --eval --strict -E "$(wl-paste --no-newline)" >"$out/nix.out" 2>&1 ||
	fail "the Nix copied does not read: $(cat "$out/nix.out"): $(wl-paste)"
grep -q 'accent = "#2a9d8f"' "$out/nix.out" || fail "the Nix copied has: $(cat "$out/nix.out")"
press copy-toml
sleep 0.4
wl-paste --no-newline >"$out/copied.toml"
"$binary" validate "$out/copied.toml" >/dev/null || fail "the TOML copied is not taken: $(cat "$out/copied.toml")"
grep -q '^accent = "#2a9d8f"$' "$out/copied.toml" || fail "the TOML copied has: $(cat "$out/copied.toml")"
shot copied
press reset-all
[ "$(dump confirming)" = true ] && [ "$(dump changed)" != 0 ] || fail "reset all did not ask first"
shot confirming
press reset-all
sleep 0.4
[ "$(dump changed)" = 0 ] || fail "$(dump changed) changed after reset all"
grep -q '=' "$conf/overrides.toml" && fail "reset all left $(cat "$conf/overrides.toml")"

# Short, the page scrolls: by the wheel, and to what Tab goes to.
"$binary" settings look
niri msg action set-window-height --id "$id" 360
sleep 0.5
[ "$(dump 'scroll[1] > 0')" = true ] || fail "a short window does not scroll: $(dump scroll)"
# shellcheck disable=SC2046 # the words are x and y
move $(at look.theme)
wlrctl pointer scroll 240 0
sleep 0.6
[ "$(dump 'scroll[0] > 0')" = true ] || fail "the wheel did not scroll the page: $(dump scroll)"
shot short
wlrctl pointer scroll -2400 0
sleep 0.6
[ "$(dump 'scroll[0] == 0')" = true ] || fail "back up, the page is at $(dump scroll)"
for _ in $(seq 16); do wtype -k Tab; done
shot tabbed
sleep 0.6
[ "$(dump 'scroll[0] > 0')" = true ] || fail "Tab down the page did not scroll it: $(dump scroll)"
niri msg action set-window-height --id "$id" 820
sleep 0.4

# At rest: no frames. Tab left a field focused, and a caret blinks a while
# after its field takes the focus: waited out here.
sleep 11
frames=$("$binary" msg --settings stats | jq .frames)
sleep 2
[ "$("$binary" msg --settings stats | jq .frames)" = "$frames" ] || fail "frames go on at rest"
