# Observation inspector

Edit the payload to sign a new single-reading observation in your browser. The demo uses the public test seed from `vertices-sim`. Use sample data only.

To see why a single changed bit matters, [compare two SHA-384 digests](hashes.md#compare-two-readings).

## Inspect the signature

The header view includes each field’s CBOR prefix. Concatenating the rows gives the exact signing input. Change the payload and watch the root update while the device ID and sequence stay fixed.

## Compare with Rust

Run the simulator with the default input and compare its output with the inspector.

```sh
cargo run --locked -p vertices-sim
```

The example uses suite 0, device `vertices-device1`, sequence 1, timestamp 1725000000 and codec 1 version 1. The URI is `ipfs://bafy-vertices-reference-example`. The inspector passes the text as UTF-8 bytes directly to the Rust builder.

## What changes

The tamper control flips one bit of the final root byte in the verification input. It preserves the original signature, proof and proof fingerprint. The SDK then checks the altered header against the original signature. Reset the input to reproduce the CLI vector.

For [suite 0](observation-flow.md), provision the public key and device ID independently. The interactive test checks a signature with a known demo key. See [hybrid signing](hybrid.md) for the two-key batch protocol.
