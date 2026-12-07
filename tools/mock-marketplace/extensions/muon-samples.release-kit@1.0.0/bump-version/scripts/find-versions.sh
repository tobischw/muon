#!/bin/sh
# Lists the files that hold a project version, as "path: version". Run from the project's root.
for file in package.json Cargo.toml pyproject.toml; do
  [ -f "$file" ] || continue
  case "$file" in
    package.json) version=$(sed -n 's/^  "version": "\(.*\)",*$/\1/p' "$file" | head -n 1) ;;
    *) version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$file" | head -n 1) ;;
  esac
  [ -n "$version" ] && echo "$file: $version"
done
exit 0
