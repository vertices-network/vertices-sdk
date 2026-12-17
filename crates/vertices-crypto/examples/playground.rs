//! Browser-only demonstrations. The test seed and metadata match vertices-sim.
//! The caller copies input bytes into the fixed input buffer, then reads the
//! result as consecutive little-endian u16 length-prefixed byte strings.
use std::cell::RefCell;
use vertices_core::{
    MAX_ENVELOPE_BYTES, MAX_SIGNING_BYTES, ObservationBuilder, PayloadCodec,
    batch::{Leaf, MAX_LEAF_BYTES},
    merkle::{Accumulator, Hash, MAX_LEAVES, verify_inclusion},
};
use vertices_crypto::{Ed25519Signer, sign_observation, software::SoftwareEd25519Signer};

thread_local! {
    static STREAM: RefCell<(Accumulator, u32)> = const { RefCell::new((Accumulator::new(), 0)) };
    static INPUT: RefCell<[u8; 1024]> = const { RefCell::new([0; 1024]) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn input() -> *mut u8 {
    INPUT.with_borrow_mut(|b| b.as_mut_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|b| b.as_ptr())
}

fn write(fields: &[&[u8]]) -> usize {
    OUTPUT.with_borrow_mut(|out| {
        out.clear();
        for field in fields {
            out.extend_from_slice(&(field.len() as u16).to_le_bytes());
            out.extend_from_slice(field);
        }
        out.len()
    })
}

const DEVICE: [u8; 16] = *b"vertices-device1";
const CODEC: PayloadCodec = PayloadCodec { id: 1, version: 1 };
const URI: &[u8] = b"ipfs://bafy-vertices-reference-example";

/// Raw signature bytes shared by the batch, excluding CBOR framing and proof data.
#[unsafe(no_mangle)]
pub extern "C" fn hybrid_signature_bytes() -> usize {
    vertices_core::ED25519_SIGNATURE_LEN + vertices_core::batch::PQ_SIGNATURE_BYTES
}

/// Hash the bytes a receiver got without signing them again.
#[unsafe(no_mangle)]
pub extern "C" fn payload_hash(len: usize) -> usize {
    INPUT.with_borrow(|b| {
        let Some(payload) = b.get(..len).filter(|p| !p.is_empty()) else {
            return 0;
        };
        write(&[&vertices_core::sha384(payload)])
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn inspect(len: usize, tamper: bool) -> usize {
    INPUT.with_borrow(|b| {
        let Some(payload) = b.get(..len).filter(|p| !p.is_empty()) else {
            return 0;
        };
        let signer = SoftwareEd25519Signer::from_seed([0x42; 32]);
        let builder =
            ObservationBuilder::<96>::new(DEVICE, 1, 1_725_000_000, payload, CODEC, URI).unwrap();
        let obs = sign_observation(&signer, builder).unwrap();
        let mut header = [0; MAX_SIGNING_BYTES];
        let n = obs.signing_bytes(&mut header).unwrap();
        let mut proof = [0; MAX_ENVELOPE_BYTES];
        let m = obs.encode_cbor(&mut proof).unwrap();
        if tamper {
            header[n - 1] ^= 1;
        }
        let ok = signer.verify(&header[..n], &obs.signed.signature).is_ok();
        write(&[
            &[ok as u8],
            &obs.signed.leaf.payload_hash,
            &header[..n],
            &signer.public_key(),
            &obs.signed.signature,
            &proof[..m],
            &obs.content_hash().unwrap(),
        ])
    })
}

fn root(leaves: &[Vec<u8>]) -> Hash {
    let mut acc = Accumulator::new();
    for leaf in leaves {
        acc.push(leaf).unwrap();
    }
    acc.root().unwrap()
}

fn example_leaf(i: u16, buf: &mut [u8; MAX_LEAF_BYTES]) -> &[u8] {
    let leaf = Leaf::new(
        DEVICE,
        u64::from(i) + 1,
        1_725_000_000 + u64::from(i),
        &i.to_be_bytes(),
        PayloadCodec { id: 0, version: 0 },
        URI,
    )
    .unwrap();
    let n = leaf.encode(buf).unwrap();
    &buf[..n]
}

/// Advance the same tree one leaf at a time. Rewind by replaying the synthetic
/// input, keeping only the accumulator and a byte tally for the comparison.
#[unsafe(no_mangle)]
pub extern "C" fn accumulate(count: u16) -> usize {
    if count > MAX_LEAVES {
        return 0;
    }
    STREAM.with_borrow_mut(|(tree, total)| {
        if count < tree.len() {
            tree.reset();
            *total = 0;
        }
        let mut buf = [0; MAX_LEAF_BYTES];
        while tree.len() < count {
            let leaf = example_leaf(tree.len(), &mut buf);
            tree.push(leaf).unwrap();
            *total += leaf.len() as u32;
        }
        let digest = tree.root().ok();
        write(&[
            &tree.len().to_le_bytes(),
            &(size_of::<Accumulator>() as u32).to_le_bytes(),
            &total.to_le_bytes(),
            digest.as_ref().map_or(&[], |hash| hash.as_slice()),
        ])
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn tree(count: u16, index: u16, tamper: bool) -> usize {
    if count > MAX_LEAVES || index >= count {
        return 0;
    }
    let mut buf = [0; MAX_LEAF_BYTES];
    let leaves: Vec<_> = (0..count)
        .map(|i| example_leaf(i, &mut buf).to_vec())
        .collect();
    let mut branch = &leaves[..];
    let mut offset = usize::from(index);
    let mut siblings = Vec::new();
    while branch.len() > 1 {
        let split = branch.len().next_power_of_two() / 2;
        let (left, right) = branch.split_at(split);
        if offset < split {
            siblings.push(root(right));
            branch = left;
        } else {
            siblings.push(root(left));
            branch = right;
            offset -= split;
        }
    }
    siblings.reverse();
    let digest = root(&leaves);
    let mut leaf = branch[0].clone();
    if tamper {
        leaf[0] ^= 1;
    }
    let ok = verify_inclusion(&digest, &leaf, index, count, &siblings).is_ok();
    write(&[&[ok as u8], &digest, &leaf, siblings.as_flattened()])
}
