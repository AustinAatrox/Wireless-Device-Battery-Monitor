//! CHERRY MX 3.0S Wireless on its 2.4 GHz dongle (046A:00EA) or cable (00E3). The CHERRY XTRFY mouse
//! receiver 0330 is in compx.rs.
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/cherry.cpp, checked there over the
//! dongle; framing from BatteryWatch, MIT). FF1C:0092, 64 bytes, report 04, one status query:
//!
//!   request  04 SL SH 1A 03 00 00 55 ...         S = sum of bytes 3.. (LE)
//!   reply    04 .. .. 1A .. .. .. .. LL PW       LL = level %, PW non-zero on USB power
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x046A;
/// Cable first: both connections are one keyboard.
const PIDS: [(u16, &str); 2] = [(0x00E3, "USB cable"), (0x00EA, "2.4 GHz receiver")];

pub fn request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[0] = 0x04;
    r[3..8].copy_from_slice(&[0x1A, 0x03, 0x00, 0x00, 0x55]);
    let sum: u16 = r[3..].iter().map(|&b| u16::from(b)).sum();
    r[1..3].copy_from_slice(&sum.to_le_bytes());
    r
}

/// Some(Some((level, powered))), Some(None) for a reply without a usable level.
pub fn parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 10 || r[0] != 0x04 || r[3] != 0x1A || r == &request()[..] {
        return None;
    }
    Some((r[8] <= 100).then(|| (i32::from(r[8]), r[9] != 0)))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, via) in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == "cherry:mx30s") {
            ctx.claim(VID, pid);
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF1C && c.usage() == 0x0092 && c.in_len() == 64 && c.out_len() == 64);
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            d.ask(&request(), 400, parse).or_else(|| d.ask(&request(), 400, parse))
        });
        let Some(reading) = found else { continue };
        let base = DeviceStatus {
            key: "cherry:mx30s".into(),
            name: "CHERRY MX 3.0S Wireless".into(),
            kind: DeviceKind::Keyboard,
            via: via.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match reading {
            Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
            None => DeviceStatus { asleep: true, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let q = request();
        assert_eq!(q[..8], [0x04, 0x72, 0x00, 0x1A, 0x03, 0x00, 0x00, 0x55]);
        let mut r = q;
        r[8] = 73;
        r[9] = 1;
        assert_eq!(parse(&r), Some(Some((73, true))));
        r[8] = 200;
        assert_eq!(parse(&r), Some(None));
        assert_eq!(parse(&q), None); // the request read back
    }
}
