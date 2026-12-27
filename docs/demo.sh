#!/bin/bash
# Records docs/demo.gif and docs/sample.png again. Run it from anywhere:
#     docs/demo.sh
# Needs vhs, ttyd, ffmpeg and a Nerd Font (FontFamily in docs/demo.tape).
# zch runs in a temporary HOME, so the real ~/.zch is never touched.
set -euo pipefail
cd "$(dirname "$0")/.."

port=10099 # not 10043, where a real zch may be listening
if nc -z 127.0.0.1 $port; then echo "port $port is in use" >&2; exit 1; fi
cargo build --release --locked
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

DEMO=$(cd "$(mktemp -d)" && pwd -P) # the real path, so that zch shows it as ~
export DEMO
trap 'rm -rf "$DEMO"' EXIT
folder="$DEMO/home/cp/round835"
mkdir -p "$folder" "$DEMO/home/.zch"
echo '{ "editor": "true", "theme": "prsweet" }' > "$DEMO/home/.zch/config.json"
printf %s "$version" > "$DEMO/home/.zch/last_version" # no what's-new sheet

cat > "$DEMO/problem.json" <<'JSON'
{
  "name": "C. Advantage",
  "url": "https://codeforces.com/contest/1760/problem/C",
  "timeLimit": 2000,
  "tests": [
    { "input": "1\n4\n6 6 2 5\n", "output": "0 0 -4 -1\n" },
    { "input": "2\n4\n4 7 3 5\n5\n1 2 3 4 9\n", "output": "-3 2 -4 -2\n-8 -7 -6 -5 5\n" },
    { "input": "1\n3\n8 8 8\n", "output": "0 0 0\n" }
  ]
}
JSON

# solution <what to subtract>: the strongest needs the runner-up, not itself.
solution() {
  cat <<CPP
// URL: https://codeforces.com/contest/1760/problem/C
#include <algorithm>
#include <iostream>
#include <vector>
using namespace std;

int main() {
    int t;
    cin >> t;
    while (t--) {
        int n;
        cin >> n;
        vector<int> a(n);
        for (int &x : a) cin >> x;
        vector<int> s = a;
        sort(s.rbegin(), s.rend());
        for (int x : a) cout << x - ($1) << ' ';
        cout << '\n';
    }
}
CPP
}
solution 's[0]' > "$DEMO/wrong.cpp"
solution 'x == s[0] ? s[1] : s[0]' > "$DEMO/right.cpp"

# The tape starts this one: zch, and what happens beside it.
cat > "$DEMO/play" <<PLAY
#!/bin/bash
export HOME="$DEMO/home" ZCH_PORT=$port ZCH_COLOR=truecolor
cd "$folder"
(
  sleep 4
  curl -s --data-binary "@$DEMO/problem.json" http://127.0.0.1:$port/
  cp "$DEMO/wrong.cpp" C__Advantage.cpp
  # The first run leaves a binary; the fix lands while its result is read.
  until [ ! -d "$DEMO" ] || [ -n "\$(ls "$DEMO/home/.zch/.bin")" ]; do sleep 0.2; done
  sleep 2
  cp "$DEMO/right.cpp" C__Advantage.cpp
) > /dev/null 2>&1 &
clear
"$PWD/target/release/zch"
PLAY
chmod +x "$DEMO/play"

vhs docs/demo.tape
