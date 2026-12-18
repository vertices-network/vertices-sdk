# Documentation for AI agents

Use the Markdown exports to give a coding agent the SDK guides without navigation, styling or scripts. The index links to each page individually. The full export contains the same guides in reading order.

For conceptual questions, follow [hashes](hashes.md), [Merkle trees](merkle-trees.md), [streaming accumulation](accumulator.md), [post-quantum cryptography](post-quantum.md), [signatures](signatures.md) and [replay protection](replay.md). The last two interactive exercises model policy decisions. Use the reference commands for cryptographic and ingestion tests.

For [storage choices](storage.md), specify separately where readings and the cursor live. Treat RAM as session-only. Never reinitialize a missing trusted cursor on boot.

For memory estimates, count 434 bytes for the accumulator alone. Account separately for signing, input and transport buffers, retained data and recovery. In [storage and publication](publication.md), distinguish the proposed replicated archive from the existing Zenoh example. Keep transport dependencies in adapters.

For [secure element and TPM selection](secure-hardware.md), identify the exact part, firmware and host API. Distinguish vendor claims from signing tests on the target board. State which private keys the MCU can access.

## Choose a source

- [llms.txt](llms.txt) lists the available guides and Markdown URLs.
- [llms-full.txt](llms-full.txt) includes the complete guide text and examples.
- [SDK manifest](sdk.json) lists the revision, guide URLs, Rustdoc entry points and test vectors.
- Use **Copy Markdown** on any guide for a focused context window.

## Integration prompt

```text
Read the Vertices SDK quickstart, security model and hybrid enrollment guide.
Identify the SDK revision and the target's RAM budget. Show how to verify one
suite 1 disclosure offline using independently pinned keys. Include a negative
test for a modified payload. State which inputs must be provisioned separately.
Keep test identities out of production.
```

## Work in a checkout

Check the commit in the manifest against your checkout. Prefer local code and tests when versions differ. Start with [wire format](batch.md), [trust policy](hybrid.md) and [platform limits](embedded.md). Use [Rustdoc](api.md) for precise function signatures and buffer sizes.

Use `just --list --list-submodules` to discover the commands in this checkout.
Use `just --dry-run` before a command that flashes a board or writes device settings.

| Change | Run locally inside the development shell |
| --- | --- |
| Canonical CBOR, inclusion or recovery | `cargo test -p vertices-core -p vertices-storage` |
| RAM, custom storage, NOR recovery and the C journal | `just test recovery` |
| Durable receiver and signed receipts | `cargo test --locked -p vertices-receiver` |
| POSIX node, receiver restart and lost ACK | `just test live` |
| Hybrid signature interoperability | `just test crypto` |
| Direct telemetry and the read-only viewer | `just test zenoh` |
| [USB recovery](embedded.md#recover-a-batch-over-usb) | `just board c6 test` runs the host simulation. `just board c6 delivery <port>` replaces board firmware and uses host-backed storage. |
| [Onboard NOR](embedded.md#recover-from-onboard-nor) | `just board c6 nor <port> reset` replaces the firmware and partition table on a 4 MiB Pico. Use `power` for an operator-assisted unplug at the prompt. |
| ESP32-C6-Pico demo | `just board c6 test` for host checks. `just board c6 build` embeds private Wi-Fi settings. Flash separately on an authorized board. Use `just board c6 attach [IPv4]` to observe it over Wi-Fi without flashing. |
| Hybrid proof or CLI behavior | `just test batch` |
| Portable providers and C adapter | `just test portable` |
| Documentation, links and browser vectors | `just docs check` |

Keep keys, credentials and real measurements out of prompts and examples. Never infer enrollment from proof bytes. Obtain authorization before flashing hardware or changing production enrollment.
