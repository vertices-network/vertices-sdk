# How can 434 bytes track 256 readings?

A sensor can send each reading to an archive as it arrives. To compute the batch root, the device keeps a few hashes and a count. This small, fixed-size part of the SDK is the **Merkle accumulator**.

## Stream the readings

Start with seven readings. The three filled slots cover readings 1–4, 5–6 and 7. Select **Add reading** and watch what happens when reading 8 arrives. Try the same experiment at 255.

Each filled slot holds one 48-byte hash. A dash marks a slot the next calculation can ignore. The bars compare the fixed accumulator with the space needed to keep every encoded leaf. They rescale together as the batch grows.

The browser runs the Rust SDK on the same [sample bytes as the Merkle explorer](merkle.md#read-the-bytes) and shows the first eight bytes of the current root. Moving backward replays the samples from the start. If WebAssembly is unavailable, the tool uses the same SDK results calculated when the site was built.

## Why three hashes become one

Imagine filing readings in groups of 1, 2, 4, 8 and so on. Each group has one slot. If a new hash needs a slot that’s occupied, the device combines the older group on the left with the new group on the right. The result moves up one slot.

| Reading 8 arrives | What the device keeps |
| --- | --- |
| Before the update | R1–4, R5–6, R7 |
| Combine R7 with R8 | R1–4, R5–6, R7–8 |
| Combine the two pairs | R1–4, R5–8 |
| Combine the two groups of four | R1–8 |

Each range stands for a single hash. You can also close a batch at seven. The device combines R5–6 with R7, then combines R1–4 with that result. Both the streaming device and an archive rebuilding the [same tree](merkle-trees.md) get the same root.

## What the memory figure includes

The accumulator reserves nine SHA-384 slots for groups of 1 through 256 readings, plus a two-byte count. That’s **9 × 48 + 2 = 434 bytes**, even when only one slot is active.

Budget separately for the current reading, temporary hash buffers, batch metadata, signing, transport queues and recovery. The [embedded measurements](embedded.md#compare-ml-dsa-memory-configurations) cover the signing trade-offs.

## Where the readings go

An archive needs the original leaves or enough information to rebuild them for later proofs. Keep the payload and metadata URI bytes too. A device can release its copy once the archive has durably accepted it, subject to your retry and recovery policy.

The device calls `Batch::push` for each leaf. At close, `Batch::flush` freezes the header for signing. The archive can use `Proof::from_leaves` with that signed evidence to prove an individual reading. See [storage and publication](publication.md) for how to divide these responsibilities.

## Check yourself

The gateway has the signed header and reading 3 of 256. Can it generate a proof from those alone?

No. It needs the sibling hashes along the path. It can obtain them from a saved proof, a stored tree or the batch’s original leaves.

Continue to [post-quantum cryptography](post-quantum.md) to see why the device signs the batch twice.
