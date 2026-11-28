# yokoso dmenu: lines on stdin chosen from in the launcher, the one chosen
# on stdout, 1 for none; as dmenu's options have it, a line with commas and
# quotes as it is.
launcher() { "$binary" msg dump | jq -r ".launcher.$1"; }
shown() { "$binary" msg dump | jq '[.surfaces[] | select(.key | test("Launcher"))] | length'; }
until_shown() {
	for _ in $(seq 40); do
		[ "$(shown)" = "$1" ] && return 0
		sleep 0.1
	done
	fail "the launcher's surface is $(shown), not $1"
}
# Asks with `options`, the lines on stdin; the answer in $out/said, the
# code in $out/code once it is done.
ask() {
	rm -f "$out/said" "$out/code"
	(
		# Under set -e: a 1 must not end the subshell before it is kept.
		if printf '%s\n' "alpha" "beta" 'a, "quoted" one' | "$binary" dmenu "$@" >"$out/said"; then
			echo 0
		else
			echo $?
		fi >"$out/code"
	) &
	own $!
	until_shown 1
	sleep 0.4
}
done_with() {
	for _ in $(seq 40); do
		[ -s "$out/code" ] && break
		sleep 0.1
	done
	[ "$(cat "$out/code" 2>/dev/null)" = "$1" ] || fail "dmenu ended with $(cat "$out/code" 2>/dev/null), not $1"
	until_shown 0
}
sleep 0.3
ask -p "Pick one"
[ "$(launcher 'hits | join("|")')" = 'line:alpha|line:beta|line:a, "quoted" one' ] || fail "lines shown: $(launcher hits)"
shot lines
wtype "quo"
sleep 0.3
wtype -k Return
done_with 0
[ "$(cat "$out/said")" = 'a, "quoted" one' ] || fail "chose $(cat "$out/said")"
# Its number; a line chosen at first.
ask --index --select beta
[ "$(launcher chosen)" = 1 ] || fail "--select chose $(launcher chosen)"
wtype -k Return
done_with 0
[ "$(cat "$out/said")" = 1 ] || fail "--index said $(cat "$out/said")"
# Escape: none, 1.
ask
wtype -k Escape
done_with 1
[ ! -s "$out/said" ] || fail "Escape said $(cat "$out/said")"
# What is typed, none fitting, is the answer; with --only-match, it is not.
ask
wtype "zzz"
sleep 0.3
wtype -k Return
done_with 0
[ "$(cat "$out/said")" = zzz ] || fail "typed, said $(cat "$out/said")"
ask --only-match
wtype "zzz"
sleep 0.3
wtype -k Return
done_with 1
# A password: dots, no lines, what is typed answered.
ask --password -p Secret
[ "$(launcher 'hits | length')" = 0 ] || fail "a password shows lines: $(launcher hits)"
wtype "hunter2"
sleep 0.3
shot password
wtype -k Return
done_with 0
[ "$(cat "$out/said")" = hunter2 ] || fail "the password said $(cat "$out/said")"
# Asked again at once, while the first still closes: the second has the
# keys too.
rm -f "$out/first" "$out/second"
(
	if a=$(printf 'x\ny\n' | "$binary" dmenu); then echo "$a" >"$out/first"; fi
	if b=$(printf '1\n2\n' | "$binary" dmenu); then echo "$b" >"$out/second"; fi
) &
own $!
until_shown 1
sleep 0.4
wtype -k Return
for _ in $(seq 30); do
	[ -s "$out/first" ] && break
	sleep 0.1
done
[ "$(cat "$out/first" 2>/dev/null)" = x ] || fail "the first said $(cat "$out/first" 2>/dev/null)"
sleep 0.4
wtype "2"
sleep 0.3
wtype -k Return
for _ in $(seq 30); do
	[ -s "$out/second" ] && break
	sleep 0.1
done
[ "$(cat "$out/second" 2>/dev/null)" = 2 ] || fail "asked again at once, it said $(cat "$out/second" 2>/dev/null)"
until_shown 0
