# Steps a few seconds apart, the dimming quick to come, and a lock that only
# writes down that it was called.
: >"$out/locks"
printf '#!/bin/sh\necho locked >>"%s"\n' "$out/locks" >"$out/lock.sh"
chmod +x "$out/lock.sh"
cat >"$XDG_CONFIG_HOME/yokoso/config.toml" <<EOT
[idle]
dim = 2
lock = 3
screens_off = 4
dim_fade = 0.4
lock_command = ["$out/lock.sh"]
EOT
