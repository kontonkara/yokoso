# The clock's format changed to one with seconds while the shell runs: it
# ticks every second from then on, not from the next minute.
conf=$XDG_CONFIG_HOME/yokoso/config.toml
says() { "$binary" msg dump | jq -r .time; }
sleep 0.3
# Clear of a minute's turning, which would tick the clock all the same.
if [ "$(date -u +%S)" -ge 50 ]; then
	sleep "$(awk "BEGIN { print 61 - $(date -u +%S) - $(date +%N) / 1e9 }")"
fi
printf '[bar.clock]\nformat = "%%H:%%M:%%S"\n' >"$conf"
sleep 0.5
first=$(says)
echo "$first" | grep -Eq '^[0-9]{2}:[0-9]{2}:[0-9]{2}$' || fail "the clock says $first, without seconds"
sleep 1.2
then=$(says)
[ "$then" != "$first" ] || fail "the clock stood at $first"
sleep 1.1
[ "$(says)" != "$then" ] || fail "the clock stood at $then"
