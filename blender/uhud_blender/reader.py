"""Reading and validating a scene file (standard library only, no bpy). Same refusals as the viewer."""
import json, math, struct, zipfile, zlib

MAX_BYTES = 1 << 29


class BadFile(Exception):
    pass


def need(condition, why):
    if not condition:
        raise BadFile(why)


def number(x):
    return isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x)


def numbers(x, n):
    need(isinstance(x, list) and len(x) == n and all(map(number, x)), "bad number list")
    return [float(v) for v in x]


def valid_path(p):
    return (isinstance(p, str) and 0 < len(p.split('/')) <= 16
            and all(s and not any(c.isspace() or not c.isprintable() and ord(c) < 160 for c in s) for s in p.split('/')))


SIDES = ('base', 'top', 'bottom', 'front', 'back', 'left', 'right')


def side_of(n):
    """side number of a face with normal n (studio/paint.py): 1 top 2 bottom 3 front 4 back 5 left 6 right"""
    length = math.sqrt(sum(v*v for v in n)) or 1.0
    x, y, z = (abs(v)/length for v in n)
    if z >= max(x, y) - 1e-3:
        return 1 if n[2] > 0 else 2
    if y >= x - 1e-3:
        return 3 if n[1] < 0 else 4
    return 5 if n[0] < 0 else 6


def colour(x):
    c = numbers(x, 3)
    need(all(0 <= v <= 1 for v in c), "bad colour")
    return tuple(c)


def fill(f):
    kind = f['type']
    if kind == 'solid':
        return ('solid', (), (), ((0.0, colour(f['color'])),))
    if kind == 'linear':
        a, b = tuple(numbers(f['from'], 3)), tuple(numbers(f['to'], 3))
    else:
        need(kind == 'radial' and number(f['radius']) and f['radius'] > 0, "bad fill")
        a, b = tuple(numbers(f['center'], 3)), (float(f['radius']), 0.0, 0.0)
    need(isinstance(f['stops'], list) and 2 <= len(f['stops']) <= 8, "bad gradient")
    stops, last = [], 0.0
    for s in f['stops']:
        need(isinstance(s, list) and len(s) == 2 and number(s[0]) and last <= s[0] <= 1, "bad gradient position")
        last = s[0]
        stops.append((float(s[0]), colour(s[1])))
    return (kind, a, b, tuple(stops))


def paint(p):
    """-> ((side number, fill), ...) ; 0 is the base colour"""
    need(isinstance(p, dict) and 'base' in p and set(p) <= set(SIDES), "bad paint")
    return tuple((i, fill(p[side])) for i, side in enumerate(SIDES) if side in p)


SURFACE = (('metallic', 0, 1), ('roughness', 0, 1), ('transmission', 0, 1), ('ior', 1, 2.5), ('emission', 0, 10), ('coat', 0, 1))


def surface(m):
    """-> (metallic, roughness, transmission, ior, emission, coat, glow colour or None)"""
    need(isinstance(m, dict) and set(m) - {'emission_color', 'reflect'} == {k for k, _, _ in SURFACE}, "bad material")
    reflect = m.get('reflect', 1)
    need(number(reflect) and 0 <= reflect <= 1, "bad material reflect")
    values = []
    for key, lo, hi in SURFACE:
        need(number(m[key]) and lo <= m[key] <= hi, "bad material " + key)
        values.append(float(m[key]))
    return tuple(values) + (colour(m['emission_color']) if 'emission_color' in m else None, float(reflect))


def mesh(data):
    need(len(data) >= 20 and data[:4] == b'CFSM', "not a mesh")
    version, nv, nf, nc = struct.unpack_from('<4I', data, 4)
    need(version == 1 and nv and nf and len(data) == 20 + 12*nv + 4*nf + 4*nc, "mesh has a wrong size")
    flat = struct.unpack_from('<%df' % (3*nv), data, 20)
    sizes = struct.unpack_from('<%dI' % nf, data, 20 + 12*nv)
    index = struct.unpack_from('<%dI' % nc, data, 20 + 12*nv + 4*nf)
    need(all(map(math.isfinite, flat)), "a point is not a number")
    need(min(sizes) >= 3 and sum(sizes) == nc, "bad face sizes")
    need(max(index) < nv, "a face uses a missing point")
    faces, at, edges, back = [], 0, [], []
    for s in sizes:
        face = index[at:at+s]
        at += s
        faces.append(face)
        for a, b in zip(face, face[1:] + face[:1]):
            edges.append((a, b))
            back.append((b, a))
    need(sorted(edges) == sorted(back), "open surface")
    return [flat[i:i+3] for i in range(0, 3*nv, 3)], faces


def camera(c):
    """-> dict in millimetres: size, and either side (px_per_mm, origin) or position/right/up/forward/f/cx/cy/near"""
    W, H = numbers(c.get('size'), 2)
    need(0 < W <= 1e5 and 0 < H <= 1e5, "bad camera size")
    if c.get('type') == 'side':
        ppm = c.get('px_per_mm')
        need(number(ppm) and ppm > 0, "bad camera scale")
        return dict(type='side', size=(W, H), ppm=float(ppm), origin=numbers(c.get('origin'), 2))
    need(c.get('type') == 'perspective', "unknown camera type")
    near, roll_target = c.get('near', 0.5), 0
    if 'position' not in c:                                   # older level cameras, yaw in radians
        for k in ('cx', 'f', 'yaw', 'horizon', 'height'):
            need(number(c.get(k)), "bad camera " + k)
        pos, angles, f, cx, cy = [0.0, 0.0, c['height']], (c['yaw'], 0.0, 0.0), c['f'], c['cx'], c['horizon']
    else:
        pos = numbers(c['position'], 3)
        need(('rotation' in c) != ('target' in c), "give one of rotation and target")
        if 'target' in c:
            d = [t - p for t, p in zip(numbers(c['target'], 3), pos)]
            roll_target = c.get('roll', 0)
            need(number(roll_target), "bad roll")
            angles = (math.atan2(d[1], d[0]), math.atan2(d[2], math.hypot(d[0], d[1])), math.radians(roll_target))
        else:
            angles = tuple(math.radians(a) for a in numbers(c['rotation'], 3))
        need(('f' in c) != ('fov' in c), "give one of f and fov")
        if 'f' in c:
            f = c['f']
        else:
            need(number(c['fov']) and 0 < c['fov'] < 179, "bad fov")
            f = W/2/math.tan(math.radians(c['fov'])/2)
        cx, cy = numbers(c['principal'], 2) if 'principal' in c else (W/2, H/2)
    need(number(f) and f > 0 and number(near) and near > 0, "bad lens or near value")
    yaw, pitch, roll = angles
    cy_, sy, cp, sp, cr, sr = math.cos(yaw), math.sin(yaw), math.cos(pitch), math.sin(pitch), math.cos(roll), math.sin(roll)
    F = (cp*cy_, cp*sy, sp)
    R0 = (sy, -cy_, 0.0)
    U0 = (R0[1]*F[2] - R0[2]*F[1], R0[2]*F[0] - R0[0]*F[2], R0[0]*F[1] - R0[1]*F[0])
    R = tuple(a*cr - b*sr for a, b in zip(R0, U0))
    U = tuple(b*cr + a*sr for a, b in zip(R0, U0))
    return dict(type='perspective', size=(W, H), position=pos, right=R, up=U, forward=F, f=float(f),
                cx=float(cx), cy=float(cy), near=float(near))


KINDS = ('sun', 'point', 'spot', 'area')


def lighting(l, names):
    """the optional "lighting" block: resolved lamps in millimetres; None when the file has none"""
    if l is None:
        return None
    def within(x, lo, hi):
        need(number(x) and lo <= x <= hi, "bad lighting number")
    need(set(l) == {'sky', 'background', 'tone', 'exposure', 'haze', 'glow', 'shine', 'lights'}, "bad lighting")
    need(set(l['sky']) == {'color', 'strength', 'studio'} and isinstance(l['sky']['studio'], bool), "bad sky")
    colour(l['sky']['color']), colour(l['background']), within(l['sky']['strength'], 0, 20)
    need(l['tone'] in ('filmic', 'standard'), "bad tone")
    within(l['exposure'], -10, 10), within(l['haze'], 0, 1), within(l['glow'], 0, 1)
    for name, s in l['shine'].items():
        need(name in names and len(s) == 4, "bad shine")
        colour(s[:3]), within(s[3], 0, 100)
    need(isinstance(l['lights'], list) and len(l['lights']) <= 32, "too many lights")
    for d in l['lights']:
        keys = {'name', 'type', 'strength', 'color', 'shadow', 'ignore'}
        keys |= {'to_light', 'softness'} if d['type'] == 'sun' else {'position', 'direction', 'reach', 'size'}
        keys |= {'area': {'u', 'v'}, 'spot': {'angle', 'soft'}}.get(d['type'], set())
        need(d['type'] in KINDS and set(d) == keys and isinstance(d['name'], str) and isinstance(d['shadow'], bool), "bad light")
        colour(d['color']), within(d['strength'], 0, 100)
        need(all(n in names for n in d['ignore']), "bad light ignore")
        if d['type'] == 'sun':
            need(any(numbers(d['to_light'], 3)), "bad sun"), within(d['softness'], 0, 45)
            continue
        numbers(d['position'], 3), within(d['reach'], 1e-6, 1e9)
        need(any(numbers(d['direction'], 3)), "bad direction")
        if d['type'] == 'area':
            need(min(numbers(d['size'], 2)) > 0, "bad area size"), numbers(d['u'], 3), numbers(d['v'], 3)
        else:
            within(d['size'], 0, 1e9)
        if d['type'] == 'spot':
            within(d['angle'], 1, 175), within(d['soft'], 0, 1)
    return l


def read(path):
    """-> dict(objects, meshes, camera, light, lo, hi, recipe); raises BadFile"""
    try:
        with zipfile.ZipFile(path) as z:
            infos = z.infolist()
            need(len(infos) == len(set(i.filename for i in infos)), "an entry appears twice")
            need(sum(i.file_size for i in infos) <= MAX_BYTES, "unreasonably large")
            load = lambda n: json.loads(z.read(n))
            man = load('manifest.json')
            need(man.get('format') == 'cfs-scene', "not a scene file")
            need(man.get('version') == 1, "made by a newer version")
            need(man.get('units') == 'mm' and man.get('up') == 'Z', "units or up axis")
            scene = load('scene.json')
            table = scene['objects']
            need(table and len(table) == man.get('objects'), "object count differs")
            meshes, names, objects = {}, set(), []
            lo, hi = [math.inf]*3, [-math.inf]*3
            for o in table:
                name = o['name']
                need(isinstance(name, str) and name and name not in names, "empty or repeated object name")
                names.add(name)
                position = numbers(o['position'], 3)
                color = colour(o['color'])
                painted = paint(o['paint']) if 'paint' in o else None
                made_of = None if o.get('material') is None else surface(o['material'])
                angle = o['smooth_angle']
                need(number(angle) and 0 <= angle <= 180, "bad smooth_angle")
                key = o['mesh']
                if key not in meshes:
                    meshes[key] = mesh(z.read(key))
                for k in range(3):
                    values = [p[k] for p in meshes[key][0]]
                    lo[k] = min(lo[k], min(values) + position[k])
                    hi[k] = max(hi[k], max(values) + position[k])
                group = None
                if 'group' in o:
                    group = o['group']
                    need(valid_path(group), "bad group")
                objects.append(dict(material=made_of, group=group, paint=painted, name=name, mesh=key, position=position, color=color,
                                    smooth_angle=float(angle)))
            need(scene['cameras'], "no camera")
            cameras = [camera(c) for c in scene['cameras']]
            l = scene['lights']
            need(number(l['ambient']) and len(l['directional']) == 2, "bad lights")
            directional = []
            for d in l['directional']:
                v = numbers(d['to_light'], 3)
                n = math.sqrt(sum(x*x for x in v)) or 1.0
                need(number(d['strength']), "bad light strength")
                directional.append((tuple(x/n for x in v), float(d['strength'])))
            light = dict(ambient=float(l['ambient']), directional=directional, background=tuple(numbers(l['background'], 3)))
            lit = lighting(scene.get('lighting'), names)
            recipe = None
            if man.get('recipe'):
                recipe = z.read('recipe/parts.cfs.json').decode('utf-8')
                json.loads(recipe)
    except BadFile:
        raise
    except (OSError, EOFError, zipfile.BadZipFile, zlib.error, KeyError, ValueError, TypeError, AttributeError,
            IndexError, struct.error, NotImplementedError, RuntimeError, RecursionError, OverflowError) as e:
        raise BadFile("damaged file (%s)" % type(e).__name__) from e
    return dict(objects=objects, meshes=meshes, camera=cameras[0], light=light, lighting=lit, lo=lo, hi=hi, recipe=recipe)
