#!/bin/sh
# Builds the Gull Island download from the last tutorial chapter:
#
#     packaging/gull-island/build.sh QVC OUTPUT_DIRECTORY
#
# QVC is the compiler to build it with, whose version names the archive,
# OUTPUT_DIRECTORY/gull-island-vVERSION.zip. The script prints its path.
set -eu

if [ $# -ne 2 ]; then
    echo "usage: $0 QVC OUTPUT_DIRECTORY" >&2
    exit 2
fi
qvc=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

version=$("$qvc" --version)
version=${version#qvc }
archive=$out/gull-island-v$version.zip
if [ -e "$archive" ]; then
    echo "$archive exists already" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
game=$work/gull-island

"$qvc" "$root/docs/tutorial/14-a-light-in-the-dark/island.qv" -o "$game"
# The texts have DOS line endings, as they may be read there.
sed 's/$/\r/' "$here/README.TXT" > "$game/README.TXT"
sed 's/$/\r/' "$root/LICENSE" > "$game/LICENSE.TXT"

# Exactly these files, and so no interpreter's.
expected='LICENSE.TXT LOGDIR OBJECT PICDIR README.TXT SNDDIR VIEWDIR VOL.0 WORDS.TOK'
found=$(cd "$game" && LC_ALL=C ls -A | tr '\n' ' ')
if [ "${found% }" != "$expected" ]; then
    echo "unexpected files in the game: $found" >&2
    exit 1
fi
# None of them may be a directory, or a link, which could hold or lead to
# something else. Only the files checked here are archived, by name.
set --
for file in $expected; do
    if [ -L "$game/$file" ] || [ ! -f "$game/$file" ]; then
        echo "$file is not a regular file" >&2
        exit 1
    fi
    set -- "$@" "gull-island/$file"
done

(cd "$work" && zip -q -X "$archive" "$@")
echo "$archive"
