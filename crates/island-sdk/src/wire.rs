//! Version 1 of the local Windows Island activity format.
//!
//! `COPYDATASTRUCT.dwData` carries [`TAG`]. The first eleven bytes of the
//! payload encode version, kind, state, percentage (255 if absent), port
//! (u16, zero if absent), ID length (u8), title length (u16), and detail
//! length (u16). All u16 values are little-endian. Lengths count bytes.
//! ID, title and detail follow in that order as UTF-8 without terminators.
//! A host must verify tag, size and pointer before calling [`decode`].

use crate::{Activity, Error, Kind, State};

/// ASCII ISLD, identical on 32- and 64-bit Windows.
pub const TAG: usize = u32::from_le_bytes(*b"ISLD") as usize;
/// Hard upper bound to check before borrowing the incoming payload.
pub const MAX_BYTES: usize = 1280;
const VERSION: u8 = 1;
const HEADER: usize = 11;

/// Encode a validated record without truncating any field.
pub fn encode(a: &Activity) -> Result<Vec<u8>, Error> {
    a.validate()?;
    let n = HEADER + a.id.len() + a.title.len() + a.detail.len();
    if n > MAX_BYTES {
        return Err(Error::InvalidPacket);
    }
    let mut bytes = Vec::with_capacity(n);
    bytes.extend([
        VERSION,
        a.kind as u8,
        a.state as u8,
        a.progress.unwrap_or(255),
    ]);
    bytes.extend(a.port.unwrap_or_default().to_le_bytes());
    bytes.push(a.id.len() as u8);
    bytes.extend((a.title.len() as u16).to_le_bytes());
    bytes.extend((a.detail.len() as u16).to_le_bytes());
    bytes.extend(a.id.as_bytes());
    bytes.extend(a.title.as_bytes());
    bytes.extend(a.detail.as_bytes());
    Ok(bytes)
}

/// Parse exactly one record. Reject malformed or unsupported versions,
/// trailing data and out-of-range fields before queueing the activity.
pub fn decode(bytes: &[u8]) -> Result<Activity, Error> {
    if !(HEADER..=MAX_BYTES).contains(&bytes.len()) || bytes[0] != VERSION {
        return Err(Error::InvalidPacket);
    }
    let kind = match bytes[1] {
        1 => Kind::Build,
        2 => Kind::Test,
        3 => Kind::Ai,
        4 => Kind::Server,
        5 => Kind::Task,
        _ => return Err(Error::InvalidPacket),
    };
    let state = match bytes[2] {
        1 => State::Running,
        2 => State::Waiting,
        3 => State::Ready,
        4 => State::Succeeded,
        5 => State::Failed,
        6 => State::Cancelled,
        7 => State::Removed,
        _ => return Err(Error::InvalidPacket),
    };
    let port = u16::from_le_bytes([bytes[4], bytes[5]]);
    let id_end = HEADER + bytes[6] as usize;
    let title_end = id_end + u16::from_le_bytes([bytes[7], bytes[8]]) as usize;
    let end = title_end + u16::from_le_bytes([bytes[9], bytes[10]]) as usize;
    if bytes.len() != end {
        return Err(Error::InvalidPacket);
    }
    let text = |s: &[u8]| {
        std::str::from_utf8(s)
            .map(str::to_owned)
            .map_err(|_| Error::InvalidPacket)
    };
    let activity = Activity {
        id: text(&bytes[HEADER..id_end])?,
        title: text(&bytes[id_end..title_end])?,
        kind,
        state,
        detail: text(&bytes[title_end..end])?,
        progress: (bytes[3] != 255).then_some(bytes[3]),
        port: (port != 0).then_some(port),
    };
    activity.validate()?;
    Ok(activity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_v1_encoding() {
        let a = Activity::new("dev", "API", Kind::Server)
            .state(State::Ready)
            .port(8080)
            .detail("ok");
        assert_eq!(
            encode(&a).unwrap(),
            b"\x01\x04\x03\xff\x90\x1f\x03\x03\0\x02\0devAPIok"
        );
    }

    #[test]
    fn every_kind_and_state_round_trips() {
        for kind in [Kind::Build, Kind::Test, Kind::Ai, Kind::Server, Kind::Task] {
            for state in [
                State::Running,
                State::Waiting,
                State::Ready,
                State::Succeeded,
                State::Failed,
                State::Cancelled,
                State::Removed,
            ] {
                let a = Activity::new("web.release_2-a", "商店", kind)
                    .detail("Étape 🟢")
                    .state(state)
                    .progress(0);
                assert_eq!(decode(&encode(&a).unwrap()).unwrap(), a);
            }
        }
    }

    #[test]
    fn accepts_maximum_multibyte_labels() {
        let a = Activity::new("a".repeat(64), "🟢".repeat(96), Kind::Server)
            .detail("🚀".repeat(180))
            .port(65535)
            .progress(100);
        let packet = encode(&a).unwrap();
        assert!(packet.len() <= MAX_BYTES);
        assert_eq!(decode(&packet).unwrap(), a);
    }

    #[test]
    fn rejects_invalid_fields_on_publish_before_sending() {
        let task = || Activity::new("job", "Build", Kind::Build);
        for a in [
            Activity::new("", "Build", Kind::Build),
            Activity::new("a".repeat(65), "Build", Kind::Build),
            Activity::new("bad id", "Build", Kind::Build),
            Activity::new("ok", "  ", Kind::Build),
            Activity::new("ok", "A".repeat(97), Kind::Build),
            Activity::new("ok", "A\nB", Kind::Build),
            Activity::new("ok", "Web", Kind::Server).port(0),
            task().detail("a".repeat(181)),
            task().detail("note\0"),
            task().progress(101),
            task().port(80),
        ] {
            assert!(matches!(encode(&a), Err(Error::InvalidInput(_))));
        }
    }

    #[test]
    fn rejects_corruption_and_unsupported_packets() {
        let good = encode(&Activity::new("app", "Tests", Kind::Test).detail("waiting")).unwrap();
        for len in 0..good.len() {
            assert!(decode(&good[..len]).is_err());
        }
        for (idx, value) in [
            (0, 2),
            (1, 255),
            (2, 0),
            (3, 101),
            (4, 1),
            (6, 255),
            (7, 255),
            (9, 255),
            (HEADER, b' '),
            (HEADER + 3, 255),
            (good.len() - 1, b'\r'),
        ] {
            let mut packet = good.clone();
            packet[idx] = value;
            assert!(decode(&packet).is_err());
        }
        let mut extra = good;
        extra.push(0);
        assert!(decode(&extra).is_err());
        assert!(decode(&[1; MAX_BYTES + 1]).is_err());
    }
}
