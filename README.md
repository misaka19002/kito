# kito

A small, fast desktop HTTP client — collections of requests in a tree, requests as tabs, responses
you can read.

Built in Rust with [CPUI](https://cpui.io), which renders the whole interface on the CPU: no GPU
context, no browser runtime, an idle window under 30 MB.

![kito](docs/screenshot.png)

With the sidebar switched away — the request takes the window:

![kito with the sidebar hidden](docs/screenshot-collapsed.png)

## What it does

- **A title row of its own** — the window keeps its buttons (the traffic lights on macOS) and the
  interface draws the strip they sit in: the sidebar switch comes right after them on the same row,
  where winc puts it, and the rest of the row drags the window.
- **A project tree** — collections and folders nested to any depth, requests under them, each
  tagged with its method. Folders fold away with their rows sliding rather than jumping; `+` on a
  folder adds a request inside it.
- **Tabs** — open several requests at once, each keeping its own Params/Headers/Body view and its
  own response. `✕` closes one.
- **Draggable splits** — the divider between the tree and the request, and the one between the
  request and the response, drag to whatever size you want; the width and height are remembered
  while the app runs. The switch in the title row slides the whole sidebar out to the left and back,
  and the request takes the window while it is gone.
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

The packaged build is `x86_64-apple-darwin` with a minimum system version of **macOS 15**.
`.cargo/config.toml` pins `MACOSX_DEPLOYMENT_TARGET=15.0`, so both the Rust code and the C
libraries linked into it agree on that floor:

```sh
rustup target add x86_64-apple-darwin
cargo build --release --target x86_64-apple-darwin
open target/x86_64-apple-darwin/release/kito
```

Check the floor the binary actually carries:

```sh
otool -l target/x86_64-apple-darwin/release/kito | awk '/LC_BUILD_VERSION/,/sdk/'
#   minos 15.0
```

## Install

```sh
brew tap misaka19002/tap
brew install --cask kito
```

Or take a build from [Releases](https://github.com/misaka19002/kito/releases). Both shapes carry
the same signed bundle:

| file | use |
|---|---|
| `kito-v<version>.dmg` | open it, drag `kito` into Applications |
| `kito-v<version>.zip` | unzip, move `kito.app` wherever you keep applications |

Each ships with a `.sha256` next to it. The build is signed ad-hoc — there is no Developer ID certificate
here — so a browser download arrives with a quarantine bit and macOS will refuse the first launch.
Clear it once:

```sh
xattr -dr com.apple.quarantine /Applications/kito.app
```

Homebrew is the smoother path precisely because `curl` downloads carry no quarantine bit, so the
prompt never appears. Releasing needs a tag:

```sh
git tag v0.0.2 && git push origin v0.0.2
```

That builds `x86_64-apple-darwin` on GitHub's Intel runner, `macos-15-intel`, refuses to package
unless `minos` is exactly `15.0`, wraps the binary in `kito.app`, signs it ad-hoc and publishes
`kito-v0.0.2.dmg` and `kito-v0.0.2.zip`, each with its sha256. The hash to paste into the cask is printed at the end of the
run.

If GitHub does not serve macOS runners on your account — the macOS jobs are then cancelled with
`The configuration 'macos-…' is not supported`, which is about the runner image and not about the
code — build the same disk image on your own Mac in one step:

```sh
./scripts/mac-build.sh            # build, assert minos 15.0 / x86_64, write .dmg and .zip
./scripts/mac-build.sh --check    # the assertions only
```

That script needs no runner at all, and it prints the `version` / `sha256` pair for the cask.

For a binary that runs on both Intel and Apple Silicon, build both targets and join them:

```sh
cargo build --release --target aarch64-apple-darwin
lipo -create -output kito \
  target/x86_64-apple-darwin/release/kito \
  target/aarch64-apple-darwin/release/kito
```

The window follows the system's light or dark appearance.

## Looking at it without a window

cpui draws into memory as well as into a window, which is the quickest way to check a layout
change — no display, no screenshots of a desktop. `--shot` renders two frames and writes a PNG:

```sh
cargo run -- --shot /tmp/kito.png --size 1180x760            # dark, 2x
cargo run -- --shot /tmp/kito-small.png --size 820x520       # smallest allowed window
cargo run -- --shot /tmp/kito-light.png --size 1180x760 --light
cargo run -- --shot /tmp/kito.png --size 900x600 --scale 1   # 1x pixels
```

The content pane sizes itself from the window and the sidebar width rather than from
`ui.available_width()`, which inside a split reports the outer width — that is what keeps Send
reachable once the sidebar is dragged wide. Below 560 px of pane the Send button moves under the
URL field instead of being pushed off the edge.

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
