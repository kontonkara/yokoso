# The stand's power-profiles-daemon, and the power profile's part at the
# bar's end.
. "${script%/*}/power.before.sh"
printf '[bar]\nright = ["power", "battery"]\n' >"$XDG_CONFIG_HOME/yokoso/config.toml"
