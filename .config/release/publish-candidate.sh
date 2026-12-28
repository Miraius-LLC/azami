#!/bin/sh
# Called only by an authorized Release run. Tests replace gh with a local fixture.
set -eu
: "${RELEASE_TAG:?}" "${RELEASE_COMMIT:?}" "${GITHUB_REPOSITORY:?}"
case "$RELEASE_COMMIT" in *[!0123456789abcdef]*) exit 1 ;; esac
test "${#RELEASE_COMMIT}" -eq 40
manifest=${1:?manifest path}
artifacts=${2:?artifact directory}
jq -e --arg tag "$RELEASE_TAG" '
  ($tag | test("\\Av(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)-rc\\.[1-9][0-9]*\\z")) and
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
release=$(printf '%s\n' "$releases" | jq -ce --arg tag "$RELEASE_TAG" '[.[][] | select(.tag_name == $tag)] | if length <= 1 then . else error("duplicate release") end')
release_count=$(printf '%s\n' "$release" | jq length)
if [ "$release_count" = 0 ]; then
  notes=$(mktemp)
  trap 'rm -f "$notes"' EXIT
  jq -r '.announcement_github_body // ""' "$manifest" > "$notes"
  title=$(jq -er '.announcement_title' "$manifest")
  # Lost responses stop this run. A retry inspects the release before any write.
  gh release create "$RELEASE_TAG" --verify-tag --target "$RELEASE_COMMIT" \
    --prerelease --latest=false --title "$title" --notes-file "$notes"
fi
release=$(gh api "$repo/releases/tags/$RELEASE_TAG")
printf '%s\n' "$release" | jq -e --arg tag "$RELEASE_TAG" '.tag_name == $tag and .prerelease == true and .draft == false' >/dev/null
# Check every existing asset before uploading anything. Never clobber a public byte.
digest() {
  checksum=$(sha256sum "$1") || return
  printf 'sha256:%s\n' "${checksum%% *}"
}
upload_missing() {
  file_count=$#
  for file in "$@"; do
    test -f "$file"
    test ! -L "$file"
    name=${file##*/}
    expected=$(digest "$file")
    asset=$(printf '%s\n' "$release" | jq -ce --arg name "$name" '[.assets[] | select(.name == $name)] | if length <= 1 then . else error("duplicate asset") end')
    asset_count=$(printf '%s\n' "$asset" | jq length)
    if [ "$asset_count" = 0 ]; then
      set -- "$@" "$file"
    elif ! printf '%s\n' "$asset" | jq -e --arg digest "$expected" '.[0].state == "uploaded" and .[0].digest == $digest' >/dev/null; then
      echo "Existing asset $name differs or has no verified digest. Stop; use the next RC for changed bytes." >&2
      exit 1
    fi
  done
  # Only the missing paths appended after the original list may be uploaded.
  shift "$file_count"
  for file in "$@"; do
    # No --clobber: a concurrently appearing asset causes a failure, never replacement.
    gh release upload "$RELEASE_TAG" "$file"
  done
  uploaded=$#
}
set -- "$artifacts"/*
upload_missing "$@"
# Verify responses too; an uncertain upload is resolved by the next approved retry.
release=$(gh api "$repo/releases/tags/$RELEASE_TAG")
for file in "$@"; do
  expected=$(digest "$file")
  printf '%s\n' "$release" | jq -e --arg name "${file##*/}" --arg digest "$expected" \
    'any(.assets[]; .name == $name and .state == "uploaded" and .digest == $digest)' >/dev/null
done
test "$(gh api "$repo/releases/latest" --jq .id)" = "$latest_before"
printf 'Verified candidate %s; uploaded %s missing assets; stable latest unchanged.\n' "$RELEASE_TAG" "$uploaded"
