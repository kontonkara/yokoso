# PipeWire as in the sound test: pw-dump a file the test writes to, wpctl
# writing down what it is asked. The radios' switches and the backlight are
# pipes held open here: what the shell asks of them comes back through
# them, as the kernel's own word would. A page to try the pages with.
mkdir -p "$out/fake"
: >"$out/pw.json"
: >"$out/wpctl.log"
printf '#!/bin/sh\nexec tail -n +1 -f "%s"\n' "$out/pw.json" >"$out/fake/pw-dump"
printf '#!/bin/sh\necho "$*" >>"%s"\n' "$out/wpctl.log" >"$out/fake/wpctl"
chmod +x "$out/fake/pw-dump" "$out/fake/wpctl"
export YOKOSO_PW_DUMP="$out/fake/pw-dump" YOKOSO_WPCTL="$out/fake/wpctl"
mkfifo "$out/rfkill"
exec 3<>"$out/rfkill"
export YOKOSO_RFKILL="$out/rfkill"
# Two radios, as the kernel tells them at first: Wi-Fi, and Bluetooth
# blocked.
printf '\000\000\000\000\001\000\000\000\001\000\000\000\002\000\001\000' >&3
mkfifo "$out/backlight"
exec 4<>"$out/backlight"
export YOKOSO_BACKLIGHT="$out/backlight"
export YOKOSO_CONTROL_PROBE=1
printf '[control]\ntiles = ["wifi", "bluetooth", "airplane", "night", "power", "awake", "probe"]\n' >"$XDG_CONFIG_HOME/yokoso/config.toml"
