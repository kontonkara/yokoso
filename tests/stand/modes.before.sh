# Modes of the launcher made of scripts: their commands are small scripts
# of the stand's own, each leaving under $out what it was asked; nothing
# left there by a run before.
rm -f "$out/notes.sh.asked" "$out/live.sh.asked" "$out/slow.sh.pid" "$out/used"
cat >"$out/notes.sh" <<'EOT'
#!/bin/sh
echo "[$1] in $(pwd)" >>"$0.asked"
printf 'Zyxw alpha\tfirst note\tvalue-a\n'
printf 'Zyxw beta\tsecond note\tvalue-b\n'
echo 'Zyxw gamma'
EOT
cat >"$out/live.sh" <<'EOT'
#!/bin/sh
echo "[$1]" >>"$0.asked"
printf 'Typed [%s]\tlive\tcopied:%s\n' "$1" "$1"
echo 'Zyxw always'
EOT
cat >"$out/slow.sh" <<'EOT'
#!/bin/sh
echo $$ >"$0.pid"
exec sleep 300
EOT
chmod +x "$out/notes.sh" "$out/live.sh" "$out/slow.sh"
cat >"$XDG_CONFIG_HOME/yokoso/config.toml" <<EOT
[[launcher.modes]]
name = "zyxw-notes"
list = '$out/notes.sh'
run = 'printf "%s|%s\n" "\$1" "\$2" >$out/used'
icon = "file"

[[launcher.modes]]
name = "zyxw-live"
list = '$out/live.sh "\$1"'
live = true

[[launcher.modes]]
name = "zyxw-slow"
list = '$out/slow.sh'

[[launcher.modes]]
name = "zyxw-broken"
list = 'echo zyxw-oops >&2; exit 3'
EOT
