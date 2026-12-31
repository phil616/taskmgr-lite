#!/usr/bin/env bash
# Run from the tagged checkout after downloading both artifacts into dist/.
set -euo pipefail
: "${GH_REPO:?}" "${GITHUB_REF_NAME:?}"
tag=$GITHUB_REF_NAME
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && "$tag" == "v$version" ]]

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
awk -v heading="## $tag" '/^## / { found = ($0 == heading); next } found' CHANGELOG.md > "$work/notes.md"
grep -q '[^[:space:]]' "$work/notes.md"

linux=taskmgr-lite-$version-linux-x64
windows=taskmgr-lite-$version-windows-x64
assets=("$linux" "$linux.tar.gz" "$windows.exe" "$windows.zip")
cd dist
diff -u <(printf '%s\n' "${assets[@]}" | sort) <(find . -mindepth 1 -printf '%P\n' | sort)
for asset in "${assets[@]}"; do
  [[ -f "$asset" && -s "$asset" && ! -L "$asset" ]]
done
file "$linux" | grep 'ELF 64-bit.*x86-64'
file "$windows.exe" | grep 'PE32+ executable.*x86-64'
tar -xOzf "$linux.tar.gz" bin/taskmgr-lite | cmp "$linux" -
unzip -p "$windows.zip" TaskmgrLite.exe | cmp "$windows.exe" -
sha256sum "${assets[@]}" > SHA256SUMS
assets+=(SHA256SUMS)

# A failed API call must never be interpreted as an absent release.
gh api --paginate "repos/$GH_REPO/releases?per_page=100" --jq '.[].tag_name' > "$work/tags"
if grep -Fxq "$tag" "$work/tags"; then
  echo "A release or draft for $tag already exists. Inspect it before retrying." >&2
  exit 1
fi
commit=$(git rev-parse HEAD)
[[ $(gh api "repos/$GH_REPO/commits/$tag" --jq .sha) == "$commit" ]]
gh release create "$tag" "${assets[@]}" --verify-tag --draft \
  --title "Taskmgr Lite $tag" --notes-file "$work/notes.md"

# Check the exact file list and server-side hashes before making the release public.
api_url=$(gh release view "$tag" --json apiUrl --jq .apiUrl)
gh api "$api_url" > "$work/draft.json"
jq -e --arg tag "$tag" '.draft and .tag_name == $tag and all(.assets[]; .state == "uploaded")' "$work/draft.json"
jq -r '.assets[] | (.digest | ltrimstr("sha256:")) + "  " + .name' "$work/draft.json" | sort > "$work/remote"
sha256sum "${assets[@]}" | sort > "$work/local"
diff -u "$work/local" "$work/remote"
[[ $(gh api "repos/$GH_REPO/commits/$tag" --jq .sha) == "$commit" ]]
gh release edit "$tag" --draft=false --latest
