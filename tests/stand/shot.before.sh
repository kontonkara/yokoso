# Screenshots and recordings go into folders of the stand's own. The
# recorder is a stand-in: it writes down its words, writes its file when it
# is interrupted, and is gone by itself after a while should no one stop it.
mkdir -p "$out/shots" "$out/videos"
cat >"$out/zyxw-recorder" <<'EOT'
#!/usr/bin/env perl
my $file = $ARGV[0];
open(my $said, '>', "$0.args") or die;
print $said "@ARGV\n";
close($said);
open(my $pid, '>', "$0.pid") or die;
print $pid "$$\n";
close($pid);
$SIG{INT} = sub {
	open(my $video, '>', $file) or die;
	print $video "recorded\n";
	close($video);
	exit 0;
};
for (1 .. 300) { select(undef, undef, undef, 0.1); }
EOT
chmod +x "$out/zyxw-recorder"
cat >"$XDG_CONFIG_HOME/yokoso/config.toml" <<EOT
[shot]
folder = "$out/shots"
videos = "$out/videos"
recorder = "$out/zyxw-recorder {file}"
delay = 3
EOT
