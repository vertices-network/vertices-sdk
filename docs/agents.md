# Documentation for AI agents

Use the Markdown exports to give a coding agent the SDK guides without navigation, styling or scripts. The index links to each page individually. The full export contains the same guides in reading order.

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
Keep test identities out of production. Do not send transactions.
```

## Work in a checkout

Check the commit in the manifest against your checkout. Prefer local code and tests when versions differ. Start with [wire format](batch.md), [trust policy](hybrid.md) and [platform limits](embedded.md). Use [Rustdoc](api.md) for precise function signatures and buffer sizes.

Use `just --list --list-submodules` to discover the commands in this checkout.
Use `just --dry-run` before a command that flashes a board or contacts a testnet.

| Change | Run locally inside the development shell |
| --- | --- |
| Canonical CBOR, inclusion or recovery | `cargo test -p vertices-core -p vertices-spool` |
| NOR recovery and live POSIX node | `just test recovery` and `just test live` |
| Hybrid signature interoperability | `just test crypto` |
| Direct telemetry and the read-only viewer | `just test zenoh` |
| ESP32-C6-Pico demo | `just board c6 test` for host checks. `just board c6 build` embeds private Wi-Fi settings. Flash separately on an authorized board. Use `just board c6 attach [IPv4]` to observe it over Wi-Fi without flashing. |
| Hybrid proof or CLI behavior | `just test batch` |
| Portable providers and C adapter | `just test portable` |
| Event encoding and matching | `just test anchor` |
| Documentation, links and browser vectors | `just docs check` |

Keep keys, credentials and real measurements out of prompts and examples. Never infer enrollment from proof bytes. Treat deployment and funding as separate operations requiring authorization.
