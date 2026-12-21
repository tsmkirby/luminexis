# SPDX-License-Identifier: LGPL-2.1-or-later
"""Generate PEF fixtures under target/p485 and compare at 1 and 8 workers.

Run from the repository root with the archive and release compare_image built.
"""

import os
from hashlib import sha256
from pathlib import Path
from struct import pack, unpack
from subprocess import run


def shorts(*values, order='<'):
    return pack(f'{order}{len(values)}H', *values)


def longs(*values, order='<'):
    return pack(f'{order}{len(values)}I', *values)


def ifd(tags, offset, order='<', next_ifd=0):
    directory = bytearray(shorts(len(tags), order=order))
    payload = bytearray()
    for tag, (kind, data) in sorted(tags.items()):
        count = len(data) // {2: 1, 3: 2, 4: 4, 7: 1}[kind]
        directory += shorts(tag, kind, order=order) + longs(count, order=order)
        if len(data) <= 4:
            directory += data.ljust(4, b'\0')
        else:
            directory += longs(offset + 6 + 12 * len(tags) + len(payload), order=order)
            payload += data
    return directory + longs(next_ifd, order=order) + payload


def pef(strips, *, width=32, height=3, bps=12, compression=65535,
        make=b'PENTAX Corporation', model=b'PENTAX *ist DL', photo=None,
        strip_height=None, override=None, metadata=None, maker=None,
        order='<', second_ifd=False):
    offsets = [2048 + 2048 * i for i in range(len(strips))]
    tags = {
        256: (4, longs(width, order=order)),
        257: (4, longs(height, order=order)),
        258: (3, shorts(bps, order=order)),
        259: (3, shorts(compression, order=order)),
        271: (2, make + b'\0'),
        272: (2, model + b'\0'),
        273: (4, longs(*offsets, order=order)),
        278: (4, longs(height if strip_height is None else strip_height, order=order)),
        279: (4, longs(*(len(strip) for strip in strips), order=order)),
    }
    if photo is not None:
        tags[262] = (3, shorts(photo, order=order))
    tags.update(metadata or {})
    if maker:
        prefix, note_order, entries = maker
        marker = b'II' if note_order == '<' else b'MM'
        if prefix == 'aoc':
            # AOC offsets are relative to TIFF; place the single external entry last.
            note_start = 8 + 6 + 12 * (len(tags) + 1)
            note_start += sum(len(data) for _, data in tags.values() if len(data) > 4)
            note = b'AOC\0' + marker + ifd(entries, note_start + 6, note_order)
            tags[37500] = (7, note)
        else:
            tags[37500] = (7, b'PENTAX\0\0' + marker + ifd(entries, 10, note_order))
    tags.update(override or {})
    tags = {tag: entry for tag, entry in tags.items() if entry is not None}
    marker = b'II' if order == '<' else b'MM'
    data = bytearray(marker + shorts(42, order=order) + longs(8, order=order))
    data += ifd(tags, 8, order, 1024 if second_ifd else 0)
    if second_ifd:
        misleading = {256: (4, longs(9999, order=order)), 273: (4, longs(0, order=order))}
        data = data.ljust(1024, b'\0') + ifd(misleading, 1024, order)
    for offset, strip in zip(offsets, strips):
        assert len(data) <= offset
        data = data.ljust(offset, b'\0') + strip
    return data


def msb(bits):
    bits = bits.ljust((len(bits) + 7) // 8 * 8, '0')
    return bytes(int(bits[i:i + 8], 2) for i in range(0, len(bits), 8))


def packed(samples, bits):
    return msb(''.join(f'{value:0{bits}b}' for value in samples))


def encode(differences, lengths, values):
    codes = {}
    code = 0
    for length, count in enumerate(lengths, 1):
        for value in values[:count]:
            codes[value] = f'{code:0{length}b}'
            code += 1
        values = values[count:]
        code *= 2
    bits = ''
    for diff in differences:
        width = abs(diff).bit_length()
        bits += codes[width]
        if width:
            encoded = diff if diff > 0 else diff + (1 << width) - 1
            bits += f'{encoded:0{width}b}'
    return msb(bits).ljust(4, b'\0')


LEGACY_COUNTS = (0, 2, 3, 1, 1, 1, 1, 1, 1, 2)
LEGACY_VALUES = (3, 4, 2, 5, 1, 6, 0, 7, 8, 9, 10, 11, 12)


def modern(words, lengths, order='<', depth=None):
    return (shorts(len(words) - 12 if depth is None else depth, order=order) + bytes(12)
            + shorts(*words, order=order) + bytes(lengths))


def fixtures():
    raw_error = 'decode_raw'
    legacy = encode(([8, 4, -2, 0] * 8 + [32, 16, 0, -4] * 8 + [0] * 32),
                    LEGACY_COUNTS, LEGACY_VALUES)
    legacy_pixels = tuple([v for i in range(8) for v in (8 + 6*i, 4 + 4*i, 6 + 6*i, 4 + 4*i)]
                          + [v for i in range(8) for v in (32 + 32*i, 16 + 12*i, 32 + 32*i, 12 + 12*i)]
                          + [8, 4] * 16)
    yield 'legacy-first-ifd', pef([legacy], second_ifd=True), legacy_pixels, {}

    for depth in range(12, 16):
        # Swapped pairs share shifted words. Index 0 has a 12-bit prefix.
        words = [4095] + [((i - 1) // 2) << 8 for i in range(1, depth)]
        values = tuple(i for odd in range(1, depth, 2) for i in (odd + 1, odd) if i < depth) + (0,)
        lengths = [12] + [4] * (depth - 1)
        size = min(14, depth - 1)
        delta = 1 << (size - 1)
        order = '>' if depth % 2 == 0 else '<'
        entries = {0x220: (7, modern(words, lengths, order=order)),
                   0x200: (3, shorts(33, 34, 35, 36, order=order)),
                   0x201: (4, longs(301, 401, 800, 701, order=order))}
        cases = [(b'RICOH IMAGING COMPANY, LTD.', b'PENTAX K-S1', '20,3'),
                 (b'PENTAX', b'PENTAX K-r', '20,3'),
                 (b'SAMSUNG TECHWIN', b'GX-1L', '32,3'),
                 (b'PENTAX Corporation', b'PENTAX *ist DL', '32,3')]
        make, model, crop = cases[depth - 12]
        width = 64 if depth == 13 else 32
        compressed = encode([delta, delta, -1, 0] + [0] * (width * 3 - 4),
                            (0, 0, 0, depth - 1, 0, 0, 0, 0, 0, 0, 0, 1), values)
        pixels = (delta, delta) + (delta - 1, delta) * (width // 2 - 1)
        pixels += (0,) * width + (delta, delta) * (width // 2)
        checks = {'dimensions': crop, 'is_cfa': str(int(depth != 12)), 'iso_speed': '640',
                  'black_level_separate': '2,2:33,34,35,36,',
                  'white_balance_bits': ','.join(map(str, unpack('<4I', pack('<4f', 301, 401, 701, 0)))) + ','}
        yield f'modern-depth-{depth}', pef(
            [compressed], width=width, make=make, model=model,
            photo=34892 if depth == 12 else 32803,
            metadata={34855: (3, shorts(640))},
            maker=('aoc' if depth == 14 else 'pentax', order, entries),
        ), pixels, checks

    for bits in range(1, 17):
        samples = tuple((i * 379 + 1) & ((1 << bits) - 1) for i in range(96))
        order = '>' if bits % 2 else '<'
        yield f'packed-{bits:02}', pef(
            [packed(samples[:64], bits), packed(samples[64:], bits)], strip_height=2,
            bps=14 if bits == 14 else 12, compression=32773 if bits % 2 else 1,
            order=order, photo=34892, metadata={0x220: (3, shorts(1, order=order))},
        ), samples, {'is_cfa': '1'}

    samples = tuple(range(96))
    yield 'mixed-strip-depths', pef(
        [packed(samples[:64], 12), packed(samples[64:], 16)],
        strip_height=2, compression=32773, bps=14,
    ), samples, {}
    boundary = encode([4095] * 32 + [15, 0], LEGACY_COUNTS, LEGACY_VALUES)
    boundary_pixels = tuple((i // 2 + 1) * 4095 for i in range(32)) + (65535, 65520)
    yield 'predictor-maximum', pef([boundary], width=34, height=1), boundary_pixels, {}

    for name, kwargs, stage in (
        ('unsupported-compression', {'compression': 7}, raw_error),
        ('unknown-make', {'make': b'Pentax'}, 'dispatch'),
        ('unknown-model', {'model': b'Unlisted'}, 'check_support'),
        ('strict-no-samples', {'make': b'SAMSUNG TECHWIN', 'model': b'GX-1S'}, 'check_support'),
        ('odd-width', {'width': 31}, raw_error),
        ('zero-height', {'height': 0}, raw_error),
        ('zero-width', {'width': 0}, raw_error),
        ('excess-width', {'width': 8386}, raw_error),
        ('excess-height', {'height': 6209}, raw_error),
        ('missing-strip', {'override': {273: None}}, raw_error),
        ('missing-compression', {'override': {259: None}}, raw_error),
        ('multiple-strips', {'override': {273: (4, longs(2048, 2048))}}, raw_error),
        ('mismatched-counts', {'override': {279: (4, longs(8, 8))}}, raw_error),
        ('out-of-file-strip', {'override': {273: (4, longs(1048576))}}, raw_error),
        ('table-wrong-type', {'metadata': {0x220: (3, shorts(1))}}, raw_error),
        ('table-excess-depth', {'metadata': {0x220: (7, shorts(4))}}, raw_error),
        ('table-short-header', {'metadata': {0x220: (7, shorts(0))}}, raw_error),
        ('table-short-words', {'metadata': {0x220: (7, bytes(20))}}, raw_error),
        ('table-short-lengths', {'metadata': {0x220: (7, bytes(38))}}, raw_error),
        ('table-zero-length', {'metadata': {0x220: (7, modern([0]*12, [0]*12))}}, raw_error),
        ('table-excess-length', {'metadata': {0x220: (7, modern([0]*12, [13]*12))}}, raw_error),
        ('table-oversubscribed', {'metadata': {0x220: (7, modern([0]*12, [2]*12))}}, raw_error),
        ('packed-invalid-bps', {'compression': 1, 'bps': 16}, raw_error),
        ('packed-invalid-rows', {'compression': 1, 'strip_height': 0}, raw_error),
        ('packed-invalid-strip-count', {'compression': 1, 'strip_height': 2}, raw_error),
        ('packed-invalid-width', {'compression': 1, 'width': 5633}, raw_error),
        ('packed-invalid-height', {'compression': 1, 'height': 3721}, raw_error),
        ('packed-empty', {'compression': 1, 'override': {279: (4, longs(0))}}, raw_error),
        ('packed-one-byte', {'compression': 1, 'override': {279: (4, longs(1))}}, raw_error),
        ('bad-iso-type', {'metadata': {34855: (2, b'q\0')}}, 'decode_metadata'),
        ('bad-black-type', {'metadata': {0x200: (2, b'abc\0')}}, 'decode_metadata'),
        ('bad-wb-type', {'metadata': {0x201: (2, b'abc\0')}}, 'decode_metadata'),
    ):
        yield name, pef([legacy], **kwargs), stage, {}

    yield 'ignored-metadata-counts', pef([legacy], metadata={
        0x200: (2, b'ab\0'), 0x201: (2, b'ab\0'),
    }), legacy_pixels, {}
    yield 'packed-over-16-bits', pef([bytes(5)], compression=1, width=2, height=1), raw_error, {}
    yield 'packed-non-byte-row', pef([bytes(4)], compression=1, width=3, height=1), raw_error, {}
    yield 'short-entropy', pef([bytes(3)]), raw_error, {}
    yield 'truncated-entropy', pef([bytes(4)], width=1024), raw_error, {}
    yield 'invalid-prefix', pef([b'\xff' * 4]), raw_error, {}
    yield 'predictor-negative', pef([encode([-1], LEGACY_COUNTS, LEGACY_VALUES)]), raw_error, {}
    yield 'predictor-overflow', pef([encode([4095] * 34, LEGACY_COUNTS, LEGACY_VALUES)], width=34), raw_error, {}


def verify():
    crate = Path('ports/lx-rawspeed').resolve()
    target = crate / 'target'
    work = target / 'p485/pef-synthetic'
    work.mkdir(parents=True, exist_ok=True)
    archive = target / 'p485/archive_dump.exe'
    compare = target / 'release/examples/compare_image.exe'
    cameras = crate / 'data/cameras.xml'
    count = 0
    for name, data, expected, metadata in fixtures():
        raw = work / f'{name}.pef'
        raw.write_bytes(data)
        first = None
        for workers in ('1', '8'):
            env = dict(os.environ, OMP_NUM_THREADS=workers, LX_THREADS=workers)
            native = work / f'{name}-{workers}.archive.lxrs'
            rust = work / f'{name}-{workers}.rust.lxrs'
            result = run([archive, cameras, raw, native], env=env, capture_output=True, timeout=600)
            assert result.returncode in (0, 4), (name, result.returncode, result.stderr)
            run([compare, raw, native, rust], env=env, check=True, timeout=600)
            dumps = [path.read_bytes() for path in (native, rust)]
            for dump in dumps:
                header, _, pixels = dump.partition(b'\n\n')
                lines = header.decode('ascii').splitlines()
                fields = dict(line.split('=', 1) for line in lines[1:] if '=' in line)
                if isinstance(expected, str):
                    assert (fields['status'], fields['stage'], fields['kind']) == (
                        'error', expected, 'RawDecoder'), (name, fields)
                else:
                    assert fields['status'] == 'ok', (name, fields)
                    assert pixels == shorts(*expected), (name, 'unexpected synthetic pixels')
                    for key, value in metadata.items():
                        assert fields[key] == value, (name, key, fields[key], value)
            hashes = [sha256(dump).hexdigest() for dump in dumps]
            if first is None:
                first = hashes
            else:
                assert hashes == first, (name, 'worker count changed a dump')
        assert raw.read_bytes() == data, (name, 'fixture changed')
        count += 1
        print(f'{name} PASS', flush=True)
    print(f'{count} PEF cases matched at 1 and 8 workers')


if __name__ == '__main__':
    verify()
