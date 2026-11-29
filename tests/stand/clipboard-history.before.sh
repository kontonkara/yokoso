# A history kept from before: three texts, the newest first.
mkdir -p "$XDG_STATE_HOME/yokoso"
now=$(date +%s)
jq -n --argjson now "$now" '{entries: [
	{text: "zyxw three", at: $now},
	{text: "zyxw two\nand a second line", at: ($now - 300)},
	{text: "zyxw one", at: ($now - 7200)}
]}' >"$XDG_STATE_HOME/yokoso/clipboard.json"
chmod 600 "$XDG_STATE_HOME/yokoso/clipboard.json"
