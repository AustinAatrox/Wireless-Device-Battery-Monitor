# Razer DPI support (branch `razer-dpi`)

The hover card of BatteryHub already shows a wireless mouse's level, connection and
charge state. This branch adds the same card's view of the mouse's **on-board DPI
stages** for Razer mice: it shows the five (or fewer) stages, highlights the one in
use, switches stages with a click, and lets a stage's DPI be changed in place.

Written against upstream **v1.9.2**. It was first ported from v1.7.6 to v1.8 and
then rebased onto v1.9.2; `SYNC.md` lists what each rebase had to resolve.

## What you see

The card grows one row, directly under the charge line:

```
Razer Viper Ultimate
2.4 GHz receiver · 63%, on battery
DPI   [ 400 ] [ 800 ] [1200] [2400] [3200]
      (left, 37%, 1h 12m, chart ...)
```

* One chip per stage the mouse reports, the chip text is the DPI value itself.
* The stage in use is filled with the accent colour; the others use the card's
  track colour and highlight on hover. The pointer becomes a hand over a chip,
  and hovering a chip does not steal the hour highlight from the chart.
* **Left click** on another stage switches the mouse to it. Clicking the stage
  already in use does nothing (no pointless HID write).
* **Right click** on a chip opens a one-item menu (`Modify DPI`). Choosing it
  replaces the chip with a small input box in exactly the chip's place, preselected
  with the current value. `Enter` saves, `Esc` or losing focus cancels. The value
  is restricted to `ES_NUMBER`, five characters, validated to 100-20000, and sent
  to the mouse on a worker thread; the card stays open and does not fade while the
  menu or the editor is up.
* Editing the stage in use takes effect immediately (the write keeps that stage
  active); editing another stage stores the value without switching.

The row appears only when the mouse is connected, awake and reports a stage table.
Keyboards, headsets and sleeping mice simply do not get the row, so nothing changes
for the other 150+ supported devices.

## Implementation map

| File | Change |
|------|--------|
| `src/drivers/razer.rs` | DPI protocol: `dpi_read` (class `04`, id `86`), `dpi_write` (class `04`, id `06`, storage slot 1), `open_dpi` (finds the 91-byte feature collection and the working transaction id), public `read_dpi` / `set_dpi_stage` / `set_dpi_value`, `pub static BUSY`; `poll` fills `DeviceStatus::dpi`. |
| `src/device.rs` | `DpiState { active, stages: Vec<(token, dpi)> }` with `value()`, and `DeviceStatus::dpi: Option<DpiState>`. |
| `src/cardfx.rs` | `DpiHit` (chip rectangle + stage index) and `CardContent::dpi_hits`, so the card and the hit test share one geometry. |
| `src/bin/taskbar.rs` | The chip row in `render_card`, `dpi`/`card_dpi_hover` in the card signature, hover and hit-test plumbing (`set_card_dpi_hover`, `card_dpi_cursor`, `card_dpi_slot`), `card_click`, `card_right_click`, `show_dpi_menu()`, `on_dpi_done` + `WM_DPI_DONE`, the "do not fade while a menu or editor is open" guards, `ID_DPI_EDIT`, and `pre_translate` for the editor. |
| `src/dpi_inline.rs` (new) | The in-place editor: a borderless, topmost `WS_EX_TOOLWINDOW` window with a rounded region placed over the chip, inside the taskbar process. |
| `src/dpi_edit.rs` (new) | An earlier standalone dialog, kept compiled but no longer opened. |
| `src/lib.rs`, `examples/bench_card.rs` | Module wiring and the card benchmark's `CardContent` literal. |
| `lang/*.txt` (21 files) | Six keys: `DPI`, `DPI of stage {stage}`, `100-20000, stored on the mouse`, `Enter a DPI from 100 to 20000`, `The mouse is busy, try again`, `Modify DPI`. |

## Protocol notes (measured on a Viper Ultimate, `1532:007B`)

Feature reports are 91 bytes: `[0]` report id, then a 90-byte body with
`[1]` transaction id, `[2..3]` remaining packets, `[4]` protocol type,
`[5]` data size, `[6]` command class, `[7]` command id, `[8..87]` arguments,
`[88]` CRC (xor of body bytes 2..87), `[89]` reserved.

| What | Class / id | Notes |
|------|-----------|-------|
| Read stage table | `04` / `86`, `args[0] = 0` (storage) | Reply: `args[1]` = active stage token, `args[2]` = stage count (1-5), then 7 bytes per stage: token, X (2, big-endian), Y (2, big-endian), 2 reserved. |
| Write whole stage table | `04` / `06`, `args[0] = 1` (storage) | Same layout. Writing it with a different `args[1]` token switches stage; writing a new value for the active token applies it at once. |
| Live-only write | `04` / `05` | Not used: it changes the live DPI without touching the saved table, which would leave the chips lying about the mouse's memory. |
| Asleep | any command | Status byte `0x04` in the reply; the driver marks the device disconnected, so the row disappears. |

Values are read and written as X, with Y written to the same value (every Razer
mouse seen so far keeps X = Y). Reads and writes are serialised through
`razer::BUSY`, and the transaction id is discovered by trying
`0x1F, 0x3F, 0xFF, 0x08, 0x9F`, the same list the battery command uses.

The DPI table is read on every battery poll of a Razer device (one extra HID
transaction per poll), so a change made in Synapse - or on the mouse itself - shows
up in the card without any extra trigger.

## Limits

* Razer only (`VID 1532`). Logitech, Corsair and the other drivers have their own
  DPI protocols and are untouched.
* Only the first 1-5 stages are shown, which is all the protocol reports.
* The mouse must be awake and connected; on a sleeping mouse the row is hidden
  rather than showing stale numbers.
* On-board memory is the only store: a stage edit goes to the mouse, not to
  BatteryHub's own settings file.

## Verification

* `cargo build --release --bin batteryhub-taskbar` clean (apart from the harmless
  GNU-toolchain manifest warning described in `SYNC.md`).
* `cargo test --release`: 410 + 22 tests pass on v1.9.2 (339 + 3 on v1.8), including
  the DPI parser and the language files.
* The switch / edit round trip (read table, write with the same active token,
  read back) was verified on a Viper Ultimate at the 1.7.6 baseline. Rebased onto
  v1.8 the card layout was checked on screen, and the DPI row's spacing was tuned
  there; the v1.9.2 layout has not been checked visually yet.
