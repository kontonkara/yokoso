shell_args="settings clipboard"
# One text kept from before.
mkdir -p "$XDG_STATE_HOME/yokoso"
jq -n --argjson now "$(date +%s)" '{entries: [{text: "zyxw kept", at: $now}]}' >"$XDG_STATE_HOME/yokoso/clipboard.json"
