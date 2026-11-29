//! Headsets on Airoha dongles with the generic battery query: the ENDORFY Viro Wireless (3738:0072)
//! and the AKG N9 Hybrid (0ECB:20D9, checked on one for the original C++ BatteryHub against AKG's
//! app, src/drivers/akg.cpp).
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/endorfy.cpp): the dongle has the
//! stock Airoha layout (FF13:0001, 62-byte reports), asked with Airoha's generic RACE "get battery"
//! query as documented by HaloBattery (MIT, github.com/HeyOkay/HaloBattery, providers/skullcandy.py
//! and audeze.py):
//!
//!   request  output report 06:  06 07 80 05 5A 03 00 D6 0C 00
//!   reply    input report 07, read with GetInputReport: RACE frames `05 TT <len LE> D6 0C ..`; the
//!            battery is the 5D frame with payload `00 <role> <percent>`
//!
//! There is no charging flag. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::sleep_ms;

/// (vid, pid, key, name)
const MODELS: [(u16, u16, &str, &str); 2] =
    [(0x3738, 0x0072, "endorfy:viro", "ENDORFY Viro Wireless"), (0x0ECB, 0x20D9, "akg:20d9", "AKG N9 Hybrid")];
const LEN: u16 = 62;
const IN_REPORT: u8 = 0x07;
const REQUEST: [u8; 10] = [0x06, 0x07, 0x80, 0x05, 0x5A, 0x03, 0x00, 0xD6, 0x0C, 0x00];
const READS: usize = 12;
const READ_GAP_MS: u64 = 60;

/// The percent in an input report 07, if it holds the battery indication.
pub fn parse(r: &[u8]) -> Option<i32> {
    if r.len() < 9 || r[0] != IN_REPORT {
        return None;
    }
    // Byte 1 counts the valid bytes from byte 3 on; what follows is left over from earlier answers.
    let r = &r[..r.len().min(3 + r[1] as usize)];
    let mut i = 3;
    while i + 6 <= r.len() {
        if r[i] != 0x05 {
            i += 1;
            continue;
        }
        let len = u16::from_le_bytes([r[i + 2], r[i + 3]]) as usize;
        if len < 2 || i + 4 + len > r.len() {
            return None;
        }
        if r[i + 1] == 0x5D && r[i + 4..i + 6] == [0xD6, 0x0C] && len >= 5 && r[i + 6] == 0 && r[i + 8] <= 100 {
            return Some(i32::from(r[i + 8]));
        }
        i += 4 + len;
    }
    None
}

fn read(c: &HidColl) -> Option<i32> {
    let d = HidDev::open(c)?;
    // Report 07 still holds the previous answer, so an unchanged read only counts as the last one.
    let before = d.get_input_report(IN_REPORT);
    if !d.write(&REQUEST) {
        return None;
    }
    for attempt in 0..READS {
        sleep_ms(READ_GAP_MS);
        let Some(r) = d.get_input_report(IN_REPORT) else { continue };
        if before.as_ref() == Some(&r) && attempt + 1 < READS {
            continue;
        }
        if let Some(level) = parse(&r) {
            return Some(level);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, key, name) in MODELS {
        poll_model(ctx, vid, pid, key, name);
    }
}

fn poll_model(ctx: &mut PollContext, vid: u16, pid: u16, key: &str, name: &str) {
    if ctx.is_claimed(vid, pid) {
        return;
    }
    let colls = ctx.find(vid, pid, |c| c.page() == 0xFF13 && c.usage() == 0x0001 && c.in_len() == LEN && c.out_len() == LEN);
    if colls.is_empty() {
        return;
    }
    let Some(percent) = colls.iter().find_map(read) else {
        ctx.claim(vid, pid); // no other driver writes to this dongle
        return;
    };
    let s = DeviceStatus {
        key: key.into(),
        name: name.into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((vid, pid)),
        grace_sec: 180,
        percent,
        ..Default::default()
    };
    ctx.add(s, vid, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_frames() {
        // An acknowledgement (5B) followed by the indication (5D) in one report.
        let r = [
            0x07, 0x14, 0x80, 0x05, 0x5B, 0x03, 0x00, 0xD6, 0x0C, 0x00, 0x05, 0x5D, 0x05, 0x00, 0xD6, 0x0C, 0x00, 0x00, 77,
        ];
        assert_eq!(parse(&r), Some(77));
        assert_eq!(parse(&r[..10]), None); // the acknowledgement alone
        let mut bad = r;
        bad[18] = 101;
        assert_eq!(parse(&bad), None);
    }
}
