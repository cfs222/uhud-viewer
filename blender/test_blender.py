"""Run inside Blender:  blender -b --factory-startup --python-exit-code 1 -P test_blender.py -- ADDON.zip OUTDIR"""
import gzip, io, json, math, os, sys, zipfile
import bpy
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Vector

addon_zip, out = sys.argv[sys.argv.index('--') + 1:][:2]
here = os.path.dirname(os.path.abspath(__file__)); root = os.path.dirname(here)
os.makedirs(out, exist_ok=True)
bpy.ops.preferences.addon_install(filepath=os.path.abspath(addon_zip))
bpy.ops.preferences.addon_enable(module='uhud_blender')
import uhud_blender
from uhud_blender import reader

sample = os.path.join(root, 'samples', 'room.uhud')
source = reader.read(sample)
failures = []


def check(ok, what):
    if not ok:
        failures.append(what)
        print('FAIL', what)


def opened(path, **options):
    before = set(bpy.data.scenes)
    result = bpy.ops.import_scene.uhud(filepath=path, **options)
    check(result == {'FINISHED'}, 'import failed: ' + path)
    (scene,) = set(bpy.data.scenes) - before
    scene.view_layers[0].update()
    return scene


def variant(name, change):
    path = os.path.join(out, name + '.uhud')
    with zipfile.ZipFile(sample) as a, zipfile.ZipFile(path, 'w') as b:
        for item in a.namelist():
            data = a.read(item)
            if item == 'scene.json':
                doc = json.loads(data); change(doc); data = json.dumps(doc).encode()
            b.writestr(item, data)
    return path


# 1. geometry and normals
scene = opened(sample)
meshes = [o for o in scene.objects if o.type == 'MESH']
check(len(meshes) == len(source['objects']), 'object count')
worst_point = worst_angle = 0.0
bent = corners = 0
for o in source['objects']:
    (obj,) = [m for m in meshes if m['uhud_name'] == o['name']]
    points, faces = source['meshes'][o['mesh']]
    check(len(obj.data.vertices) == len(points) and len(obj.data.polygons) == len(faces), 'counts of ' + o['name'])
    for v, p in zip(obj.data.vertices, points):
        world = obj.matrix_basis @ v.co          # no parents: basis = world, and never stale
        worst_point = max(worst_point, max(abs(world[k]*1000 - p[k] - o['position'][k]) for k in range(3)))
    check(all(tuple(poly.vertices) == tuple(f) for poly, f in zip(obj.data.polygons, faces)), 'faces of ' + o['name'])
    expected = uhud_blender.corner_normals(points, faces, o['smooth_angle'])
    obj.data.calc_normals_split()
    for loop, e in zip(obj.data.loops, expected):
        angle = math.degrees(loop.normal.angle(Vector(e), 0.0))
        worst_angle = max(worst_angle, angle)
        bent += angle > 1.0
        corners += 1
print('points: worst %.5f mm | normals: worst %.3f deg, %d of %d corners over 1 deg' % (worst_point, worst_angle, bent, corners))
check(worst_point < 0.005, 'points moved')
check(bent <= corners*0.001, 'normals differ')
check(any(t.name.endswith('.parts.cfs.json') for t in bpy.data.texts), 'recipe text')


# 1b. groups -> nested collections
def check_groups(scene, path, label):
    objects = reader.read(path)['objects']
    (top,) = scene.collection.children
    found = {}

    def walk(collection, group):
        for obj in collection.objects:
            if obj.type == 'MESH':
                found[obj['uhud_name']] = group
        for child in collection.children:
            full = child['uhud_group']
            check(full.rpartition('/')[0] == group, label + ': wrong parent of ' + full)
            walk(child, full)

    walk(top, '')
    expected = {o['name']: o['group'] or '' for o in objects}
    check(found == expected, label + ': objects are in the wrong collections')
    print('groups %-8s %d objects in %d collections' % (label, len(found), len({g for g in expected.values() if g})))


def regroup(paths):
    def change(d):
        for i, o in enumerate(d['objects']):
            o.pop('group', None)
            if paths[i % len(paths)]:
                o['group'] = paths[i % len(paths)]
    return change


check_groups(scene, sample, 'room')
check(any(c.name.startswith('sofas') for c in bpy.data.collections), 'no sofas collection')
for label, paths in (('repeated', ['a/legs', 'b/legs', None, 'أثاث/أريكة', 'd/e/f/g']), ('none', [None])):
    path = variant(label, regroup(paths))
    check_groups(opened(path), path, label)


# 2. camera: Blender's own projection against the file's formulas
def projected(scene, p):
    s = world_to_camera_view(scene, scene.camera, Vector(p)*0.001)
    return s.x*scene.render.resolution_x, (1 - s.y)*scene.render.resolution_y


def formula(c, p):
    if c['type'] == 'side':
        return c['origin'][0] + p[0]*c['ppm'], c['origin'][1] - p[2]*c['ppm']
    q = [a - b for a, b in zip(p, c['position'])]
    dot = lambda v: sum(a*b for a, b in zip(q, v))
    d = dot(c['forward'])
    return c['cx'] + c['f']*dot(c['right'])/d, c['cy'] - c['f']*dot(c['up'])/d


lo, hi = source['lo'], source['hi']
points = [[(lo if i >> k & 1 else hi)[k]*0.7 + (lo[k] + hi[k])*0.15 for k in range(3)] for i in range(8)]
cameras = {
    'file': None,
    'rolled': dict(type='perspective', size=[1600, 900], position=[-900, -3000, 1900], rotation=[72, -8, 21], fov=64,
                   principal=[610, 530]),
    'portrait': dict(type='perspective', size=[800, 1400], position=[500, -2500, 1500], rotation=[95, -5, -10], f=900,
                     principal=[350, 820]),
    'side': dict(type='side', size=[1200, 700], px_per_mm=0.21, origin=[560, 610]),
    'side_tall': dict(type='side', size=[600, 1000], px_per_mm=0.3, origin=[300, 800]),
}
for name, camera in cameras.items():
    path = sample if camera is None else variant(name, lambda d: d.update(cameras=[camera]))
    s = opened(path)
    c = reader.read(path)['camera']
    worst = 0.0
    for p in points:
        if c['type'] == 'perspective' and sum((a - b)*f for a, b, f in zip(p, c['position'], c['forward'])) < 100:
            continue
        a, b = projected(s, p), formula(c, p)
        worst = max(worst, abs(a[0] - b[0]), abs(a[1] - b[1]))
    print('camera %-9s worst %.4f px' % (name, worst))
    check(worst < 0.1, 'camera ' + name)


# 3. pictures (Cycles, because it renders without a graphics card; the materials are unlit)
def render(scene, name, width, height, samples=16):
    scene.render.engine = 'CYCLES'
    scene.cycles.device = 'CPU'
    scene.cycles.samples = samples
    scene.cycles.use_denoising = False
    scene.cycles.filter_width = 1.0
    scene.cycles.use_adaptive_sampling = False
    scene.render.resolution_x, scene.render.resolution_y = width, height
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGB'
    scene.render.filepath = os.path.join(out, name + '.png')
    bpy.ops.render.render(write_still=True, scene=scene.name)
    image = bpy.data.images.load(scene.render.filepath)
    image.colorspace_settings.name = 'Non-Color'          # the stored numbers, unconverted
    flat = list(image.pixels)
    return [[round(flat[4*((height - 1 - y)*width + x) + k]*255) for x in range(width) for k in range(3)]
            for y in range(height)]


rows = render(opened(sample), 'room', 620, 387)
raw = gzip.decompress(open(os.path.join(root, 'tests', 'reference.ppm.gz'), 'rb').read())
reference = raw[raw.index(b'255\n') + 4:]
mine = [v for row in rows for v in row]
differences = [abs(a - b) for a, b in zip(mine, reference)]
mean = sum(differences)/len(differences)
large = sum(d > 20 for d in differences)/len(differences)
print('picture against the viewer: mean %.2f of 255, %.2f%% over 20 (the viewer also draws contact shadows)' % (mean, 100*large))
check(len(mine) == len(reference) and mean < 8 and large < 0.08, 'picture differs')

# colour: a red object must come out with exactly the viewer's numbers
def paint(d):
    for o in d['objects']:
        o['color'] = [0.8, 0.2, 0.1]
red = render(opened(variant('red', paint)), 'red', 310, 194)
values = [tuple(row[i:i+3]) for row in red for i in range(0, len(row), 3)]
tinted = [v for v in values if v != (255, 255, 255) and v[0] > 60]
ratios = sorted(v[1]/v[0] for v in tinted)
print('colour: green/red median %.3f (file 0.250), blue/red %.3f (file 0.125)' % (
    ratios[len(ratios)//2], sorted(v[2]/v[0] for v in tinted)[len(tinted)//2]))
check(abs(ratios[len(ratios)//2] - 0.25) < 0.015, 'colour')

# 3b. gradients and side colours: the same numbers as the viewer's reference pictures
def against(name, width, height, limit, large_limit):
    s = opened(os.path.join(root, 'samples', name + '.uhud'))
    mine = [v for row in render(s, name, width, height) for v in row]
    raw = gzip.decompress(open(os.path.join(root, 'tests', name + '.ppm.gz'), 'rb').read())
    reference = raw[raw.index(b'255\n') + 4:]
    differences = [abs(a - b) for a, b in zip(mine, reference)]
    mean = sum(differences)/len(differences)
    large = sum(d > 20 for d in differences)/len(differences)
    print('colours %-8s mean %.2f of 255, %.2f%% over 20' % (name, mean, 100*large))
    check(len(mine) == len(reference) and mean < limit and large < large_limit, 'colours of ' + name)


against('paint_a', 480, 360, 2.0, 0.01)
against('paint_b', 480, 360, 2.0, 0.01)
against('colors', 620, 387, 8.0, 0.08)        # the viewer also draws contact shadows

# moving an object in Blender must not slide its colours: same object, moved with its camera, same picture
s = opened(os.path.join(root, 'samples', 'paint_a.uhud'))
before = render(s, 'still', 240, 180)
for obj in s.objects:                   # everything, camera included
    obj.location.x += 2.5
moved = render(s, 'moved', 240, 180)
flat = [abs(a - b) for r1, r2 in zip(before, moved) for a, b in zip(r1, r2)]
print('colours after moving: mean %.3f of 255' % (sum(flat)/len(flat)))
check(sum(flat)/len(flat) < 0.5, 'colours slid when the scene moved')

# 3c. the node trees must stay small, named and readable
def tidy(label, **options):
    before = set(bpy.data.materials)
    scene = opened(os.path.join(root, 'samples', 'colors.uhud'), **options)
    made = set(bpy.data.materials) - before
    most = max(len(m.node_tree.nodes) for m in made)
    print('nodes %-8s %d materials, at most %d nodes each' % (label, len(made), most))
    check(most <= 14, label + ': too many nodes in a material')
    for tree in [m.node_tree for m in made] + [g for g in bpy.data.node_groups]:
        places = [tuple(node.location) for node in tree.nodes]
        check(len(places) == len(set(places)), 'nodes on top of each other in ' + tree.name)
        check(all(link.is_valid for link in tree.links), 'invalid link in ' + tree.name)
    return scene, made


tidy('exact')
editable, made = tidy('editable', look='EDITABLE')
plain = [m for m in made if len(m.node_tree.nodes) == 2]
check(plain and all(any(n.type == 'BSDF_PRINCIPLED' for n in m.node_tree.nodes) for m in made), 'plain colour = Principled + output')
print('groups:', ', '.join(sorted(g.name for g in bpy.data.node_groups)))
check(all(g.users for g in bpy.data.node_groups), 'unused node group')
render(editable, 'editable', 310, 194)

# changing a swatch must change the picture (the colours are really editable)
s = opened(os.path.join(root, 'samples', 'paint_a.uhud'))
before = render(s, 'swatch_before', 240, 180)
for obj in s.objects:
    for slot in getattr(obj, 'material_slots', []):
        for node in slot.material.node_tree.nodes:
            for socket in node.inputs:
                if socket.type == 'RGBA' and not socket.is_linked:
                    socket.default_value = (0.0, 1.0, 0.0, 1.0)
after = render(s, 'swatch_after', 240, 180)
drawn = [tuple(row[i:i+3]) for row in after for i in range(0, len(row), 3)]
drawn = [v for v in drawn if v != (255, 255, 255)]
green = sum(v[1] > v[0] + 20 and v[1] > v[2] + 20 for v in drawn)/len(drawn)
print('after setting every swatch to green: %.0f%% of the objects are green' % (100*green))
check(green > 0.9 and before != after, 'swatches do not drive the colour')

# 3d. materials: Blender renders them physically, the viewer approximates -> compare object by object
path = os.path.join(root, 'samples', 'materials.uhud')
s = opened(path)
objects = reader.read(path)['objects']
check(s.world.node_tree.nodes.get('Group') is not None and s.eevee.use_ssr_refraction, 'studio world / refraction')
for o in objects:
    obj = next(x for x in s.objects if x.get('uhud_name') == o['name'])
    mat = obj.material_slots[0].material
    shader = next(n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
    want = o['material'] or uhud_blender.MATTE
    got = [shader.inputs[k].default_value for k in ('Metallic', 'Roughness', 'Transmission', 'IOR', 'Emission Strength', 'Clearcoat')]
    check(all(abs(a - b) < 1e-5 for a, b in zip(got, want[:6])), 'numbers of ' + o['name'])
    places = [tuple(n.location) for n in mat.node_tree.nodes]
    check(len(places) == len(set(places)) and len(places) <= 14, 'tree of ' + o['name'])
check(all(l.is_valid for g in bpy.data.node_groups for l in g.links) and all(l.is_valid for l in s.world.node_tree.links),
      'invalid link')
rows = render(s, 'materials', 640, 480, samples=96)
raw = gzip.decompress(open(os.path.join(root, 'tests', 'materials.ppm.gz'), 'rb').read())
reference = raw[raw.index(b'255\n') + 4:]
mine = [v for row in rows for v in row]
differences = [abs(a - b) for a, b in zip(mine, reference)]
print('materials against the viewer: mean %.2f of 255, %.2f%% over 40' % (
    sum(differences)/len(differences), 100*sum(d > 40 for d in differences)/len(differences)))
camera_ = reader.read(path)['camera']
for o in objects:
    points, _ = data_of = reader.read(path)['meshes'][o['mesh']]
    centre = [o['position'][k] + (min(p[k] for p in points) + max(p[k] for p in points))/2 for k in range(3)]
    if o['name'] in ('floor', 'stripe'):
        continue
    x, y = (int(v) for v in formula(camera_, centre))

    def patch(values):
        return [round(sum(values[3*((y + j)*640 + x + i) + k] for i in range(-12, 13) for j in range(-12, 13))/625)
                for k in range(3)]
    a, b = patch(mine), patch(reference)
    print('  %-15s blender %-16s viewer %-16s' % (o['name'], a, b))
    check(max(abs(i - j) for i, j in zip(a, b)) < 70, 'material far from the viewer: ' + o['name'])
check(sum(differences)/len(differences) < 14, 'materials differ')
flat = opened(path, look='EXACT')
check(not any(o.type == 'LIGHT' for o in flat.objects), 'flat look has no lamps')

# a closed room with materials: how bright is it inside, against the viewer?
def steelify(d):
    for o in d['objects']:
        o['material'] = dict(metallic=0, roughness=0.6, transmission=0, ior=1.45, emission=0, coat=0)
room = render(opened(variant('matte_room', steelify)), 'matte_room', 310, 194, samples=64)
values = [v for row in room for v in row]
raw = gzip.decompress(open(os.path.join(root, 'tests', 'reference.ppm.gz'), 'rb').read())
reference = raw[raw.index(b'255\n') + 4:]
print('room with materials: mean brightness blender %.0f, flat reference %.0f' % (sum(values)/len(values),
                                                                              sum(reference)/len(reference)))

# 4. other look, repeated import, damaged file
editable = opened(sample, look='EDITABLE')
check(sum(o.type == 'LIGHT' for o in editable.objects) == 2, 'suns in editable mode')
broken = os.path.join(out, 'broken.uhud')
with open(broken, 'wb') as f:
    f.write(open(sample, 'rb').read()[:5000])
count = (len(bpy.data.scenes), len(bpy.data.objects))
try:
    result = bpy.ops.import_scene.uhud(filepath=broken)
except RuntimeError as e:
    result = {'CANCELLED'}
    print('refused as expected:', str(e).strip())
check(result == {'CANCELLED'} and count == (len(bpy.data.scenes), len(bpy.data.objects)), 'damaged file left something')

# 5. files with lighting: Cycles, compared with the tool's preview (a guide, not the final picture)
for name in ('lit_cine', 'lit_night', 'lit_room'):
    path = os.path.join(root, 'samples', name + '.uhud')
    data = reader.read(path)['lighting']
    s = opened(path)
    lamps = [o for o in s.objects if o.type == 'LIGHT']
    check(len(lamps) == len(data['lights']), name + ': lamp count')
    check(s.render.engine == 'CYCLES' and s.view_settings.view_transform == 'Filmic', name + ': engine / tone')
    check(abs(s.view_settings.exposure - data['exposure']) < 1e-6, name + ': exposure')
    raw = gzip.decompress(open(os.path.join(root, 'tests', name + '.ppm.gz'), 'rb').read())
    width, height = (int(v) for v in raw.split()[1:3])
    reference = raw[raw.index(b'255\n') + 4:]
    s.render.engine, s.cycles.samples, s.cycles.use_denoising = 'CYCLES', 128, True
    s.render.resolution_x, s.render.resolution_y = width, height
    s.render.image_settings.file_format, s.render.image_settings.color_mode = 'PNG', 'RGB'
    s.render.filepath = os.path.join(out, name + '.png')
    bpy.ops.render.render(write_still=True, scene=s.name)
    image = bpy.data.images.load(s.render.filepath)
    image.colorspace_settings.name = 'Non-Color'
    flat = list(image.pixels)
    mine = [round(flat[4*((height - 1 - y)*width + x) + k]*255) for y in range(height) for x in range(width) for k in range(3)]
    mean = sum(abs(a - b) for a, b in zip(mine, reference))/len(mine)
    print('lit %-9s brightness blender %.0f, preview %.0f, mean difference %.1f of 255' % (
        name, sum(mine)/len(mine), sum(reference)/len(reference), mean))
    check(len(mine) == len(reference) and mean < 40, name + ': far from the preview')
    check(abs(sum(mine) - sum(reference))/len(mine) < 30, name + ': much brighter or darker than the preview')

# haze, glow and EEVEE must at least build and render
def mood(d):
    d['lighting'].update(haze=0.4, glow=0.6)
with zipfile.ZipFile(os.path.join(root, 'samples', 'lit_night.uhud')) as a, zipfile.ZipFile(os.path.join(out, 'mood.uhud'), 'w') as b:
    for item in a.namelist():
        data = a.read(item)
        if item == 'scene.json':
            doc = json.loads(data); mood(doc); data = json.dumps(doc).encode()
        b.writestr(item, data)
s = opened(os.path.join(out, 'mood.uhud'))
check('haze' in [o.name.split('.')[0] for o in s.objects] and s.use_nodes, 'haze / glow')
s.cycles.samples = 64
s.render.resolution_x, s.render.resolution_y = 480, 320
s.render.filepath = os.path.join(out, 'mood.png')
bpy.ops.render.render(write_still=True, scene=s.name)
eevee = opened(os.path.join(root, 'samples', 'lit_night.uhud'), engine='EEVEE')
check(eevee.render.engine == 'BLENDER_EEVEE', 'eevee option')
flat = opened(os.path.join(root, 'samples', 'lit_night.uhud'), look='EXACT')
check(not any(o.type == 'LIGHT' for o in flat.objects), 'exact look ignores lighting')

# 6. a near-black matte surface with reflect 0 shows its colour, not grey
def dark(d):
    for o in d['objects']:
        o.pop('paint', None)
        o['color'] = [3/255, 2/255, 4/255]
        o['material'] = dict(metallic=0, roughness=0.6, transmission=0, ior=1.45, emission=0, coat=0, reflect=0)
with zipfile.ZipFile(os.path.join(root, 'samples', 'materials.uhud')) as a, zipfile.ZipFile(os.path.join(out, 'dark.uhud'), 'w') as b:
    for item in a.namelist():
        data = a.read(item)
        if item == 'scene.json':
            doc = json.loads(data); dark(doc); data = json.dumps(doc).encode()
        b.writestr(item, data)
rows = render(opened(os.path.join(out, 'dark.uhud')), 'dark', 320, 240, samples=32)
drawn = [v for row in rows for v in row if v < 200]          # everything but the white background
drawn.sort()
print('dark matte, reflect 0: median %d, 95%% under %d of 255' % (drawn[len(drawn)//2], drawn[int(len(drawn)*0.95)]))
check(drawn[len(drawn)//2] <= 9, 'dark surfaces are lifted')

bpy.ops.preferences.addon_disable(module='uhud_blender')
print('FAILURES:', failures)
sys.exit(1 if failures else 0)
