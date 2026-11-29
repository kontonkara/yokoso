# Launching: an application found among the desktop entries, by what is
# typed; started in its own directory, apart from the shell; and kept, so
# that what was typed before it finds it first next time.
apps=$XDG_DATA_HOME/applications
mkdir -p "$apps/tools"
cat >"$out/started.sh" <<'EOT'
#!/bin/sh
pwd >"$0.where"
env >"$0.env"
echo "$@" >"$0.args"
EOT
chmod +x "$out/started.sh"
cat >"$apps/tools/stand-tool.desktop" <<EOT
[Desktop Entry]
Type=Application
Name=Stand Tool
GenericName=Thing Finder
Keywords=probe;
Exec=$out/started.sh --from %U
Path=$out
Actions=other;

[Desktop Action other]
Name=Other Way
Exec=$out/started.sh --other
EOT
cat >"$apps/hidden.desktop" <<EOT
[Desktop Entry]
Type=Application
Name=Stand Hidden
Exec=true
NoDisplay=true
EOT
"$binary" apps | grep -q '^tools-stand-tool	Stand Tool	' || fail "the entry is not found: $("$binary" apps)"
"$binary" apps | grep -q 'Stand Hidden' && fail "a hidden entry is listed"
[ "$("$binary" apps probe | head -n 1 | cut -f 1)" = tools-stand-tool ] || fail "a keyword does not find it: $("$binary" apps probe)"
"$binary" launch tools-stand-tool st || fail "it did not start"
for _ in $(seq 30); do
	[ -s "$out/started.sh.where" ] && break
	sleep 0.1
done
[ "$(cat "$out/started.sh.where")" = "$out" ] || fail "it started in $(cat "$out/started.sh.where"), not its Path"
[ "$(cat "$out/started.sh.args")" = "--from" ] || fail "its arguments were $(cat "$out/started.sh.args")"
# The session's environment, not what the shell set for its own drawing.
if grep -q "^mesa_glthread=" "$out/started.sh.env"; then
	fail "it has the shell's own mesa_glthread"
fi
grep -q "^__EGL_VENDOR_LIBRARY_FILENAMES=" "$out/started.sh.env" || fail "it lost the session's EGL vendor"
"$binary" launch tools-stand-tool/other || fail "its action did not start"
sleep 0.5
[ "$(cat "$out/started.sh.args")" = "--other" ] || fail "the action ran $(cat "$out/started.sh.args")"
jq -e '.learned.st["tools-stand-tool"] == 1 and (.apps["tools-stand-tool"].score > 1.9)' \
	"$XDG_STATE_HOME/yokoso/launches.json" >/dev/null || fail "not kept: $(cat "$XDG_STATE_HOME/yokoso/launches.json")"
if "$binary" launch no-such-app 2>/dev/null; then
	fail "an app not there was started"
fi
