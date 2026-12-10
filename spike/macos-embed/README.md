# macOS tab-embedding spike (M0)

Throwaway crate that answers one question for the macOS port: how can tab browsers live inside the Views window next to the UI view, the way Inertial does on Windows? Findings are in [docs/macos-port.md](../../docs/macos-port.md#m0-spike-tab-embedding-on-macos-done-2026-12-06). Not part of the workspace and not meant to be merged as is.

## Build and run

```bash
export CARGO_TARGET_DIR=/tmp/spike-target CEF_PATH=/tmp/cef
cargo build
"$CARGO_TARGET_DIR/debug/bundle" "$CARGO_TARGET_DIR/debug" /tmp/spike-app
SPIKE_TAB_STYLE=alloy SPIKE_EXT="$PWD/test-extension" /tmp/spike-app/spike.app/Contents/MacOS/spike
```

That is the working combination (Alloy window, Alloy tabs as child views). With the defaults (Chrome tabs) CEF rejects the tabs and the app does not exit on its own.

Requires Xcode command line tools, CMake and Ninja (`brew install cmake ninja`). The first build downloads CEF into `CEF_PATH`.

Environment switches for `src/main.rs`:

| Variable | Values | Default |
|---|---|---|
| `SPIKE_WINDOW_STYLE` | `alloy`, `chrome` | `alloy` |
| `SPIKE_TAB_STYLE` | `alloy`, `chrome` | `chrome` |
| `SPIKE_TAB_HOST` | `child`, `overlay` | `child` |
| `SPIKE_DOCLOSE` | `remove` (return 1, remove the view), `0` | `remove` |
| `SPIKE_EXT` | path of an unpacked extension for `--load-extension` (see `test-extension/`) | unset |
| `SPIKE_HOLD` | `1` keeps the window open and logs input values every 1.5 s | unset |

## Files
- `src/main.rs`: current spike (Views `BrowserView` tabs).
- `src/mac.rs`: `NSApplication` subclass implementing `CefAppProtocol`.
- `src/helper.rs`: helper executable used for the five `Helper` apps.
- `src/bundle.rs`: builds `spike.app` with `cef::build_util::mac::bundle`.
- `results/main-native-child-runs1-3.rs.txt`: the earlier native-child-view version used for runs 1 to 3.
- `results/run*.txt`: logs of every run quoted in the findings.
