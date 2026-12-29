"""The add-on's reader alone (no Blender needed): the sample opens, damaged files are refused cleanly."""
import io, os, random, sys, tempfile, zipfile
here = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, os.path.join(here, 'uhud_blender'))
import reader
good = open(os.path.join(here, '..', 'samples', 'room.uhud'), 'rb').read()
data = reader.read(io.BytesIO(good)); assert len(data['objects']) == 51 and data['recipe']
rng = random.Random(1); refused = 0; accepted = 0
path = os.path.join(tempfile.mkdtemp(), 'x.uhud')
for i in range(int(sys.argv[1]) if len(sys.argv) > 1 else 600):
    d = bytearray(good)
    if i % 4 == 0: d = d[:rng.randrange(len(d))]
    else:
        for _ in range(rng.choice((1, 2, 8))): d[rng.randrange(len(d))] ^= 1 << rng.randrange(8)
    with open(path, 'wb') as f: f.write(d)
    try: reader.read(path); accepted += 1
    except reader.BadFile: refused += 1           # any other exception fails the test
painted = reader.read(os.path.join(here, '..', 'samples', 'colors.uhud'))['objects']
assert sum(1 for o in painted if o['paint']) == 14
assert [reader.side_of(n) for n in ((0, 0, 1), (0, 0, -1), (0, -1, 0), (0, 1, 0), (-1, 0, 0), (1, 0, 0), (1, 0, 1), (1, -1, 0))] == [1, 2, 3, 4, 5, 6, 1, 3]
made = reader.read(os.path.join(here, '..', 'samples', 'materials.uhud'))['objects']
assert sum(1 for o in made if o['material']) == 23
for name in ('lit_cine', 'lit_night'):
    assert reader.read(os.path.join(here, '..', 'samples', name + '.uhud'))['lighting']['lights']
assert data['lighting'] is None
print("reader: sample ok | damaged refused %d, harmless %d" % (refused, accepted))
