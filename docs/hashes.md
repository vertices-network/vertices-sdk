# What changes when one bit flips?

A thermometer sends the text `21.5`. A dashboard receives `21.4`. How could you spot the change if the original message was hundreds of kilobytes long? Start with a **hash**, a calculation that turns bytes into a short, fixed-size result called a **digest**.

## Compare two readings

Predict what will happen if you add a trailing zero. In the experiment below, each square represents one bit of the SHA-384 digest. A filled square means that bit changed. The SDK runs locally in your browser. Use sample text only.

## Change one bit

The last character of `21.5` is the byte `00110101`. Change its last bit to get `00110100`, the character `4`. One input bit changed. For these two inputs **192 of the 384 output bits change**. This spreading of changes is called the avalanche effect. The exact number varies with the input.

| Text sent as UTF-8 | Bytes in hexadecimal | First 8 bytes of SHA-384 |
| --- | --- | --- |
| `21.5` | `32 31 2e 35` | `f48172f6387f4c6c` |
| `21.4` | `32 31 2e 34` | `5331263836db4370` |
| `21.50` | `32 31 2e 35 30` | `998699194a85734b` |

The first and last values describe the same temperature. They have different bytes, so their digests differ. SHA-384 always returns 384 bits, or 48 bytes. The SDK compares all 48 bytes. The table shows only the beginning to make comparison easier.

## What the device records

The device hashes the payload and the [metadata URI](index.md#what-does-the-metadata-uri-point-to) separately. It puts both digests into a **leaf**, a record for one reading that also includes the device ID, sequence number, timestamp and how to interpret the payload.

The SDK uses deterministic CBOR (Concise Binary Object Representation), a binary encoding with one allowed representation for these fields. This lets two implementations reproduce the same leaf bytes. It preserves the exact payload and URI digests, so keep the original bytes even if your application reformats the temperature for display.

## Can you trust a digest?

Imagine a gateway replaces the temperature and sends a fresh digest alongside it. Both now agree. Anyone can run the hash function, so the verifier needs an independently trusted reference. Vertices combines the leaves into a single root and authenticates that root with device signatures.

A digest also offers little privacy for a predictable value. Someone who knows the encoding can hash likely temperatures and compare them. Use encryption when readings must remain confidential.

## Check yourself

If the file at a URL changes while the URL stays the same, will its URI digest change?

No. The URI bytes are unchanged. To detect a change to a calibration report, include the report’s digest in the signed payload and compare it with the digest of the file you fetch.

Continue to [Merkle trees](merkle-trees.md) to see how five readings share a single root. For the hash specification see [NIST FIPS 180-4](https://csrc.nist.gov/pubs/fips/180-4/upd1/final).
