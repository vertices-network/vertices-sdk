"""Rebuild unsigned batch fixtures using only the Python standard library."""
from hashlib import sha384
from pathlib import Path


def digest(data):
    return sha384(data).digest()


def head(major, value):
    if value < 24:
        return bytes([major * 32 + value])
    for additional, width in enumerate((1, 2, 4, 8), 24):
        if value < 1 << (width * 8):
            return bytes([major * 32 + additional]) + value.to_bytes(width, 'big')
    raise ValueError(value)


def encode(item):
    if isinstance(item, int):
        return head(0, item)
    if isinstance(item, bytes):
        return head(2, len(item)) + item
    return head(4, len(item)) + b''.join(map(encode, item))


def root(leaves):
    if len(leaves) == 1:
        return digest(b'\x00' + leaves[0])
    split = 1 << ((len(leaves) - 1).bit_length() - 1)
    return digest(b'\x01' + root(leaves[:split]) + root(leaves[split:]))


if __name__ == "__main__":
    device = bytes(range(16))
    keys = digest(encode([b'vertices.network/keys', 1, b'\x11' * 32, b'\x22' * 1952]))
    leaves = [encode([b'vertices.network/leaf', device, i + 1, 1725000000 + i,
                      1, 1, digest(bytes([i])), digest(b'ipfs://batch')]) for i in range(256)]
    for n in (1, 5, 256):
        header = encode([b'vertices.network/batch', 1, 1, device, 7, keys, 1, n, root(leaves[:n])])
        Path(__file__).with_name(f'{n}.hex').write_text(leaves[n-1].hex() + '\n' + header.hex() + '\n')
