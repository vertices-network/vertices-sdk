# Have we seen this reading before?

A meter sends a valid reading. Its acknowledgement gets lost, so it sends the same proof again. An auditor should be able to check both copies. A billing system should count the reading only once.

## Two different decisions

**Historical verification** checks whether the evidence is valid under the verifier’s current trust policy. You can run it repeatedly. **Ingestion** decides whether to record a reading as new. This requires memory of what the receiver has accepted.

In the SDK, a device gives readings increasing **sequence numbers**. A batch that starts at 1 and contains five readings covers sequences 1 through 5. Reading 3 has index 2 because the first index is zero.

## Play the receiver

This model starts with an active device whose permitted sequence range begins at 1. All example proofs have already passed the cryptographic checks. Try **3, 3, 11, 6, 5** in order. Watch the difference between the ranges the receiver has reserved and the readings it has counted.

## Explain each delivery

| Delivery | Ingestion decision | Reason |
| --- | --- | --- |
| 3 | Accept | The first proof reserves the signed range 1–5. Only reading 3 is counted. |
| 3 again | Reject | That index in that batch was already counted. |
| 11 | Reject | The batch starts at 11. The receiver expects the next range to start at 6. |
| 6 | Accept | The next signed range is 6–10. |
| 5 | Accept | This index of the original authenticated batch is still unseen. |

A counter holding only the highest reading seen would wrongly discard reading 5. The [ingestion ledger](hybrid.md#historical-checks-and-ingestion) remembers authenticated batches and which indices have arrived. Re-signing the same header cannot make a counted index new. Conflicting headers or overlapping new ranges fail.

## What if power fails?

The device can preserve sealed evidence and resend the same bytes after a restart. The receiver must also preserve its ledger. If someone restores an old copy, a previously counted reading may look new again. Protect the ledger and enrollment records against rollback.

Key rotation introduces another distinction. The verifier can still check authorized history for a **retired** epoch. Ingestion requires an **active** epoch. A **revoked** epoch fails both checks under the SDK policy.

## Check yourself

Does a new sequence number mean the reading was taken recently?

No. A gateway can delay delivery. A time-sensitive application needs a trustworthy clock and a policy for the maximum acceptable age.

Try the [power-cut simulation](quickstart.md#watch-a-power-cut) and use the [security model](security.md) to decide which checks your application needs.
