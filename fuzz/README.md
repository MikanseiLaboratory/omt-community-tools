# Fuzzing OMT Multiviewer

The layout, geometry and configuration logic live in `multiviewer-core` without
egui, wgpu or a window. Fuzz targets therefore build and run without a GPU or an
OMT sender.

## Targets

- `config`: parses arbitrary bytes as `multiviewer.json`, validates accepted
  layouts, round-trips the JSON and checks geometry, areas and picture fitting
  on several canvas sizes.
- `layout_ops`: turns arbitrary bytes into a sequence of split, merge, swap,
  ratio, source update, template, undo and redo operations. It checks that the
  tree remains valid, panes tile the canvas without overlap, divider ratios stay
  in range, and divider edits respect the minimum pane size.

The deterministic property tests cover the same invariants in more depth and
run as part of the normal test suite:

```sh
cargo test -p multiviewer-core -p omt-multiviewer -p omt-media
```

## Run locally

Install `cargo-fuzz` and use nightly:

```sh
cargo install cargo-fuzz --locked
cargo +nightly fuzz run config -- -runs=10000 -max_len=8192
cargo +nightly fuzz run layout_ops -- -runs=2000 -max_len=8192
```

On Windows, AddressSanitizer needs the MSVC ASAN runtime DLL on `PATH`. It is
installed with Visual Studio, for example:

```powershell
$env:PATH = 'C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64;' + $env:PATH
cargo +nightly fuzz run config -- -runs=10000 -max_len=8192
```

Crash inputs are written to `fuzz/artifacts/<target>/`. Add minimized inputs to
the target's corpus or turn them into a regression test before fixing the bug.
