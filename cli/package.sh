#!/bin/sh
# Packages the crate for crates.io, with the project template it carries (ADR 0004), and runs the
# packaged CLI. Publishes only with `--publish`: a published version is permanent.
set -eu
cd "$(dirname "$0")"

if [ -n "$(git status --porcelain -- . ../references)" ]; then
    echo "commit your changes first: the package must match a commit" >&2
    exit 1
fi

# A fresh timestamp runs the build script again, which writes the bundle...
rm -f template.bundle
touch build.rs
CLEANSTACK_BUNDLE="$PWD/template.bundle" cargo build --locked

# `--allow-dirty` is for template.bundle alone, which git ignores...
cargo package --locked --allow-dirty --target-dir target

version=$(cargo pkgid | sed 's/.*[#@]//')
trial=$(mktemp -d)
trap 'rm -rf "$trial"' EXIT
tar -xzf "target/package/cleanstack-$version.crate" -C "$trial"
cargo install --quiet --locked --path "$trial/cleanstack-$version" --root "$trial/installed"
(
    cd "$trial"
    installed/bin/cleanstack new shop >/dev/null
    installed/bin/cleanstack new shop-api --api >/dev/null
)
test -f "$trial/shop/package.json"
test -f "$trial/shop-api/Cargo.toml"
test ! -e "$trial/shop-api/package.json"
echo "cleanstack $version is ready: target/package/cleanstack-$version.crate"

if [ "${1:-}" = "--publish" ]; then
    cargo publish --locked --allow-dirty
fi
