#!/usr/bin/env bash
# pack.sh TARGET: puts the program built for a target in packed/, with its license, and tries it.
set -euo pipefail

target=$1
name=mylines-$target
program=mylines
if [[ $target == *windows* ]]; then
  program=mylines.exe
fi

rm -rf packed
mkdir -p "packed/$name"
cp "target/$target/release/$program" README.md LICENSE "packed/$name/"
cd packed
if [[ $target == *windows* ]]; then
  7z a "$name.zip" "$name" >/dev/null
  rm -r "$name"
  7z x "$name.zip" >/dev/null
else
  tar -czf "$name.tar.gz" "$name"
  rm -r "$name"
  tar -xzf "$name.tar.gz"
fi

if [[ $target == aarch64-apple-darwin && $(uname -m) != arm64 ]]; then
  # An Intel Mac cannot run it, but it can check that it is for arm64 and has the signature that macOS asks for.
  lipo "$name/$program" -verify_arch arm64
  codesign --verify "$name/$program"
  rm -r "$name"
  ls -l
  exit
fi

# In a file with an old line and a new one, only the new one gets format.
program=$PWD/$name/$program
trial=$(mktemp -d)
cd "$trial"
git init --quiet
printf 'old  line\n' >file
git add file
git -c user.name=Ana -c user.email=ana@example.com commit --quiet --message=old
printf 'new  line\n' >>file
"$program" "tr -s ' '" file
if [[ $(cat file) != $'old  line\nnew line' ]]; then
  echo "the packed program leaves '$(cat file)'" >&2
  exit 1
fi
cd - >/dev/null
rm -rf "$trial"
if [[ $target == *linux* ]] && LC_ALL=C grep -aq 'ld-musl\|ld-linux' "$program"; then
  echo "the program needs libraries of the system" >&2
  exit 1
fi
rm -r "$name"
ls -l
