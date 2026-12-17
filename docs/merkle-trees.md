# How can you verify one reading without seeing the rest?

A sensor records five temperatures. An auditor asks for reading 3. With a **Merkle tree**, you can show that the device included that reading in its signed batch while keeping the other four temperatures to yourself.

## Build the tree

Start with the five [leaf records](hashes.md#what-the-device-records). The SDK puts a single byte, `0x00`, in front of each encoded leaf and hashes it with SHA-384. Call the first two hashes `H1` and `H2`.

To combine them, **concatenate** their raw bytes. Start with the one-byte marker `0x01`, then append the 48 bytes of `H1` followed by the 48 bytes of `H2`. Hash all 97 bytes together.

`H1–2 = SHA-384(0x01 || H1 || H2)`

Here `||` means “append the bytes.” The result, `H1–2`, is a new 48-byte hash that represents both readings.

Repeat with readings 3 and 4 to get `H3–4`. Combine the two pairs to get `H1–4`. Reading 5 has no partner, so its hash waits until the last step. Combine `H1–4` with `H5` to get the **Merkle root** for all five readings.

## Walk the proof

Start with reading 3 and follow the highlighted path up. Each step takes one **sibling**, the hash of the other branch at that fork. Then switch to reading 5. Predict how many steps you will need.

The explorer uses five example readings with the same byte encoding as the [Merkle explorer](merkle.md#read-the-bytes). Each label R marks a reading. The highlighted siblings supply the missing hashes. The tool displays the first eight bytes of each hash and checks inclusion using all 48.

## Why the order matters

The auditor starts with `H3` and gets three sibling hashes from the proof. At each step, the auditor puts `0x01` before the two inputs and hashes them in the order shown.

| Step | Left input | Right input | Result |
| --- | --- | --- | --- |
| 1 | H3 | **H4** | H3–4 |
| 2 | **H1–2** | H3–4 | H1–4 |
| 3 | H1–4 | **H5** | Root |

The bold entries come from the proof. In step 2, the auditor has already computed `H3–4`, but `H1–2` goes first because it covers the earlier readings. Reversing the inputs would produce a different hash. The reading’s position and batch size tell the verifier [which side each hash belongs on](batch.md#tree-and-storage-bounds).

## Why reading 5 is cheaper

Reading 5 needs only **H1–4**. That is one 48-byte hash, compared with three hashes or 144 bytes for reading 3. Both paths lead to exactly the same root. In a batch of 256, each path has eight hashes, or 384 raw bytes.

The hash path is only part of a disclosure. A standalone proof also includes the leaf, its zero-based index, the signed header, signatures and encoding overhead. Send the original payload and metadata URI separately. The verifier checks their digests against the leaf.

## Check yourself

Could a gateway invent a new tree and supply its own matching root?

Yes. Inclusion only has meaning when you can authenticate the expected root and batch size.

Next, [build the root one reading at a time](accumulator.md) with a fixed memory budget. To experiment with different sizes and altered leaves, open the [Merkle explorer](merkle.md).
