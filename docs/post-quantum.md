# What changes with post-quantum cryptography?

Imagine a temperature probe that will stay in service for 15 years. Anyone can use its public key to check a signed reading. What happens if a future computer can use that same public key to forge a reading?

## What a quantum computer could change

A **digital signature** lets the probe sign a message with a private key. The verifier knows only the matching public key. The security of this arrangement depends on how hard it is to work backward from the public key.

**Ed25519** uses arithmetic on an elliptic curve. A sufficiently powerful quantum computer running Shor’s algorithm could recover the secret needed to sign messages. An attacker could then sign a fabricated temperature and pass an Ed25519 check.

**ML-DSA-65** uses a different family of mathematical problems involving structured lattices. No efficient quantum attack is known against the standardized scheme. The probe can run it on an ordinary microcontroller. The word *quantum* describes the threat the algorithm is designed to withstand.

## Compare keys and signatures

A verifier can reuse the public keys it learned during enrollment. Each new signed batch carries a fresh pair of signatures.

| What the verifier needs | Ed25519 | ML-DSA-65 | Both |
| --- | ---: | ---: | ---: |
| Public keys per enrolled key set | 32 B | 1,952 B | 1,984 B |
| Signatures per batch | 64 B | 3,309 B | 3,373 B |

These are raw byte counts from [RFC 8032](https://www.rfc-editor.org/rfc/rfc8032#section-5.1) and [NIST FIPS 204, Table 2](https://nvlpubs.nist.gov/nistpubs/fips/nist.fips.204.pdf#page=26). For working memory and signing time, see the [embedded benchmarks](benchmarks.md).

## Why Vertices uses both

The device signs the same [batch header](batch.md#wire-format) twice, using independent keys. The hybrid verifier requires **both signatures** to pass under the device’s enrolled keys.

Imagine someone can forge Ed25519 signatures. They change the temperature and rebuild the tree. The new root changes the header, so the original ML-DSA-65 signature fails. The verifier rejects the batch. The same reasoning applies if only ML-DSA-65 is compromised.

## When does batching pay off?

Compare one Ed25519 signature per reading with one hybrid signature pair shared across the whole batch. Move the slider from 52 to 53 readings. Which approach now stores fewer signature bytes?

At 53 readings, separate Ed25519 signatures take 3,392 bytes. One hybrid pair takes 3,373 bytes. At 256 readings that pair averages **13.18 bytes per reading**. This compares two storage strategies. With the same batch size, an Ed25519 signature alone always takes fewer bytes than the hybrid pair.

A larger batch can mean a longer wait for the first reading to be signed. A [standalone proof](merkle.md#size-a-proof) still carries both full signatures, the header, the leaf and the hashes needed to reconstruct the root.

## What else needs protection?

A signature authenticates the data. Anyone who receives the plaintext can still read it. For a confidential connection, a protocol can use [ML-KEM](https://csrc.nist.gov/pubs/fips/203/final) to establish a shared secret and a symmetric cipher to encrypt the traffic.

The hybrid scheme protects device signatures. Review key provisioning, firmware updates and transport security separately. The SDK’s portable ML-DSA implementation is experimental. See the [security model](security.md) and [NIST’s introduction to post-quantum cryptography](https://www.nist.gov/cybersecurity-and-privacy/what-post-quantum-cryptography).

For a new device, [compare secure elements and TPMs](secure-hardware.md) to decide where each private key should live.

## Check yourself

A device signs 256 readings together. Can the auditor verify a single reading with just 13.18 bytes of signature data?

No. The 13.18 bytes are an average across the batch. The auditor still needs all 3,373 signature bytes to verify one reading. Fetching them from the archive is usually easy for a server with ample bandwidth and mains power. The battery-powered probe only needs to upload the signatures once per batch.

Next, [try the two signature checks](signatures.md#try-the-hybrid-rule) and see what happens if either fails.
