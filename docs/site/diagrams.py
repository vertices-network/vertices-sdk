"""Accessible diagrams. Each column is one stage, stacked items are parallel."""
from html import escape

# Label, then consecutive groups of related inputs or outputs.
DIAGRAMS = {
    'embedded:recover-a-batch-over-usb': ('Recover after a lost receipt', 'C6 signs 1–8', 'Archive stores once', 'Reset both endpoints', 'Retry identical bytes', 'Check receipt → 9'),
    'storage:separate-readings-from-security-state': ('Commit one reading', 'Sample + sequence', 'Write slot', 'Advance cursor', 'Report success'),
    'storage:retry-the-same-batch': ('After a lost acknowledgement', 'Sealed evidence', 'Resend exact bytes', 'Receiver deduplicates', 'Confirm digest'),

    'secure-hardware:where-the-keys-live': ('Example with one hardware key', 'Batch header', 'SE050 · Ed25519|MCU · ML-DSA-65', '64 B signature|3,309 B signature', 'Signed batch'),
    'hashes:what-the-device-records': ('Inputs to a leaf', 'Payload bytes|URI bytes', 'Payload digest|URI digest', 'Digests + device ID + sequence + time + codec', 'Encoded leaf'),
    'merkle-trees:why-reading-5-is-cheaper': ('Two paths to the same root', 'Reading 3|Reading 5', '3 siblings · 144 B|1 sibling · 48 B', 'Same 48-byte root'),
    'post-quantum:why-vertices-uses-both': ('Would a forged temperature pass?', 'Altered batch header', 'Forged Ed25519 passes|Original ML-DSA-65 fails', 'Reject the batch'),
    'signatures:separate-signing-from-checking': ('One message, two independent signatures', 'Encoded header', 'Sign with Ed25519|Sign with ML-DSA-65', 'Header + both signatures'),
    'signatures:how-a-key-becomes-trusted': ('Where trust enters the system', 'Provisioning → trusted keys|Gateway → evidence', 'Check identity and range', 'Verify both signatures'),
    'replay:two-different-decisions': ('Decisions at the receiver', 'Proof + original bytes|Trusted enrollment', 'Verify evidence', 'Audit → report validity|Ingest → check ledger'),
    'replay:what-if-power-fails': ('A retry after a lost acknowledgement', 'Accept reading 3', 'ACK lost', 'Resend proof', 'Proof valid|Already counted'),
    'publication:when-can-the-device-delete-a-batch': ('One batch, two deliveries', 'Store 1–8', 'ACK lost', 'Retry 1–8', 'Match saved bytes|Sign receipt again', 'Verify ACK → retire'),
    'publication:verify-one-reading-later': ('Independent checks for reading 42', 'Archive → reading + proof|Enrollment → trusted keys', 'Verify inclusion|Verify both signatures', 'Authenticated reading'),
    'accumulator:where-the-readings-go': ('Two parts of one batch', 'Device → root + signed header|Archive → retained leaves', 'Proof for one reading', 'Independent verifier'),
    'index:why-batch-signatures': ('One pair of signatures covers the batch', 'Reading 1|Reading 2|…|Reading 256', 'One Merkle root', 'One batch header', 'Ed25519 · 64 B|ML-DSA-65 · 3,309 B'),
    'quickstart:inspect-the-files': ('Files for offline verification', 'Proof|Payload|URI', 'Verifier + pin', 'Verified reading'),
    'batch:power-loss-on-nor-flash': ('Restart from the committed prefix', 'Flash slots|Trusted cursor', 'Check digest', 'Freeze and sign|Replay sealed bytes', 'Deliver + ACK'),
    'batch:wire-format': ('Contents of a disclosure', 'Leaf + index|Sibling hashes|Signed evidence', 'CBOR proof', 'Proof::decode'),
    'batch:batch-lifecycle-and-host-recovery': ('Journal lifecycle', 'Collect', 'Freeze header', 'Seal evidence', 'Publish + ack'),
    'hybrid:pin-a-record': ('Independent trust inputs', 'Provisioned keys|Epoch + range', 'Trust store', 'Authorize header'),
    'hybrid:sign-and-verify': ('Both signatures cover identical bytes', 'Header bytes', 'Ed25519|ML-DSA-65', 'Both required'),
    'security:trust-boundaries': ('Inputs to the verifier', 'Gateway → proof|Authority → pin', 'Local checks', 'Admission ledger'),
    'security:rotate-or-revoke': ('Epoch transitions', 'Active', 'Retire → history only|Revoke → reject all'),
    'inspector:what-changes': ('Suite 0 digest boundaries', 'Payload + URI', 'SHA-384 leaf fields', 'Signed tree header', 'SHA-256 of proof'),
    'embedded:esp32-c6-pico-live-demo': ('Pico startup without a viewer', 'Wi-Fi + DHCP', 'SNTP clock', 'Sample at 1 Hz', 'Sign every 8'),
    'embedded:run-the-benchmarks': ('One workload across three runtimes', 'POSIX|Embassy|Zephyr', 'Paired trials', 'CSV capture', 'Median ratios'),
    'embedded:sign-a-batch-from-c': ('Application boundary', 'C caller', 'Fixed buffers', 'Rust SDK', 'Key provider'),
    'merkle:size-a-proof': ('Path storage', '0–8 siblings', '48 bytes each', '0–384 raw bytes'),
}

# Native layouts for the Mermaid blocks in the GitHub guides.
FLOWS = {
    'hybrid': ('Rebuild the root for reading 3', 'H(3) + H(4)', 'H(1–2) + H(3–4)', 'H(1–4) + H(5)', 'Compare root'),
    'observation-flow': ('Verify one reading', 'Payload + URI|Signed proof|Enrolled ID + key', 'Check digests + root|Verify Ed25519 + ID', 'Verified reading'),
}

def diagram(spec):
    title, *groups = spec
    stages = ''.join('<li>' + ''.join(f'<span>{escape(item)}</span>' for item in group.split('|')) + '</li>' for group in groups)
    return f'<figure class="flow"><figcaption>{escape(title)}</figcaption><ol>{stages}</ol></figure>'


SEQUENCES = {
    'publication': (
        'From the device to an independent verifier',
        ['Device', 'Gateway', 'Archive', 'Verifier'],
        [(0, 1, 'Stream readings'), (1, 2, 'Store original bytes'),
         (0, 2, 'Signed evidence via gateway'), (2, 3, 'Reading and proof')],
        'The archive keeps all leaves. The verifier needs only the requested reading, its proof and trusted keys.',
    ),
}

def sequence(slug):
    title, actors, events, description = SEQUENCES[slug]
    content = ''.join(f'<b>{actor}</b>' for actor in actors)
    for row, (start, end, label) in enumerate(events, 2):
        width = ' class="wide"' if end - start == 2 else ''
        content += f'<span{width} style="grid-area:{row}/{start+1}/{row+1}/{end+2}">{escape(label)}</span>'
    return (
        f'<figure class="flow sequence"><figcaption>{escape(title)}</figcaption>'
        f'<div>{content}</div><p>{escape(description)}</p></figure>'
    )
