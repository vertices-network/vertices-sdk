"""Accessible diagrams. Each column is one stage, stacked items are parallel."""
from html import escape

# Label, then consecutive groups of related inputs or outputs.
DIAGRAMS = {
    'index:how-verification-works': ('From sensor to verifier', 'Payload|Metadata URI', 'Canonical leaf', 'Merkle root', 'Signed header'),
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
    'batch-anchor:cut-over-a-device': ('One-way registry transition', 'Epoch 0', 'Activate epoch', 'Batches only', 'Higher epoch'),
    'batch-anchor:handle-pending-and-orphaned-events': ('Track settlement separately', 'Pending event', 'Canonical → confirm|Orphaned → reconcile'),
    'base-sepolia:independent-verification': ('Event and evidence comparison', 'Event key|Singleton proof', 'Check signature', 'Compare commitment'),
    'observation-flow:publishing-sequence': ('The publisher sends a commitment', 'Device proof', 'EVM submitter', 'Base registry', 'Event'),
    'merkle:size-a-proof': ('Path storage', '0–8 siblings', '48 bytes each', '0–384 raw bytes'),
}

# Native layouts for the three Mermaid blocks in the GitHub guides.
FLOWS = {
    'hybrid': ('Rebuild the root for reading 3', 'H(3) + H(4)', 'H(1–2) + H(3–4)', 'H(1–4) + H(5)', 'Compare root'),
    'observation-flow': ('Single-reading publication', 'Sensor bytes|URI bytes', 'Signed proof', 'Off-chain archive|Base commitment', 'Verifier'),
}

def diagram(spec):
    title, *groups = spec
    stages = ''.join('<li>' + ''.join(f'<span>{escape(item)}</span>' for item in group.split('|')) + '</li>' for group in groups)
    return f'<figure class="flow"><figcaption>{escape(title)}</figcaption><ol>{stages}</ol></figure>'


def sequence():
    """Show who speaks to whom, separating enrollment from the gateway."""
    actors = ['Device', 'Publisher', 'Registry', 'Verifier']
    events = [
        (0, 1, 'Signed evidence'),
        (1, 2, 'Commit digest'),
        (2, 3, 'Batch event'),
        (1, 3, 'Proof, payload and URI'),
    ]
    content = ''.join(f'<b>{actor}</b>' for actor in actors)
    for row, (start, end, label) in enumerate(events, 2):
        content += f'<span style="grid-area:{row}/{start+1}/{row+1}/{end+2}">{label}</span>'
    return (
        '<figure class="flow sequence"><figcaption>One anchor, many disclosures</figcaption>'
        f'<div>{content}</div><p>The verifier checks the proof with independently pinned keys '
        'and compares the evidence digest against the event.</p></figure>'
    )
