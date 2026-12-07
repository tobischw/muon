#!/bin/sh
# Prints the commits on this branch that its default branch doesn't have.
base=$(git symbolic-ref --quiet --short refs/remotes/origin/HEAD 2>/dev/null || echo main)
git log --no-merges --format='%h %s' "$base"..HEAD
