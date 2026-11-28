# Keeping this fork in sync with upstream

This fork carries one feature branch on top of [ferloom/Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor):

| Branch     | Role                                                        |
|------------|-------------------------------------------------------------|
| `main`     | Mirror of `upstream/main`. No own commits, always fast-forwardable. |
| `razer-dpi`| The Razer DPI feature (see `RAZER-DPI.md`), rebased onto `main`.    |

Keeping `main` a pure mirror is what makes `Sync fork` on the GitHub web UI work,
and it keeps rebases of `razer-dpi` short.

## One-time setup

```sh
git remote add upstream https://github.com/ferloom/Wireless-Device-Battery-Monitor.git
git config core.autocrlf false        # the tree is LF; keeps diffs minimal
```

## Sync recipe

```sh
# 1. Update the mirror
git fetch upstream --tags
git switch main
git merge --ff-only upstream/main
git push origin main

# 2. Move the feature on top of it
git switch razer-dpi
git rebase main
#    resolve conflicts (see below), then:
cargo build --release --bin batteryhub-taskbar
cargo test --release

# 3. Publish the rebased branch
git push --force-with-lease origin razer-dpi
```

`--force-with-lease` (never a bare `--force`) makes the push fail if someone else
pushed to the branch in the meantime. Never force-push `main`.

If a rebase goes wrong: `git rebase --abort`, or `git reflog` to find the
pre-rebase commit.

## Where conflicts usually land

* `src/bin/taskbar.rs` - the biggest surface. The DPI work touches `card_signature`,
  `card_content`, `render_card` (the chip row is inserted after the "Dock battery"
  line and before the chart), `card_mouse` hit testing, the `App` fields, `card_proc`
  / `main_proc`, the message loop's `pre_translate`, plus the new methods
  `set_card_dpi_hover`, `card_dpi_slot`, `card_click`, `card_right_click`,
  `on_dpi_done` and `show_dpi_menu()`. If upstream restructures the card, move the
  chip block as a unit and keep the `dpi_hits` / `render_dpi_hits` pairs together.
* `lang/*.txt` - all of them end with the six DPI keys. Upstream appends lines
  at the end of these files, so nearly every rebase conflicts there. Resolution is
  mechanical: keep upstream's lines, re-append the six keys. Upstream also adds
  whole new languages (v1.9 brought `ro.txt`), so a rebase must append the keys to
  those as well. `cargo test` checks that `en.txt` has exactly the keys the code
  uses and that every other language has the same set, so a mistake fails the
  build.
* `src/bin/taskbar.rs` message constants - upstream keeps taking `WM_APP + n`
  slots. v1.9.2 added `WM_SAME_NAME_PROMPT = WM_APP + 10`, which was the DPI
  message's slot, so `WM_DPI_DONE` moved to `WM_APP + 11`. A duplicate slot compiles
  to an `unreachable pattern` warning and the handler silently never runs; check
  that warning after every rebase.
* `src/device.rs` - `DeviceStatus::dpi` field plus its `Default`.
* `src/cardfx.rs` - `DpiHit` and `CardContent::dpi_hits`.
* `src/lib.rs` - the `pub mod dpi_inline;` / `dpi_edit;` declarations.
* `src/dpi_inline.rs`, `src/dpi_edit.rs`, `src/drivers/razer.rs` - self-contained;
  they only conflict if upstream rewrites those files (`razer.rs` is the likely one
  if the Razer driver grows).

## Build notes

* Rust 1.99+, edition 2024. MSVC and a GNU toolchain both link it.
* With a MinGW toolchain the linker prints
  `warning: linker stderr: ... .rsrc merge failure: multiple non-default manifests`.
  It is harmless (the Windows dependencies each carry a manifest); the binary
  works. The same warning appears on upstream code without any local change.
* `cargo test` covers the DPI parser, the card layout helpers and the language
  files. It needs no mouse attached.

## Installing a build

The taskbar app is a single self-contained exe. To try a build:

```sh
cargo build --release --bin batteryhub-taskbar
copy target\release\batteryhub-taskbar.exe "%LOCALAPPDATA%\Programs\BatteryHub\Taskbar\"
```

Stop the running `batteryhub-taskbar.exe` first. Keep the old exe as a backup
next to it - `BatteryHub-Setup.exe` in that folder still holds an older copy and
would overwrite the feature.

## License

Upstream is GPL-3.0-or-later. This fork keeps the same license and the original
notices; modifications are recorded in this branch's commits. If you distribute
a build, ship the corresponding source (this repository) as well.
