//! Bounded SHA-384 Merkle trees with the ordered splits of
//! [RFC 9162 §2.1](https://www.rfc-editor.org/rfc/rfc9162#section-2.1).
//! Vertices rejects empty batches. Leaves are hashed exactly as supplied.

use sha2::{Digest, Sha384};

pub type Hash = [u8; 48];
pub const MAX_DEPTH: usize = 8;
pub const MAX_LEAVES: u16 = 1 << MAX_DEPTH;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    EmptyTree,
    TooManyLeaves,
    IndexOutOfBounds,
    InvalidProofLength,
    RootMismatch,
}

fn leaf_hash(bytes: &[u8]) -> Hash {
    Sha384::new()
        .chain_update([0])
        .chain_update(bytes)
        .finalize()
        .into()
}

fn parent_hash(left: &Hash, right: &Hash) -> Hash {
    Sha384::new()
        .chain_update([1])
        .chain_update(left)
        .chain_update(right)
        .finalize()
        .into()
}

/// Streaming root computation. Keep leaves separately if proofs will be needed.
///
/// Bit h of the count marks a complete subtree of 2^h leaves in slot h.
/// The last slot holds the full 256-leaf tree.
pub struct Accumulator {
    slots: [Hash; MAX_DEPTH + 1],
    count: u16,
}

impl Default for Accumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Accumulator {
    pub const fn new() -> Self {
        Self {
            slots: [[0; 48]; MAX_DEPTH + 1],
            count: 0,
        }
    }

    pub const fn len(&self) -> u16 {
        self.count
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Append a leaf, leaving the tree unchanged if it is full.
    pub fn push(&mut self, leaf_bytes: &[u8]) -> Result<(), Error> {
        if self.count == MAX_LEAVES {
            return Err(Error::TooManyLeaves);
        }

        // Adding one carries through exactly the occupied low slots.
        let height = self.count.trailing_ones() as usize;
        let mut node = leaf_hash(leaf_bytes);
        for older in &self.slots[..height] {
            node = parent_hash(older, &node);
        }
        self.slots[height] = node;
        self.count += 1;
        Ok(())
    }

    /// Snapshot the root without consuming any pending subtrees.
    pub fn root(&self) -> Result<Hash, Error> {
        let mut root = None;
        for (height, slot) in self.slots.iter().enumerate() {
            if self.count & (1 << height) != 0 {
                // Smaller subtrees form the right suffix of the batch.
                root = Some(match root {
                    None => *slot,
                    Some(right) => parent_hash(slot, &right),
                });
            }
        }
        root.ok_or(Error::EmptyTree)
    }

    /// Start a new batch. Unoccupied slots are ignored until overwritten.
    pub fn reset(&mut self) {
        self.count = 0;
    }
}

/// Check a zero-based leaf against a root using bottom-up sibling hashes.
///
/// For example, an authenticated two-reading tree needs one sibling hash.
/// This demonstrates inclusion only. Obtain the expected root and count
/// from verified evidence in an application.
///
/// ```
/// use vertices_core::merkle::{Accumulator, verify_inclusion};
///
/// let mut batch = Accumulator::new();
/// batch.push(b"reading 1").unwrap();
/// let sibling = batch.root().unwrap();
/// batch.push(b"reading 2").unwrap();
/// let root = batch.root().unwrap();
/// verify_inclusion(&root, b"reading 2", 1, 2, &[sibling]).unwrap();
/// assert!(verify_inclusion(&root, b"altered", 1, 2, &[sibling]).is_err());
/// ```
///
/// Authenticate both `root` and `count` in the signed header. Different counts
/// can yield identical directions and proof lengths for a given index.
pub fn verify_inclusion(
    root: &Hash,
    leaf_bytes: &[u8],
    index: u16,
    count: u16,
    siblings: &[Hash],
) -> Result<(), Error> {
    if count == 0 {
        return Err(Error::EmptyTree);
    }
    if count > MAX_LEAVES {
        return Err(Error::TooManyLeaves);
    }
    if index >= count {
        return Err(Error::IndexOutOfBounds);
    }

    // Descend from the root, splitting at the largest power of two below
    // the subtree size. A short right subtree may skip several heights.
    let mut went_right = [false; MAX_DEPTH];
    let mut depth = 0;
    let (mut offset, mut size) = (index, count);
    while size > 1 {
        let split = size.next_power_of_two() / 2;
        went_right[depth] = offset >= split;
        if went_right[depth] {
            offset -= split;
            size -= split;
        } else {
            size = split;
        }
        depth += 1;
    }
    if siblings.len() != depth {
        return Err(Error::InvalidProofLength);
    }

    let mut node = leaf_hash(leaf_bytes);
    for (&right, sibling) in went_right[..depth].iter().rev().zip(siblings) {
        node = if right {
            parent_hash(sibling, &node)
        } else {
            parent_hash(&node, sibling)
        };
    }
    if node != *root {
        return Err(Error::RootMismatch);
    }
    Ok(())
}
