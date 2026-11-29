//! Turtle Beach Stealth 700 Gen 3 headsets (VID 10F5): the transmitters 2251 and 2262, or the headset
//! on its cable 2253. As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/turtlebeach.cpp,
//! from HaloBattery, MIT, after halobattery-stealth700; 2251 and 2253 tested there). Airoha RACE on
//! FF13:0001: output report `06 <len16 LE> <bytes>`, input report 07 `07 <len> 00 <payload>` read with
//! GetInputReport:
//!
//!   05 5A 02 00 42 99                                        enable the chip's CoAP client
//!   05 5A 0A 00 02 99 40 01 00 01 B3 47 53 49                CoAP GET /GSI
//!
//! The answer is JSON split over reports; key "240" is the level. Nothing is changed. No charging.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::sleep_ms;

const VID: u16 = 0x10F5;
/// (pid, cable); transmitters first.
const MODELS: [(u16, bool); 3] = [(0x2251, false), (0x2262, false), (0x2253, true)];
const ENABLE: [u8; 6] = [0x05, 0x5A, 0x02, 0x00, 0x42, 0x99];
const GET_GSI: [u8; 14] = [0x05, 0x5A, 0x0A, 0x00, 0x02, 0x99, 0x40, 0x01, 0x00, 0x01, 0xB3, b'G', b'S', b'I'];
const READS: usize = 30;

/// The newest "240" value of a GSI document in the collected payload.
pub fn level(payload: &str) -> Option<i32> {
    if !payload.contains("\"GSI\"") {
        return None;
    }
    payload
        .split("\"240\":\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"').and_then(|(v, _)| v.parse::<i32>().ok()).filter(|v| (0..=100).contains(v)))
        .last()
}

fn send(d: &HidDev, race: &[u8]) -> bool {
    let mut r = [0u8; 62];
    r[0] = 0x06;
    r[1] = race.len() as u8;
    r[3..3 + race.len()].copy_from_slice(race);
    d.write(&r)
}

fn drain(d: &HidDev) {
    for _ in 0..5 {
        let _ = d.get_input_report(0x07);
    }
}

fn read(c: &HidColl) -> Option<i32> {
    let d = HidDev::open(c)?;
    drain(&d);
    if !send(&d, &ENABLE) {
        return None;
    }
    sleep_ms(300); // the chip needs a moment
    drain(&d);
    if !send(&d, &GET_GSI) {
        return None;
    }
    let mut payload = Vec::new();
    for _ in 0..READS {
        sleep_ms(30);
        let Some(r) = d.get_input_report(0x07) else { continue };
        if r.len() < 3 || r[0] != 0x07 {
            continue;
        }
        payload.extend_from_slice(&r[3..3 + (r[1] as usize).min(r.len() - 3)]);
        if let Some(found) = level(&String::from_utf8_lossy(&payload)) {
            return Some(found);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    let mut first = None;
    let mut found = None;
    for (pid, cable) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF13 && c.usage() == 0x0001 && c.in_len() > 0 && c.out_len() > 0);
        let Some(c) = colls.into_iter().next() else { continue };
        let level = read(&c);
        first.get_or_insert((pid, cable, c.clone()));
        if let Some(level) = level {
            found = Some(((pid, cable, c), level));
            break;
        }
    }
    let Some(first) = first else { return };
    let ((pid, cable, c), percent) = match found {
        Some((model, level)) => (model, Some(level)),
        None => (first, None),
    };
    let product = hid::product_string(&c);
    let name = match product.trim() {
        "" => "Turtle Beach Stealth 700 Gen 3".to_string(),
        p if p.to_lowercase().starts_with("turtle beach") => p.to_string(),
        p => format!("Turtle Beach {p}"),
    };
    let base = DeviceStatus {
        key: "turtlebeach:stealth700".into(),
        name,
        kind: DeviceKind::Headset,
        via: if cable { "USB cable" } else { "2.4 GHz dongle" }.into(),
        hw: Some((VID, pid)),
        grace_sec: 300,
        ..Default::default()
    };
    let s = match percent {
        Some(percent) => DeviceStatus { percent, ..base },
        None => DeviceStatus { asleep: true, ..base },
    };
    ctx.add(s, VID, pid);
    for (other, _) in MODELS {
        ctx.claim(VID, other);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gsi_document() {
        assert_eq!(level(r#"..{"OR":"GSI","KVP":{"239":"1","240":"72","250":"0"}}"#), Some(72));
        assert_eq!(level(r#"{"OR":"GSI","KVP":{"240":"7"#), None); // not complete yet
        assert_eq!(level(r#"{"KVP":{"240":"72"}}"#), None); // another document
        assert_eq!(level(r#"{"OR":"GSI","KVP":{"240":"172"}}"#), None);
    }
}
