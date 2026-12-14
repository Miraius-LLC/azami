#!/usr/bin/env bash
set -euo pipefail
file=${1:?manifest}
tag=${2:?tag}
[[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.[1-9][0-9]*)?$ ]]
prerelease=false
if [[ "$tag" == *-rc.* ]]; then prerelease=true; fi
jq -e --arg tag "$tag" --argjson prerelease "$prerelease" '
 .announcement_tag == $tag and .announcement_is_prerelease == $prerelease and
 .publish_prereleases == false and
 ([.artifacts[] | select(.kind == "installer")] | length == 0)
' "$file" >/dev/null
