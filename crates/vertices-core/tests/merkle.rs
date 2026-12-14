use std::collections::HashMap;
use std::mem::size_of;

use sha2::{Digest, Sha384};
use vertices_core::merkle::{Accumulator, Error, Hash, MAX_DEPTH, MAX_LEAVES, verify_inclusion};

// Independent recursive tree over the one-byte leaves 0..=255. Cache by
// half-open interval so all prefixes and all their proofs share subtrees.
#[derive(Default)]
struct Oracle {
    hashes: HashMap<(u16, u16), Hash>,
}

impl Oracle {
    fn split(start: u16, end: u16) -> u16 {
        start + (1 << (end - start - 1).ilog2())
    }

    fn root(&mut self, start: u16, end: u16) -> Hash {
        if let Some(&hash) = self.hashes.get(&(start, end)) {
            return hash;
        }
        let hash = if end == start + 1 {
            Sha384::digest([0, start as u8])
        } else {
            let mid = Self::split(start, end);
            let left = self.root(start, mid);
            let right = self.root(mid, end);
            Sha384::digest([&[1][..], &left, &right].concat())
        }
        .into();
        self.hashes.insert((start, end), hash);
        hash
    }

    fn proof(&mut self, index: u16, start: u16, end: u16) -> Vec<Hash> {
        if end == start + 1 {
            return Vec::new();
        }
        let mid = Self::split(start, end);
        let (mut path, sibling) = if index < mid {
            (self.proof(index, start, mid), self.root(mid, end))
        } else {
            (self.proof(index, mid, end), self.root(start, mid))
        };
        path.push(sibling);
        path
    }
}

fn batch(count: u16) -> Accumulator {
    let mut tree = Accumulator::new();
    for i in 0..count {
        tree.push(&[i as u8]).unwrap();
    }
    tree
}

#[test]
fn known_answers() {
    // Python hashlib.sha384 fixtures from the protocol plan.
    for (count, expected) in [
        (
            1,
            "1dd6f7b457ad880d840d41c961283bab688e94e4b59359ea45686581e90feccea3c624b1226113f824f315eb60ae0a7c",
        ),
        (
            3,
            "f7111b9b92af51d7385e409f9308d193ddafff815267b270cb50fbc5f9f8b6e0f464eca18fc203628dc83cd8e80b194d",
        ),
        (
            5,
            "1ec41571db6c3af5033e2bb675f623ffe14d9e0895c7818ba33166388036aea81fbd219a9eee329670e8cb31f5a50e1f",
        ),
        (
            256,
            "3b8321f63914f0371ef072b06b23c64423ca86ece27c2a2bcef893cf60784fc95de72069c029cec3bef68a9f39ff81ef",
        ),
    ] {
        assert_eq!(hex::encode(batch(count).root().unwrap()), expected);
    }
}

#[test]
fn every_prefix_and_every_index() {
    let mut oracle = Oracle::default();
    let mut tree = Accumulator::new();
    for count in 1..=MAX_LEAVES {
        tree.push(&[(count - 1) as u8]).unwrap();
        let root = oracle.root(0, count);
        assert_eq!(tree.root(), Ok(root), "count {count}");
        assert_eq!(tree.len(), count);
        for index in 0..count {
            let mut path = oracle.proof(index, 0, count);
            let leaf = [index as u8];
            let verify = |proof: &[Hash]| verify_inclusion(&root, &leaf, index, count, proof);
            assert_eq!(verify(&path), Ok(()), "count {count}, index {index}");
            if !path.is_empty() {
                assert_eq!(verify(&path[1..]), Err(Error::InvalidProofLength));
            }
            path.push([0; 48]);
            assert_eq!(verify(&path), Err(Error::InvalidProofLength));
        }
    }
}

#[test]
fn bounded_storage_overflow_and_reset() {
    assert_eq!(size_of::<Accumulator>(), 434);
    assert_eq!(MAX_LEAVES, 256);
    let mut tree = batch(MAX_LEAVES);
    let root = tree.root().unwrap();
    assert_eq!(tree.push(b"overflow"), Err(Error::TooManyLeaves));
    assert_eq!(tree.len(), MAX_LEAVES);
    assert_eq!(tree.root(), Ok(root));

    tree.reset();
    assert!(tree.is_empty());
    assert_eq!(tree.root(), Err(Error::EmptyTree));
    tree.push(b"new batch").unwrap();
    assert_eq!(tree.root(), Ok(Sha384::digest(b"\x00new batch").into()));
    assert!(!tree.is_empty());
}

#[test]
fn short_right_edge_and_full_depth() {
    let mut oracle = Oracle::default();
    let tail = oracle.proof(4, 0, 5);
    assert_eq!(tail, [batch(4).root().unwrap()]);
    let full = oracle.proof(255, 0, 256);
    assert_eq!(full.len(), MAX_DEPTH);
    assert_eq!(size_of_val(full.as_slice()), 384);
}

#[test]
fn invalid_counts_and_indices() {
    let root = [0; 48];
    assert_eq!(Accumulator::new().root(), Err(Error::EmptyTree));
    let verify = |index, count| verify_inclusion(&root, b"x", index, count, &[]);
    assert_eq!(verify(0, 0), Err(Error::EmptyTree));
    for count in [257, u16::MAX] {
        assert_eq!(verify(0, count), Err(Error::TooManyLeaves));
    }
    for count in [1, 5, 256] {
        assert_eq!(verify(count, count), Err(Error::IndexOutOfBounds));
        assert_eq!(verify(u16::MAX, count), Err(Error::IndexOutOfBounds));
    }
}

#[test]
fn altered_leaf_root_position_or_siblings() {
    let mut oracle = Oracle::default();
    let root = batch(5).root().unwrap();
    let path = oracle.proof(2, 0, 5);
    assert_eq!(path.len(), 3);
    let mismatch = Err(Error::RootMismatch);
    assert_eq!(verify_inclusion(&root, &[3], 2, 5, &path), mismatch);
    assert_eq!(verify_inclusion(&root, &[2], 3, 5, &path), mismatch);
    let mut wrong_root = root;
    wrong_root[0] ^= 1;
    assert_eq!(verify_inclusion(&wrong_root, &[2], 2, 5, &path), mismatch);
    for i in 0..path.len() {
        let mut bad = path.clone();
        bad[i][47] ^= 1;
        assert_eq!(verify_inclusion(&root, &[2], 2, 5, &bad), mismatch);
    }
    let mut reversed = path.clone();
    reversed.reverse();
    assert_eq!(verify_inclusion(&root, &[2], 2, 5, &reversed), mismatch);

    // A sibling hash is opaque. The signed header must bind the count.
    assert_eq!(verify_inclusion(&root, &[2], 2, 6, &path), Ok(()));
}

#[test]
fn child_order_matters() {
    let mut reversed = Accumulator::new();
    reversed.push(&[1]).unwrap();
    reversed.push(&[0]).unwrap();
    assert_ne!(reversed.root(), batch(2).root());
}
