---
title: ws build
description: Builds your WebAssembly actions from their source in src/.
---

`itero ws build` builds each folder in `src/` into a
[WebAssembly action](/guides/actions/#webassembly-actions) of the same
name in `actions/`, with the language's own tool. Given a name, it builds
that folder only.

```sh
itero ws build [<name>] [--json]
```

The file in the folder says which language it is:

| `src/<name>/` holds | itero runs, in the folder | To install it |
|---|---|---|
| `Cargo.toml` | `cargo build --release --target wasm32-wasip1` | [rustup](https://rustup.rs), then `rustup target add wasm32-wasip1` |
| `go.mod` | `go build -o … .`, with `GOOS=wasip1 GOARCH=wasm` | [Go](https://go.dev/dl) |
| `app.js` | `jco componentize app.js --wit .itero/wit -n action …` | `npm install -g @bytecodealliance/jco @bytecodealliance/componentize-js` |
| `app.py` | `componentize-py -d .itero/wit -w action componentize app …` | `pip install componentize-py` |

```
$ itero ws build
   Compiling slugify v0.1.0 (/home/me/ws/src/slugify)
    Finished `release` profile [optimized] target(s) in 1.79s
built actions/slugify from src/slugify/ (Rust, 54 KB)
actions/summary is up to date with src/summary/
```

Each tool's own messages are shown as it runs (on stderr), then a line for
each action. Cargo and Go build only what changed, so they run each time. A
JavaScript or Python component is built again only when its source changed
(a file under `src/<name>/`, apart from `node_modules/`, `__pycache__/` and
`target/`), its action in `actions/` was replaced or removed, or a new itero
brings a new world; otherwise it is up to date. A package it imports from
outside its folder is not part of its source: after upgrading one, change
the source or remove the action to build it again. For JavaScript and
Python, the build first writes itero's world and WASI 0.2's WIT into
`.itero/wit/`, the interface the component is built against.

Before the module becomes the action, itero loads it as
[`itero ws check`](/commands/check/) and a step do, and compiles it into
`.itero/wasm/` for its first step. A folder that fails leaves its action as
it was, and the others are still built; then every problem is told under
its folder, as `itero ws check` tells them, and it exits 1:

```
$ itero ws build
built actions/slugify from src/slugify/ (Rust, 54 KB)
src/fetch/
  error: needs jco: npm install -g @bytecodealliance/jco @bytecodealliance/componentize-js
src/notes/
  warning: has none of Cargo.toml, go.mod, app.js, app.py: not built
1 error, 1 warning
```

A folder holds one language (one of the four files), and a Rust crate one
binary. A folder with none of the four files is not built, with a warning
(an error when it is the one named); hidden folders are passed over. itero
installs no toolchain: a missing one is said with how to get it.

`--json` prints what was built and the problems, as `itero ws check --json`
gives them:

```json
{"built": [{"action": "slugify", "file": "actions/slugify", "language": "rust", "bytes": 54476, "up_to_date": false}],
 "errors": [], "warnings": []}
```

It works on this machine only, so not over [`--context`](/commands/context/).
