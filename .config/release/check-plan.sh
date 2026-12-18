#!/bin/sh
set -eu
file=${1:?manifest}
tag=${2:?tag}
prerelease=false
case "$tag" in *-rc.*) prerelease=true ;; esac
jq -e --arg tag "$tag" --argjson prerelease "$prerelease" '
 ($tag | test("\\Av(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)(-rc\\.[1-9][0-9]*)?\\z")) and
 .announcement_tag == $tag and .announcement_is_prerelease == $prerelease and
 .publish_prereleases == false and
 ([.artifacts[] | select(.kind == "installer")] | length == 0)
' "$file" >/dev/null
