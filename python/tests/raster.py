"""A single 16 by 16 little-endian float tile. The north-west pixel holds zero."""

from struct import pack


def fixture() -> bytes:
    fields = [
        (256, 4, 16),
        (257, 4, 16),
        (258, 3, 32),
        (259, 3, 1),
        (262, 3, 1),
        (277, 3, 1),
        (284, 3, 2),
        (322, 4, 16),
        (323, 4, 16),
        (324, 4, 170),
        (325, 4, 1024),
        (339, 3, 3),
        (274, 3, 1),
    ]
    entries = b"".join(pack("<HHII", tag, kind, 1, value) for tag, kind, value in sorted(fields))
    header = b"II" + pack("<HIH", 42, 8, len(fields)) + entries + pack("<I", 0)
    assert len(header) == 170
    return header + pack("<256f", *range(256))
