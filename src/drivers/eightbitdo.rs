//! 8BitDo Ultimate 2 Wireless on its 2.4 GHz dongle in X-input mode (2DC8:310B). Windows shows an
//! Xbox pad without a level; the dongle's vendor collection is asked instead.
//!
//! The query and the byte positions are from 8bitdo-ultimate2-linux (github.com/MiguelSanzBr, MIT,
//! after 8BitDo's own app), as used by HaloBattery (MIT, providers/eightbitdo_ultimate2.py);
//! implemented here from those facts. Only the FF7A:0001 collection (64-byte reports) is opened,
//! never the XInput one:
//!
//!   request  81 04 21 01 00 00 06 00 ...
//!   reply    02 04 04 00 21 01 ... [18] = level %
//!
//! The answer has no charging flag. Only this query is written. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{Deadline, hex4};

const VID: u16 = 0x2DC8;
const PID: u16 = 0x310B;
const LEN: usize = 64;
const REPLY_MS: u64 = 300;
const REQUEST: [u8; 7] = [0x81, 0x04, 0x21, 0x01, 0x00, 0x00, 0x06];
const ANSWER: [u8; 6] = [0x02, 0x04, 0x04, 0x00, 0x21, 0x01];

/// The level in a reply (report id included).
pub fn parse(r: &[u8]) -> Option<i32> {
    (r.len() > 18 && r[..6] == ANSWER && (1..=100).contains(&r[18])).then(|| r[18] as i32)
}

/// Pads whose D-input / Bluetooth gamepad report carries the level: Ultimate 2 (6012), Ultimate
/// 3-mode (202F / 202E) and Ultimate 2C (301B / 301A / 310A, #686, #745). Layout from SDL
/// (src/joystick/hidapi/SDL_hidapi_8bitdo.c), as read by the original C++ BatteryHub. Only listened
/// to; in X-input mode the pad sends no such report.
const DINPUT: [(u16, &str); 6] = [
    (0x6012, "8BitDo Ultimate 2"),
    (0x202F, "8BitDo Ultimate 3-mode"),
    (0x202E, "8BitDo Ultimate 3-mode"),
    (0x301B, "8BitDo Ultimate 2C Wireless"),
    (0x301A, "8BitDo Ultimate 2C Wireless"),
    (0x310A, "8BitDo Ultimate 2C Wireless"),
];
const DINPUT_MS: u64 = 600;

/// `(level, charging)` from input report 01 / 04: byte 14, bits 0-6 level, bit 7 charging.
pub fn parse_dinput(r: &[u8], pid: u16) -> Option<(i32, bool)> {
    // The Ultimate 2's older firmware sends a short report without a level.
    let min = if pid == 0x6012 { 34 } else { 15 };
    if r.len() < min || !matches!(r[0], 0x01 | 0x04) || !(1..=100).contains(&(r[14] & 0x7F)) {
        return None;
    }
    let level = i32::from(r[14] & 0x7F);
    Some((level, r[14] & 0x80 != 0 && level < 100))
}

fn poll_dinput(ctx: &mut PollContext) {
    for (pid, name) in DINPUT {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0x01 && matches!(c.usage(), 0x04 | 0x05) && c.in_len() >= 15);
        let reading = colls.iter().find_map(|c| {
            let d = HidDev::open_read_only(c)?;
            let end = Deadline::in_ms(DINPUT_MS);
            while !end.passed() {
                if let Some(v) = parse_dinput(&d.read(end.left_ms())?, pid) {
                    return Some(v);
                }
            }
            None
        });
        let Some((percent, charging)) = reading else { continue };
        let s = DeviceStatus {
            key: format!("8bitdo:{}", hex4(pid).to_lowercase()),
            name: name.into(),
            kind: DeviceKind::Gamepad,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 180,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

pub fn poll(ctx: &mut PollContext) {
    poll_dinput(ctx);
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF7A && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    let Some(d) = colls.first().and_then(HidDev::open) else { return };
    let base = DeviceStatus {
        key: "8bitdo:310b".into(),
        name: "8BitDo Ultimate 2".into(),
        kind: DeviceKind::Gamepad,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        ..Default::default()
    };
    let s = match d.ask(&REQUEST, REPLY_MS, parse) {
        Some(percent) => DeviceStatus { percent, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dinput_reports() {
        let mut r = [0u8; 34];
        r[0] = 0x04;
        r[14] = 0x80 | 55;
        assert_eq!(parse_dinput(&r, 0x6012), Some((55, true)));
        assert_eq!(parse_dinput(&r[..15], 0x310A), Some((55, true)));
        assert_eq!(parse_dinput(&r[..15], 0x6012), None); // old firmware
        assert_eq!(parse_dinput(&r[..14], 0x310A), None); // the XInput shim's report
        r[14] = 0;
        assert_eq!(parse_dinput(&r, 0x310A), None);
        r[14] = 50;
        r[0] = 0x03;
        assert_eq!(parse_dinput(&r, 0x310A), None);
    }

    #[test]
    fn replies() {
        let mut r = [0u8; LEN];
        r[..6].copy_from_slice(&ANSWER);
        assert_eq!(parse(&r), None); // 0 is no reading
        r[18] = 64;
        assert_eq!(parse(&r), Some(64));
        r[18] = 101;
        assert_eq!(parse(&r), None);
        r[18] = 64;
        r[4] = 0x00; // the device-info answer
        assert_eq!(parse(&r), None);
    }
}
