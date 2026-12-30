#!/usr/bin/env bash
# Releases the version in Cargo.toml from your own Mac, for when GitHub's machines can't. Needs Docker, gh and rustup.
#   scripts/release.sh             builds and tries everything, publishes nothing
#   scripts/release.sh --publish   and puts it on GitHub: the programs, checksums and the Docker image
# What's out already stays as it is, so it can be run again.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=EzekielEnns/si-chan
image=ghcr.io/ezekielenns/si-chan
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
tag="v$version"
platforms=linux/amd64,linux/arm64
out=target/release-files

if [ "${1:-}" = --publish ]; then
  [ -z "$(git status --porcelain)" ] || { echo "Commit or put away your changes first."; exit 1; }
  git fetch -q --tags origin main
  if git rev-parse -q --verify "refs/tags/$tag" > /dev/null; then same_as=$tag; else same_as=origin/main; fi
  git diff --quiet "$same_as" -- src harness Cargo.toml Cargo.lock Dockerfile || { echo "This isn't the code of $same_as, so it isn't $tag."; exit 1; }
  gh auth status 2>&1 | grep -q write:packages || { echo "Your login can't publish the image yet: gh auth refresh -s write:packages"; exit 1; }
fi

cargo test --locked
rm -rf "$out" && mkdir -p "$out"
rustup target add aarch64-apple-darwin x86_64-apple-darwin
for a in amd64 arm64; do
  mkdir -p "$out/linux-$a" "$out/darwin-$a"
  docker buildx build --platform "linux/$a" --target program --output "$out/linux-$a" .
  rust=$([ $a = amd64 ] && echo x86_64 || echo aarch64)-apple-darwin
  cargo build --release --locked --target "$rust"
  cp "target/$rust/release/chan" "$out/darwin-$a/"
done
for n in linux-amd64 linux-arm64 darwin-amd64 darwin-arm64; do
  COPYFILE_DISABLE=1 tar --no-xattrs --uid 0 --gid 0 -czf "$out/chan-$n.tar.gz" -C "$out/$n" chan
done
(cd "$out" && shasum -a 256 chan-*.tar.gz > SHA256SUMS)
[ "$("$out/darwin-$(uname -m | sed s/x86_64/amd64/)/chan" --version)" = "chan $version" ]
docker buildx build --platform "$platforms" --output type=oci,dest="$out/image.tar" .
echo "$tag is built, in $out."

[ "${1:-}" = --publish ] || { echo "Nothing is published. With --publish it is."; exit 0; }
gh auth token | docker login ghcr.io -u "${repo%/*}" --password-stdin
docker buildx build --platform "$platforms" --push -t "$image:$version" -t "$image:latest" \
  --label "org.opencontainers.image.source=https://github.com/$repo" --label "org.opencontainers.image.licenses=MIT" .
if gh release view "$tag" -R "$repo" > /dev/null 2>&1; then
  echo "The programs of $tag are out already."
else
  gh release create "$tag" -R "$repo" --target "$(git rev-parse HEAD)" --title "SI-chan $version" --generate-notes --latest \
    "$out"/chan-*.tar.gz "$out/SHA256SUMS"
fi
echo "$tag is out: https://github.com/$repo/releases/tag/$tag"
