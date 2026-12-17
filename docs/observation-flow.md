# Verify a single signed reading

Suite 0 lets a device sign one reading with Ed25519. The receiver needs the original payload, the exact metadata URI bytes and the signed proof. Separately, it needs a trusted association between the device ID and its public key. For post-quantum signatures, use [hybrid batches](hybrid.md) even when the batch contains one reading.

```mermaid
flowchart TD
    A[Payload and URI] --> B[Canonical leaf]
    B --> C[Single-leaf root]
    C --> D[Signed header]
    D --> E[Proof]
    A --> F[Verifier]
    E --> F
    G[Enrolled ID and key] --> F
    F --> H[Verified reading]
```

## Run the reference example

Inside the development shell, run the simulator and save its output. It signs the UTF-8 bytes of a fixed temperature reading. The last byte is the digit 5, so use `printf` to avoid adding a newline.

```sh
sample_dir=$(mktemp -d)
cargo run --quiet --locked -p vertices-sim > "$sample_dir/reading.txt"
printf '%s' 'temperature-celsius=21.5' > "$sample_dir/payload.bin"
```

The example below pins the known test identity independently of the simulator's output. Replace both values with your provisioned identity for a real device.

```sh
cargo run --quiet --locked -p vertices-verify -- \
    --device-id 76657274696365732d64657669636531 \
    --public-key 2152f8d19b791d24453242e15f2eab6cb7cffa7b6a5ed30097960e069881db12 \
    --canonical-cbor "$(awk '/^canonical_cbor/ {print $2}' "$sample_dir/reading.txt")" \
    --payload "$sample_dir/payload.bin" \
    --metadata-uri 'ipfs://bafy-vertices-reference-example'
```

## What the verifier checks

The verifier decodes the canonical proof, reconstructs the root and checks the Ed25519 signature on the header. It compares the signed device ID to the expected ID and hashes the supplied payload and URI. Pass an empty string to `--metadata-uri` if the device signed an empty URI.

Try changing the temperature to 21.6 in the payload file and rerunning the verifier. The signature still covers the original header, but the new payload digest no longer matches the signed leaf.

The reported content hash is a SHA-256 fingerprint of the encoded proof. The same proof can verify repeatedly. Apply a separate [replay policy](replay.md) before counting a reading as new.
