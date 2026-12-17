# Security model

A verified disclosure binds specific bytes to a device key and an authorized sequence range. Decide separately whether the device, time source and measurement process are trustworthy.

New to the SDK? Start with [trusted keys and signatures](signatures.md) and [try the replay exercise](replay.md#play-the-receiver).

## Trust boundaries

The verifier obtains enrollment from an authenticated provisioning channel. A gateway can relay proofs and store payloads. Treat the gateway as untrusted. It can withhold data, replay old evidence or observe traffic.

## Decide what to accept

| Question | Required evidence |
| --- | --- |
| Did the received bytes match? | Recompute both SHA-384 digests over exact payload and URI bytes. A URI digest alone does not authenticate mutable content behind the URI. |
| Was this leaf included? | Rebuild the signed root using the index, count and ordered sibling hashes. |
| Which device authorized it? | Match the pin, key set, epoch and whole range. Check both suite 1 signatures. |
| Have I processed this reading? | Use a protected [ingestion ledger](hybrid.md#historical-checks-and-ingestion). |
| Can I retrieve a reading later? | Test [archive recovery](publication.md#plan-for-interruptions) and verify the retrieved bytes against the original evidence. |
| Is the sample recent and accurate? | Obtain independent clock, calibration and hardware evidence. |

## Rotate or revoke

Finish the old batch before changing keys. Retired epochs can authenticate historical readings within their final range. Revoking an epoch rejects all its readings. Protect the current pin and sequence checkpoint against rollback. Follow the [enrollment procedure](hybrid.md#pin-a-record) for recovery.

## Recovery and liveness

The [NOR profile](batch.md#power-loss-on-nor-flash) stores plaintext readings
and requires a separate protected cursor. A digest identifies evidence but
cannot authenticate a sender or an acknowledgement. The [local simulator](quickstart.md#watch-a-power-cut)
uses public fixture keys, a local pipe and a session-only duplicate check.
Its heartbeat and pending readings are operational signals. Only accept
evidence after verifying both signatures, inclusion and sequence policy.

## Before deployment

Keep simulator keys out of deployed trust stores. Reject unsupported suites without fallback. Archive the exact signed bytes for retries and protect the external checkpoint. Low-entropy measurements can be guessed from hashes. Encrypt sensitive payloads and control access to metadata. Review [provider limitations](hybrid.md#provider-choice-and-limits) and [firmware release checks](embedded.md#key-handling-and-release-gates).
