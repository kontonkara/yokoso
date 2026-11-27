# Stylix's scheme, where there is one, gives the shell and the window their
# colors, its base09 the accent unless a slot or a color is asked for;
# Material's on asking; a scheme changed by a rebuild shows at once.
. "${script%/*}/settings.inc"
with_bar
float
seed() { bar 'theme.seed | map(. * 255 | round) | .[:3] | @csv'; }
[ "$(bar theme.base16)" = true ] && [ "$(dump base16)" = true ] || fail "the scheme was not taken: $(bar theme)"
[ "$(seed)" = "250,179,135" ] || fail "the accent is $(seed), not base09"
shot mocha
# The bar's color: the scheme's, not Material's.
[ "$(pixel 700 28)" != "$(pixel 700 3)" ] || fail "no bar"
bar_color=$(pixel 700 28)
case $bar_color in "#2"*) ;; *) fail "the bar is $bar_color, not the scheme's dark" ;; esac

# Its blue as the accent: a slot, written as one.
press base0D
sleep 0.5
grep -q '^accent = "base0D"$' "$conf/overrides.toml" || fail "the accent is written as $(grep accent "$conf/overrides.toml")"
[ "$(seed)" = "137,180,250" ] || fail "the shell's accent is $(seed), not base0D"

# Material's asked for: the scheme left aside, and back.
pick look.palette 2
sleep 0.4
[ "$(bar theme.base16)" = false ] || fail "Material's asked for, the scheme stayed"
shot material
press look.palette.reset
sleep 0.5
[ "$(bar theme.base16)" = true ] || fail "the scheme did not come back"

# A rebuild writes another scheme, a light one, as Home Manager does, a new
# file put in its place: the shell takes it at once.
cat >"$XDG_CONFIG_HOME/stylix/palette.json.new" <<EOT
{
  "base00": "eff1f5", "base01": "e6e9ef", "base02": "ccd0da", "base03": "bcc0cc",
  "base04": "acb0be", "base05": "4c4f69", "base06": "dc8a78", "base07": "7287fd",
  "base08": "d20f39", "base09": "fe640b", "base0A": "df8e1d", "base0B": "40a02b",
  "base0C": "179299", "base0D": "1e66f5", "base0E": "8839ef", "base0F": "dd7878",
  "scheme": "Catppuccin Latte"
}
EOT
mv "$XDG_CONFIG_HOME/stylix/palette.json.new" "$XDG_CONFIG_HOME/stylix/palette.json"
sleep 0.6
[ "$(bar theme.dark)" = false ] || fail "a light scheme left the shell dark"
[ "$(dump dark)" = false ] || fail "a light scheme left the window dark"
shot latte
