# Publishing to npm and crates.io

Published versions are permanent, so publish only from a released tag.

## npm (`free-typo-code`)

The package in `packaging/npm/free-typo-code/` downloads the `freepi-vVERSION` release archive and verifies it.
After the GitHub release exists:

```sh
gh release download freepi-vVERSION -p SHA256SUMS.txt -D /tmp/typo-release
python3 packaging/npm/prepare.py VERSION /tmp/typo-release/SHA256SUMS.txt
cd packaging/npm/free-typo-code && npm test && npm publish
```

## crates.io (`free-typo-code`)

Three bundled crates differ from anything on the registry and must be published
first. Skip any whose version is already there; bump its version if it changed.

```sh
(cd vendor/json && cargo publish)
(cd vendor/windows-pipe && cargo publish)
(cd vendor/windows-shell-job && cargo publish)
cargo publish --locked
```

The other bundled libraries are replaced by their registry releases in the
published crate. Their sources match upstream apart from formatting, import
order, removed files and, in `unicode-normalization`, the use of `Vec` instead of
`tinyvec`. If you change one of them, publish it under a `typo-` name as well.
