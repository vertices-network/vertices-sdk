# Choosing a secure element or TPM

Can the chip sign a Vertices batch with ML-DSA-65 while keeping the private key inside the chip? Ask for a demonstration with your own batch header. A chip can verify post-quantum firmware updates and still have no way to sign sensor data.

Start with a **secure element** for a sensor that needs a dedicated signing chip and can use a vendor-specific interface. Favor a **Trusted Platform Module (TPM)** if your platform already uses TPM commands for measured boot or key management. In either case, check how the device will produce both signatures that Vertices requires.

## Choose your design

- **New sensor board** If the post-quantum key must stay off the microcontroller (MCU), ask NXP or an applet partner for a JCOP 10.x evaluation setup. Confirm you can deploy the signing applet before routing the board. If you can accept a software key for prototyping, measure the [portable signer](embedded.md#select-an-sdk-memory-mode) first.
- **Existing SE050** Keep a compatible SE050 for Ed25519. With the portable ML-DSA-65 signer, the MCU can read the post-quantum secret during signing. If that exposure is unacceptable, budget for a separate signer or a board revision.
- **Platform with a TPM** Start with a SEALSQ QVault sample and a driver that supports the new signing commands. Reuse your TPM stack only after it can sign a complete message and return a 3,309-byte signature. Plan a separate Ed25519 signer until you verify support for both.
- **Both keys isolated** Require a demonstration of both signing modes with non-exportable keys. The SDK allows two chips. If board space limits you to one, make both signatures on the same sample a condition of part selection.

## Hardware shortlist

Reviewed 17 December 2026. These are candidates for evaluation. Vertices has yet to qualify a hardware ML-DSA-65 signer or ship a driver for one.

| Candidate | Published evidence | What to request |
| --- | --- | --- |
| **SEALSQ QVault TPM** | [wolfTPM reports](https://www.wolfssl.com/wolftpm-adds-post-quantum-support-for-the-sealsq-qvault-tpm/) ML-DSA-65 key generation and signing on pre-production hardware with TPM 2.0 revision 1.85 commands. The [earlier data sheet](https://www.sealsq.com/hubfs/6657_QVault%20TPM%20Summary%20DS%20V0.05.pdf?hsLang=en#page=3) describes revision 1.83 with a firmware upgrade. | An orderable part number, matching firmware and a full-message signing example for your host. |
| **NXP JCOP 10.x on NSN4XX2M0** | The [security target](https://commoncriteriaportal.org/nfs/ccpfiles/files/epfiles/EUCC-3110-2026-2500172-01%20Security%20Target.pdf#page=79) lists ML-DSA-65 key generation and signing. The listed Ed25519ph mode differs from the Ed25519 mode Vertices uses. | A Java Card applet that exposes signing to your MCU, permission to provision it and a documented host interface. |
| **NXP SE050C2 or SE050E2** | [NXP’s configuration table](https://www.nxp.com/docs/en/application-note/AN12436.pdf#page=5) lists Ed25519. The [SDK adapter](embedded.md#key-handling-and-release-gates) has been tested with a simulated applet. | A sample for the classical signature only. Budget separately for ML-DSA-65. |
| **ST ST33KTPM family** | [ST describes](https://www.st.com/resource/en/brochure/stsafe-brochure.pdf#page=10) ML-DSA-65 as a firmware upgrade. | The exact model and released firmware that let an application sign data. Keep it on the watchlist until you can test that combination. |

## Where the keys live

Consider a battery-powered probe with an SE050 and a software ML-DSA-65 signer. The probe sends the header to the SE050 once per batch. The MCU computes the second signature locally. An attacker who can read MCU memory during signing may recover the ML-DSA secret even if the device stores its seed encrypted between boots.

Moving ML-DSA-65 into a second chip can keep that key out of MCU memory. A compromised MCU could still ask the chip to sign fabricated readings. Decide which firmware and host sessions may use each key, then test those restrictions.

## What to ask the vendor

Send a sample [encoded batch header](batch.md#wire-format) and ask the vendor to generate a key inside the device, return the public key and sign the supplied bytes. For [suite 1](hybrid.md#sign-and-verify), both signers receive the **same header**, up to 160 bytes in the current SDK. Pass it unchanged, without hashing it first.

| SDK interface | Required mode | Public key | Signature |
| --- | --- | --- | --- |
| [MlDsa65Signer](../crates/vertices-crypto/src/hybrid.rs) | Pure ML-DSA-65, [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final), empty context | 1,952 B | 3,309 B |
| [Ed25519Signer](../crates/vertices-crypto/src/lib.rs) | Ed25519, [RFC 8032](https://www.rfc-editor.org/rfc/rfc8032#section-5.1) | 32 B | 64 B |

For a **TPM**, ask for the [TPM 2.0 revision 1.85 command sequence](https://cdn.trustedcomputinggroup.org/production/Trusted_Platform_Module_2_0_Library_Part_3_Commands_Version_185_pub_87a5c10230.pdf#page=174) using `TPM2_SignSequenceStart` and `TPM2_SignSequenceComplete`. A driver that only exposes the older digest-based `TPM2_Sign` cannot perform this full-message operation.

For a **secure element**, ask which applet and commands your firmware can actually call. Check how the driver reads a signature larger than one bus transaction. ML-KEM handles [key establishment](post-quantum.md#what-else-needs-protection), and HashML-DSA uses a different signing mode. Neither satisfies the ML-DSA-65 interface above.

## Before you commit to a board

1. **Verify real signatures.** Pin both public keys through [trusted enrollment](hybrid.md#pin-a-record). Verify a batch from the sample with the host verifier. Change one header byte and confirm verification fails. Repeat with each signature corrupted in turn.
2. **Test key protection.** Generate keys on the chip under the intended production policy. Confirm that private key export and unauthorized signing fail, including after a reboot. Document how to rotate or revoke the keys.
3. **Measure a complete batch.** Include chip wake-up, session setup, signing and all response transfers. Record peak RAM, energy per batch and worst observed latency with the radio active. Interrupt a transfer and confirm the device never publishes a partially signed batch.
4. **Match production to the sample.** Record the part number, firmware, applet, driver version and provisioning steps. Confirm the supplier can deliver that configuration and provide signed updates over the product lifetime.
