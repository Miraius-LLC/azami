#!/usr/bin/env bash
# Called only by an authorized Release run. Tests replace gh with a local fixture.
set -euo pipefail
: "${RELEASE_TAG:?}" "${RELEASE_COMMIT:?}" "${GITHUB_REPOSITORY:?}"
[[ "$RELEASE_TAG" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)-rc\.[1-9][0-9]*$ ]]
[[ "$RELEASE_COMMIT" =~ ^[0-9a-f]{40}$ ]]
manifest=${1:?manifest path}
artifacts=${2:?artifact directory}
jq -e --arg tag "$RELEASE_TAG" '
  .announcement_tag == $tag and .announcement_is_prerelease == true and
  .publish_prereleases == false
' "$manifest" >/dev/null
for target in aarch64-apple-darwin x86_64-unknown-linux-gnu; do
  name="azami-$target.tar.xz"
  test -f "$artifacts/$name"
  test -f "$artifacts/$name.sha256"
  (cd "$artifacts" && sha256sum --check "$name.sha256")
done
repo="repos/$GITHUB_REPOSITORY"
# Resolve annotated tags via the commits API, not the release target branch name.
test "$(gh api "$repo/commits/$RELEASE_TAG" --jq .sha)" = "$RELEASE_COMMIT"
latest_before=$(gh api "$repo/releases/latest" --jq .id)
# A failed lookup is not proof of absence. List all pages successfully first.
releases=$(gh api --paginate --slurp "$repo/releases?per_page=100")
release=$(jq -ce --arg tag "$RELEASE_TAG" '[.[][] | select(.tag_name == $tag)] | if length <= 1 then . else error("duplicate release") end' <<< "$releases")
if [[ $(jq length <<< "$release") == 0 ]]; then
  notes=$(mktemp)
  trap 'rm -f "$notes"' EXIT
  jq -r '.announcement_github_body // ""' "$manifest" > "$notes"
  title=$(jq -er '.announcement_title' "$manifest")
  # Lost responses stop this run. A retry inspects the release before any write.
  gh release create "$RELEASE_TAG" --verify-tag --target "$RELEASE_COMMIT" \
    --prerelease --latest=false --title "$title" --notes-file "$notes"
fi
release=$(gh api "$repo/releases/tags/$RELEASE_TAG")
jq -e --arg tag "$RELEASE_TAG" '.tag_name == $tag and .prerelease == true and .draft == false' <<< "$release" >/dev/null
# Check every existing asset before uploading anything. Never clobber a public byte.
shopt -s nullglob
files=("$artifacts"/*)
((${#files[@]} > 0))
missing=()
for file in "${files[@]}"; do
  test -f "$file" && test ! -L "$file"
  name=${file##*/}
  expected="sha256:$(sha256sum "$file" | cut -d ' ' -f 1)"
  asset=$(jq -ce --arg name "$name" '[.assets[] | select(.name == $name)] | if length <= 1 then . else error("duplicate asset") end' <<< "$release")
  if [[ $(jq length <<< "$asset") == 0 ]]; then
    missing+=("$file")
  elif ! jq -e --arg digest "$expected" '.[0].state == "uploaded" and .[0].digest == $digest' <<< "$asset" >/dev/null; then
    echo "Existing asset $name differs or has no verified digest. Stop; use the next RC for changed bytes." >&2
    exit 1
  fi
done
uploaded=0
# Bash 3.2 treats an empty array as unset under nounset.
if [[ -n ${missing[0]:-} ]]; then
  for file in "${missing[@]}"; do
    # No --clobber: a concurrently appearing asset causes a failure, never replacement.
    gh release upload "$RELEASE_TAG" "$file"
  done
  uploaded=${#missing[@]}
fi
# Verify responses too; an uncertain upload is resolved by the next approved retry.
release=$(gh api "$repo/releases/tags/$RELEASE_TAG")
for file in "${files[@]}"; do
  expected="sha256:$(sha256sum "$file" | cut -d ' ' -f 1)"
  jq -e --arg name "${file##*/}" --arg digest "$expected" \
    'any(.assets[]; .name == $name and .state == "uploaded" and .digest == $digest)' <<< "$release" >/dev/null
done
test "$(gh api "$repo/releases/latest" --jq .id)" = "$latest_before"
printf 'Verified candidate %s; uploaded %s missing assets; stable latest unchanged.\n' "$RELEASE_TAG" "$uploaded"
