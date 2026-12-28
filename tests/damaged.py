"""Damaged scene files: the viewer must never crash, and must not accept what it should refuse.
usage: python tests/damaged.py path/to/uhud-viewer [count]"""
import io, os, random, struct, subprocess, sys, tempfile, zipfile, json
exe, count = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[2].isdigit() else 1500
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
good = open(os.path.join(root, 'samples', 'room.uhud'), 'rb').read()
z = zipfile.ZipFile(io.BytesIO(good)); entries = {n: z.read(n) for n in z.namelist()}

def pack(e, method=zipfile.ZIP_DEFLATED):
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w', method) as w:
        for n, d in e.items(): w.writestr(n, d)
    return b.getvalue()

tmp = tempfile.mkdtemp(); path = os.path.join(tmp, 'x.uhud'); crashes = []; accepted = []
def run(data):
    with open(path, 'wb') as f: f.write(data)
    r = subprocess.run([exe, '--check', path], capture_output=True, timeout=30)
    if r.returncode not in (0, 1) or b'panicked' in r.stderr: crashes.append((r.returncode, r.stderr[-300:]))
    return r.returncode == 0

def edit(name, fn):
    e = dict(entries); d = json.loads(e[name]); fn(d); e[name] = json.dumps(d).encode(); return pack(e)
mesh = sorted(n for n in entries if n.startswith('meshes/'))[0]
def mesh_edit(fn): e = dict(entries); e[mesh] = fn(bytearray(e[mesh])); return pack(e)
def put(b, at, v): b[at:at+4] = struct.pack('<I', v); return bytes(b)
must_refuse = {
    'empty': b'', 'text': b'hello' * 100, 'half': good[:len(good)//2],
    'no manifest': pack({k: v for k, v in entries.items() if k != 'manifest.json'}),
    'no mesh': pack({k: v for k, v in entries.items() if k != mesh}),
    'format': edit('manifest.json', lambda d: d.update(format='x')),
    'version': edit('manifest.json', lambda d: d.update(version=2)),
    'count': edit('manifest.json', lambda d: d.update(objects=1)),
    'units': edit('manifest.json', lambda d: d.update(units='m')),
    'no camera': edit('scene.json', lambda d: d.update(cameras=[])),
    'camera lens': edit('scene.json', lambda d: d['cameras'][0].update(f=-1)),
    'colour': edit('scene.json', lambda d: d['objects'][0].update(color=[2, 0, 0])),
    'same name': edit('scene.json', lambda d: d['objects'][1].update(name=d['objects'][0]['name'])),
    'position': edit('scene.json', lambda d: d['objects'][0].update(position=[0, 0])),
    'angle': edit('scene.json', lambda d: d['objects'][0].update(smooth_angle=400)),
    'group empty': edit('scene.json', lambda d: d['objects'][0].update(group='')),
    'group slash': edit('scene.json', lambda d: d['objects'][0].update(group='a//b')),
    'group space': edit('scene.json', lambda d: d['objects'][0].update(group='a b')),
    'group number': edit('scene.json', lambda d: d['objects'][0].update(group=3)),
    'deep json': pack(dict(entries, **{'scene.json': b'[' * 100000})),
    'magic': mesh_edit(lambda b: b'XXXX' + bytes(b[4:])),
    'huge counts': mesh_edit(lambda b: put(b, 8, 0xFFFFFFFF)),
    'bad index': mesh_edit(lambda b: put(b, len(b)-4, 10**6)),
    'open surface': mesh_edit(lambda b: put(b, len(b)-4, (struct.unpack_from('<I', b, len(b)-4)[0] + 1) % struct.unpack_from('<I', b, 8)[0])),
    'nan': mesh_edit(lambda b: put(b, 20, 0x7FC00000)),
}
# malformed colours: a painted sample, one fault each
painted = zipfile.ZipFile(os.path.join(root, 'samples', 'paint_a.uhud'))
painted = {n: painted.read(n) for n in painted.namelist()}

def paint_edit(fn):
    e = dict(painted); d = json.loads(e['scene.json'])
    fn(next(o['paint'] for o in d['objects'] if o['name'] == 'steps')['base']); e['scene.json'] = json.dumps(d).encode(); return pack(e)
for what, fn in {
        'paint type': lambda f: f.update(type='conic'), 'paint one stop': lambda f: f.update(stops=f['stops'][:1]),
        'paint nine stops': lambda f: f.update(stops=f['stops'] + f['stops'][-1:]), 'paint order': lambda f: f['stops'].reverse(),
        'paint position': lambda f: f['stops'][0].__setitem__(0, -1), 'paint colour': lambda f: f['stops'][0].__setitem__(1, [2, 0, 0]),
        'paint no from': lambda f: f.pop('from'), 'paint radius': lambda f: f.update(type='radial', center=[0, 0, 0], radius=0),
        'paint text': lambda f: f['stops'][0].__setitem__(1, 'red')}.items():
    must_refuse[what] = paint_edit(fn)
e = dict(painted); d = json.loads(e['scene.json']); d['objects'][0]['paint']['middle'] = d['objects'][0]['paint']['base']
must_refuse['paint side name'] = pack(dict(e, **{'scene.json': json.dumps(d).encode()}))
# malformed materials
shiny = zipfile.ZipFile(os.path.join(root, 'samples', 'materials.uhud'))
shiny = {n: shiny.read(n) for n in shiny.namelist()}
for what, fn in {'paint mat range': lambda m: m.update(metallic=2), 'paint mat text': lambda m: m.update(roughness='x'),
                 'paint mat ior': lambda m: m.update(ior=0.5), 'paint mat missing': lambda m: m.pop('coat'),
                 'paint mat extra': lambda m: m.update(sheen=1), 'paint mat glow': lambda m: m.update(emission_color=[2, 0, 0])}.items():
    d = json.loads(shiny['scene.json']); fn(next(o['material'] for o in d['objects'] if o['name'] == 'steel'))
    must_refuse[what] = pack(dict(shiny, **{'scene.json': json.dumps(d).encode()}))
if not run(pack(shiny)): raise SystemExit('the material sample is refused')
if not run(pack(painted)): raise SystemExit('the painted sample is refused')
if '--cases' in sys.argv:                                       # keep them on disk for the other two readers
    os.makedirs('cases', exist_ok=True)
    for n, data in must_refuse.items():
        if n.startswith('paint'): open('cases/%s.uhud' % n.replace(' ', '_'), 'wb').write(data)
failures = [n for n, d in must_refuse.items() if run(d)]
for n, d in (('good', good), ('stored', pack(entries, zipfile.ZIP_STORED))):
    if not run(d): failures.append('refused ' + n)
rng = random.Random(1); harmless = 0
for i in range(count):
    d = bytearray(good)
    if i % 4 == 0: d = d[:rng.randrange(len(d))]
    else:
        for _ in range(rng.choice((1, 1, 2, 8))): d[rng.randrange(len(d))] ^= 1 << rng.randrange(8)
    harmless += run(bytes(d))
print("fixed cases %d | damaged files %d, still accepted %d | wrong %s | crashes %d" % (len(must_refuse) + 2, count, harmless, failures, len(crashes)))
for c in crashes[:3]: print(c)
sys.exit(bool(failures or crashes))
