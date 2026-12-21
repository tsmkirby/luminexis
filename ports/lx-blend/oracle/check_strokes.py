"""Compare the shipped raster captures and check the single-worker reference."""
from pathlib import Path
import struct
import sys


def records(path, kind):
    with path.open("rb") as file:
        def words(count):
            return struct.unpack(f"<{count}i", file.read(4 * count))

        assert file.read(4) == (b"LXP1" if kind == "path" else b"LXB1")
        image_size = words(2)
        shapes, rois, transforms = words(3)
        for transform in range(transforms):
            for shape in range(shapes):
                point_count, = words(1)
                points = words(point_count * (9 if kind == "path" else 11))
                for region in range(-1, rois):
                    bounds = words(4 if region < 0 else 5)
                    _, _, width, height = bounds[:4]
                    plane = file.read(width * height * 4)
                    assert len(plane) == width * height * 4
                    yield (image_size, transform, shape, region, points, bounds), plane
        assert not file.read()


def compare(kind, one, other):
    counts = {"full": [0, 0], "ROI": [0, 0]}
    for (one_key, one_bits), (other_key, other_bits) in zip(
        records(one, kind), records(other, kind), strict=True
    ):
        assert one_key == other_key
        if one_bits != other_bits:
            changed = counts["full" if one_key[3] < 0 else "ROI"]
            changed[0] += 1
            changed[1] += sum(
                a != b
                for a, b in zip(
                    struct.iter_unpack("<I", one_bits),
                    struct.iter_unpack("<I", other_bits),
                    strict=True,
                )
            )
    return counts


root = Path(sys.argv[1])
for kind in ("path", "brush"):
    one = root / f"{kind}-1.bin"
    repeat = compare(kind, one, root / f"{kind}-repeat.bin")
    assert repeat == {"full": [0, 0], "ROI": [0, 0]}, (kind, repeat)
    print(f"{kind}: eight-worker differences (cases, samples):", compare(kind, one, root / f"{kind}-8.bin"))
