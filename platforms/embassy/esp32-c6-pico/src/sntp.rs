//! Minimal SNTPv4 bootstrap for a device without a battery-backed clock.
//! Request correlation filters stray packets. The time source is unauthenticated.

const UNIX_OFFSET: u64 = 2_208_988_800;
const FIRST_YEAR: u64 = 1_735_689_600; // 2025-01-01
const END: u64 = 4_102_444_800; // 2100-01-01

pub fn request(nonce: [u8; 8]) -> [u8; 48] {
    let mut packet = [0; 48];
    packet[0] = 0x23; // version 4, client
    packet[40..48].copy_from_slice(&nonce);
    packet
}

/// Return the server's transmit time in Unix milliseconds. The caller checks
/// the source endpoint and bounds the round trip.
pub fn reply(packet: &[u8], nonce: [u8; 8]) -> Option<u64> {
    if packet.len() != 48
        || packet[0] >> 6 == 3 // unsynchronised
        || (packet[0] & 0x3f) != 0x24 // version 4, server
        || !(1..=15).contains(&packet[1]) // includes kiss-of-death
        || packet[24..32] != nonce
        || packet[32..40] == [0; 8]
        || packet[40..48] == [0; 8]
    {
        return None;
    }
    let seconds = u32::from_be_bytes(packet[40..44].try_into().ok()?) as u64;
    let fraction = u32::from_be_bytes(packet[44..48].try_into().ok()?) as u64;
    // Unfold the 32-bit NTP seconds field across the February 2036 rollover.
    let era = if seconds < UNIX_OFFSET + FIRST_YEAR {
        1 << 32
    } else {
        0
    };
    let unix = seconds + era - UNIX_OFFSET;
    (FIRST_YEAR..END)
        .contains(&unix)
        .then_some(unix * 1000 + ((fraction * 1000) >> 32))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: [u8; 8] = *b"12345678";

    fn response(unix: u64) -> [u8; 48] {
        let mut bytes = [0; 48];
        bytes[0] = 0x24;
        bytes[1] = 2;
        bytes[24..32].copy_from_slice(&TOKEN);
        bytes[32] = 1;
        bytes[40..44].copy_from_slice(&((unix + UNIX_OFFSET) as u32).to_be_bytes());
        bytes[44] = 128;
        bytes
    }

    #[test]
    fn client_and_era_rollover() {
        let req = request(TOKEN);
        assert_eq!(req[0], 0x23);
        assert_eq!(req[40..], TOKEN);
        for unix in [FIRST_YEAR, 2_085_978_495, 2_085_978_496, END - 1] {
            assert_eq!(reply(&response(unix), TOKEN), Some(unix * 1000 + 500));
        }
        for unix in [FIRST_YEAR - 1, END] {
            assert_eq!(reply(&response(unix), TOKEN), None);
        }
    }

    #[test]
    fn reject_invalid_or_unrelated_time() {
        let valid = response(FIRST_YEAR);
        assert_eq!(reply(&valid[..47], TOKEN), None);
        assert_eq!(reply(&valid, [1; 8]), None);
        for (index, bad) in [(0, 0xe4), (0, 0x23), (0, 0x1c), (1, 0), (1, 16), (32, 0)] {
            let mut packet = valid;
            packet[index] = bad;
            assert_eq!(reply(&packet, TOKEN), None);
        }
        let mut packet = valid;
        packet[40..].fill(0);
        assert_eq!(reply(&packet, TOKEN), None);
    }
}
