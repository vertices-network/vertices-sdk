# Who signed the batch?

A gateway can compute a perfectly consistent Merkle tree over invented readings. How does a verifier know the root came from a device it trusts? It checks a **digital signature** using a public key it learned independently.

## Separate signing from checking

The device uses a **private key** to sign a message. The corresponding **public key** lets a recipient check the signature against the exact message. A successful check ties that message to the signing key. The message remains readable.

In Vertices the message is the [encoded batch header](batch.md#wire-format). It includes the Merkle root, the first sequence number and count, the device ID, and identifiers for the keys and signature algorithms. Changing even the count changes what the verifier checks.

Try the [observation inspector](inspector.md). Editing the payload creates a new signature with a public demo seed. Flipping a header bit keeps the old signature and verification fails. That experiment uses Ed25519 alone.

## How a key becomes trusted

During **enrollment**, a trusted provisioning process tells the verifier which public keys belong to a device. The verifier stores that association, called a **pin**, along with an authorized sequence range and a key generation called an **epoch**.

If a gateway could supply both the proof and the trusted keys, it could simply choose its own keys. The verifier uses the local pin to check the device, the key set and the entire signed range, even when you request just one reading.

## Try the hybrid rule

Vertices calls a combination of algorithms a **suite**. Suite 1 requires two signatures on the same header. Try disabling each check in turn. This model takes the check results as inputs. Run the [batch demo](quickstart.md#run-the-demo) for real cryptographic verification.

## Why use two signatures?

The [post-quantum lesson](post-quantum.md) compares the two algorithms. Ed25519 is a widely deployed classical signature scheme. ML-DSA-65 is a lattice-based signature scheme designed to resist attacks by quantum computers. Requiring both makes a forgery depend on defeating both checks, assuming independent, protected keys and correct verification. An attacker who steals both private keys can still sign messages.

| Scheme | Signature bytes | Role in suite 1 |
| --- | ---: | --- |
| [Ed25519](https://www.rfc-editor.org/rfc/rfc8032#section-5.1) | 64 | Classical signature |
| [ML-DSA-65](https://csrc.nist.gov/pubs/fips/204/final) | 3,309 | Post-quantum signature |

The pair takes **3,373 bytes**. If the device stores one pair for 256 readings, its average signature cost is **13.18 bytes per reading**. Each independently verifiable proof still carries both complete signatures. The trade-off is waiting for the batch to fill.

## Check yourself

A device signs a reading from a miscalibrated sensor. Will both signatures pass?

They can. Calibration, firmware integrity and clock accuracy need their own evidence. The hybrid design covers observation signatures. Transport security and optional chain settlement have separate requirements.

Continue to [replay protection](replay.md) to see why a valid proof can still be rejected. For the implementation and provider limits, read [hybrid signing](hybrid.md).
