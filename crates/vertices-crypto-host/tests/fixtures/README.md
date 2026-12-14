# ML-DSA-65 known answers

These binary fixtures are hex-decoded fields from the US National Institute of Standards and Technology [ACVP-Server corpus](https://github.com/usnistgov/ACVP-Server/tree/master/gen-val/json-files), vector set 42. Each row gives the Git blob ID of the corresponding `internalProjection.json`. All signature cases use the external pure interface and an empty context. Only the public test seed from key generation is included. Never use it to provision a device.

| Source under gen-val/json-files | Blob | Group | Case | Fields |
|---|---|---:|---:|---|
| ML-DSA-keyGen-FIPS204 | 9ee99da9c689eb7f8de2c68e29706251923fc93d | 2 | 26 | seed, pk |
| ML-DSA-sigGen-FIPS204 | 681285cb4ffccd421c6c4e263774c63208036b8e | 3 | 45 | pk, message, signature (valid) |
| ML-DSA-sigVer-FIPS204 | 07b7d2561077dd33f3811df40745f357ae91cf4f | 3 | 40 | pk, message, signature (modified hint) |

To reproduce a file, select the group by `tgId` and the test by `tcId`, then write `bytes.fromhex(test[field])` without any newline. The positive signature also matches the published sigGen expected results. These are sample cases, not a validation certificate.
