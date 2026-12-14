//! Experimental SE050 Ed25519 adapter for a provisioned signing object.
//! Implements the raw APDU profile of NXP AN12413 rev. 2.12, sections
//! 4.10.1.2 and 7.1. Do not apply byte reversal twice via middleware.
use crate::{Ed25519Signer, Error};
use vertices_core::batch::MAX_HEADER_BYTES;

/// The platform owns applet selection, authentication, secure messaging
/// and T=1 transport. Return the complete unwrapped R-APDU including SW.
pub trait Applet {
    fn exchange(&self, command: &[u8], response: &mut [u8]) -> Result<usize, Error>;
}

pub struct Se050Signer<'a, A> {
    applet: &'a A,
    object: u32,
    public: [u8; 32],
}

impl<'a, A: Applet> Se050Signer<'a, A> {
    /// Supply the independently pinned RFC 8032 public key. This constructor
    /// does not provision the object or prove which key is installed. Always
    /// verify both signatures against the pin before accepting the evidence.
    pub fn new(applet: &'a A, object: u32, public: [u8; 32]) -> Self {
        Self {
            applet,
            object,
            public,
        }
    }
}

impl<A: Applet> Ed25519Signer for Se050Signer<'_, A> {
    fn public_key(&self) -> [u8; 32] {
        self.public
    }

    fn sign(&self, message: &[u8]) -> Result<[u8; 64], Error> {
        const _: () = assert!(12 + MAX_HEADER_BYTES <= 255);
        if message.is_empty() || message.len() > MAX_HEADER_BYTES {
            return Err(Error::SigningFailed);
        }
        let mut cmd = [0; 18 + MAX_HEADER_BYTES];
        cmd[..7].copy_from_slice(&[0x80, 0x03, 0x0c, 0x09, 0, 0x41, 4]);
        cmd[7..11].copy_from_slice(&self.object.to_be_bytes());
        cmd[11..15].copy_from_slice(&[0x42, 1, 0xa3, 0x43]); // SIG_ED25519PURE
        let mut pos = 15;
        if message.len() >= 128 {
            cmd[pos] = 0x81;
            pos += 1;
        }
        cmd[pos] = message.len() as u8;
        pos += 1;
        let end = pos + message.len();
        cmd[pos..end].copy_from_slice(message);
        cmd[4] = (end - 5) as u8;
        let mut response = [0; 68];
        let n = self.applet.exchange(&cmd[..=end], &mut response)?; // Le = 0
        if n != response.len() || response[..2] != [0x41, 64] || response[66..] != [0x90, 0] {
            return Err(Error::SigningFailed);
        }
        let mut signature = [0; 64];
        signature.copy_from_slice(&response[2..66]);
        signature[..32].reverse();
        signature[32..].reverse();
        Ok(signature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(usize, u8, u8);
    impl Applet for Fixture {
        fn exchange(&self, cmd: &[u8], response: &mut [u8]) -> Result<usize, Error> {
            assert_eq!(cmd[4] as usize, cmd.len() - 6);
            assert_eq!(&cmd[..4], &[0x80, 3, 12, 9]);
            assert_eq!(&cmd[5..15], &[0x41, 4, 1, 2, 3, 4, 0x42, 1, 0xa3, 0x43]);
            let (len, data) = if cmd[15] == 0x81 {
                (cmd[16], 17)
            } else {
                (cmd[15], 16)
            };
            assert_eq!(data + usize::from(len) + 1, cmd.len());
            assert!(cmd[data..cmd.len() - 1].iter().all(|b| *b == 0xcc));
            assert_eq!(cmd.last(), Some(&0));
            response[..2].copy_from_slice(&[self.1, 64]);
            for i in 0..64 {
                response[i + 2] = i as u8;
            }
            response[66] = self.2;
            Ok(self.0)
        }
    }

    #[test]
    fn signs_plain_header_and_reverses_each_component() {
        let session = Fixture(68, 0x41, 0x90);
        let signer = Se050Signer::new(&session, 0x01020304, [7; 32]);
        for n in [1, 127, 128, MAX_HEADER_BYTES] {
            let sig = signer.sign(&[0xcc; MAX_HEADER_BYTES][..n]).unwrap();
            assert_eq!([sig[0], sig[31], sig[32], sig[63]], [31, 0, 63, 32]);
        }
        assert!(signer.sign(&[]).is_err());
        assert!(signer.sign(&[0; MAX_HEADER_BYTES + 1]).is_err());
    }

    #[test]
    fn rejects_bad_status_tag_or_length() {
        for session in [
            Fixture(67, 0x41, 0x90),
            Fixture(68, 0x42, 0x90),
            Fixture(68, 0x41, 0x69),
        ] {
            let signer = Se050Signer::new(&session, 0x01020304, [7; 32]);
            assert!(signer.sign(&[0xcc; 140]).is_err());
        }
    }
}
