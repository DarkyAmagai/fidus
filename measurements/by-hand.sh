#!/bin/sh
# Connects `loop --ai` to someone who answers by hand: leaves the prompt in one file and waits for
# the answer in another. Usage: by-hand.sh FOLDER
set -eu
mkdir -p "$1"
cat > "$1/$FIDUS_ATTEMPT.prompt.md"
until [ -f "$1/$FIDUS_ATTEMPT.txt" ]; do sleep 0.3; done
cat "$1/$FIDUS_ATTEMPT.txt"
