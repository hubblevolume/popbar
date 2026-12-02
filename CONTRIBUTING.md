# Contributing to PopBar

Thanks for taking a look. PopBar is a small macOS app written in Rust with a
few Objective-C shims, so the development loop is simple.

## Before you start

- macOS 11+ with the Xcode Command Line Tools (`xcode-select --install`).
- A recent stable Rust toolchain (`rustup update stable`).
- UI strings are currently Simplified Chinese; keep new ones consistent or add
  both languages if you introduce a localisation layer.

## Build, run, test

```sh
cargo run                       # run the app
cargo test                      # unit tests
cargo fmt --check               # formatting
cargo clippy --all-targets -- -D warnings
./package.sh                    # build dist/PopBar.app
```

CI runs exactly these on macOS. Please make sure `fmt` and `clippy` are clean
before opening a PR.

## What makes a good PR

- One focused change per PR, with a short explanation of the *why*.
- Bug fixes should come with a test when the logic is testable off-screen
  (selection math, script substitution, settings migration, URL handling…).
- UI changes: include a screenshot or a short screen recording.
- Do not add a dependency without saying why the standard library or an
  existing crate cannot do the job. Keep the dependency tree small.
- Do not include decompiled or otherwise third-party proprietary code or
  assets. Everything in this repository must be original work or permissively
  licensed.

## Reporting bugs

Please include:

- macOS version and Mac model (Apple Silicon / Intel),
- whether you are in clipboard mode or Accessibility mode,
- what you did, what you expected, and what happened,
- any relevant Console output (`log stream --predicate 'process == "PopBar"'`).

## Code of conduct

Be kind and assume good faith. Harassment or personal attacks are not welcome.