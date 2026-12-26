"""Makes a short film play many times in a row without growing much.

Browsers hold a frame for a moment whenever a film starts over. An MP4 lists its frames
in an index, and that index may name the same frames again and again. The film then only
starts over after the last of these repetitions.
"""
import struct

PARENTS = {b"moov", b"trak", b"mdia", b"minf", b"stbl"}


def boxes(data):
    while data:
        size, name = struct.unpack(">I4s", data[:8])
        yield name, data[8:size]
        data = data[size:]


def box(name, body):
    return struct.pack(">I4s", len(body)+8, name)+body


def numbers(*values):
    return struct.pack(f">{len(values)}I", *values)


def longer(body, at, times):
    """The box with the duration at this position multiplied."""
    return body[:at]+numbers(struct.unpack_from(">I", body, at)[0]*times)+body[at+4:]


def repeat(film, times):
    """A film from FFmpeg with one keyframe, no B-frames and no sound, `times` in a row."""
    parts = dict(boxes(film))

    def index(name, body, start):
        head = body[:4]
        if name in PARENTS:
            body = b"".join(index(*part, start) for part in boxes(body) if part[0] not in (b"edts", b"udta"))
        elif name in (b"mvhd", b"mdhd"):
            body = longer(body, 16, times)
        elif name == b"tkhd":
            body = longer(body, 20, times)
        elif name == b"stts":
            entries, frames, duration = struct.unpack(">3I", body[4:])
            assert entries == 1, "every frame has to last equally long"
            body = head+numbers(1, frames*times, duration)
        elif name == b"stsz":
            frames, = struct.unpack_from(">I", body, 8)
            body = body[:8]+numbers(frames*times)+body[12:]*times
        elif name == b"stss":
            assert body[4:] == numbers(1, 1), "the film has to have one keyframe"
            body = head+numbers(times, *(1+i*frame_count for i in range(times)))
        elif name == b"stsc":
            body = head+numbers(1, 1, frame_count, 1)
        elif name == b"stco":
            body = head+numbers(times, *[start]*times)
        assert name != b"ctts", "the film must not have B-frames"
        return box(name, body)

    frame_count = struct.unpack_from(">I", film, film.index(b"stsz")+12)[0]
    kind, data = box(b"ftyp", parts[b"ftyp"]), box(b"mdat", parts[b"mdat"])
    start = len(kind)+len(index(b"moov", parts[b"moov"], 0))+8
    return kind+index(b"moov", parts[b"moov"], start)+data
