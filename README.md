# kito

A small, fast desktop HTTP client — collections of requests in a tree, requests as tabs, responses
you can read.

Built in Rust with [CPUI](https://cpui.io), which renders the whole interface on the CPU: no GPU
context, no browser runtime, an idle window under 30 MB.

![kito](docs/screenshot.png)

## What it does

- **A project tree** — collections and folders nested to any depth, requests under them, each
  tagged with its method. Folders fold away; `+` on a folder adds a request inside it.
- **Tabs** — open several requests at once, each keeping its own Params/Headers/Body view and its
  own response. `✕` closes one.
- **Draggable splits** — the divider between the tree and the request, and the one between the
  request and the response, drag to whatever size you want; the width and height are remembered
  while the app runs.
- **Requests** — method, URL, query parameters, headers, and a body that is none, JSON, text or
  form encoded. Enabled-but-empty parameters are left out; a JSON body is sent with
  `Content-Type: application/json` unless a header says otherwise. <kbd>Enter</kbd> in the URL
  sends.
- **Responses** — status, elapsed time and size, the body re-indented when it is JSON, and the
  headers as a table. Text is selectable, so it copies the usual way.
- **Autosave** — every edit is written to `~/.kito/workspace.json` a moment after you stop typing,
  and once more when the window closes. A file that cannot be read is kept beside the new one as
  `.json.bak`.

Requests run on a worker thread, so the window never waits on the network, and a request that
takes longer than 30 seconds is given up on.

## Running it

Rust 1.101.0 is pinned in `rust-toolchain.toml`; `rustup` fetches it on first build.

```sh
cargo run --release
```

### On an Intel Mac

CPUI needs macOS 13 or newer. A build for this machine targets `x86_64-apple-darwin`:

```sh
rustup target add x86_64-apple-darwin
cargo build --release --target x86_64-apple-darwin
open target/x86_64-apple-darwin/release/kito
```

For a binary that runs on both Intel and Apple Silicon, build both targets and join them:

```sh
cargo build --release --target aarch64-apple-darwin
lipo -create -output kito \
  target/x86_64-apple-darwin/release/kito \
  target/aarch64-apple-darwin/release/kito
```

The window follows the system's light or dark appearance.

## Where things live

Everything lives in `~/.kito/workspace.json` — collections, folders, requests. Deleting it starts
you from the example project again.

## Tests

```sh
cargo test
```

Covers the workspace round trip (folders and requests stay apart in JSON), lookups at any depth,
id allocation, URL building from a base URL and parameters, and how sizes are shown.

## Not there yet

Authentication helpers, environment variables, import/export (cURL, OpenAPI), request history, and
drag-and-drop of requests between folders.

## License

MIT.
