"""Import a scene file as an exact copy: meshes, normals, colours, camera and look."""
bl_info = {
    "name": "UHUD scene import",
    "author": "UHUD",
    "version": (0, 5, 1),
    "blender": (3, 6, 0),
    "location": "File > Import > UHUD scene",
    "description": "Opens a scene file as a new scene, seen from the file's camera",
    "category": "Import-Export",
}

import importlib
import json
import math
import os
import zlib

import bpy
from bpy.props import EnumProperty, StringProperty
from bpy_extras.io_utils import ImportHelper
from mathutils import Matrix, Vector

from . import lights, reader
importlib.reload(lights)
importlib.reload(reader)   # after an update in a running Blender the old reader stays cached

with open(os.path.join(os.path.dirname(__file__), 'format.json'), encoding='utf-8') as _f:
    EXT = json.load(_f)['extension']          # the extension is defined in this file only

MM = 0.001                                    # file millimetres -> Blender metres


def linear(c):
    return c/12.92 if c <= 0.04045 else ((c + 0.055)/1.055) ** 2.4


def newell(p):
    n = [0.0, 0.0, 0.0]
    for a, b in zip(p, p[1:] + p[:1]):
        for k in range(3):
            i, j = (k + 1) % 3, (k + 2) % 3
            n[k] += (a[i] - b[i])*(a[j] + b[j])
    return n


def corner_normals(points, faces, smooth_angle):
    """The viewer's rule: a corner averages the faces at its point that are within smooth_angle of its face."""
    area, unit, around = [], [], [[] for _ in points]
    for k, face in enumerate(faces):
        n = Vector((0.0, 0.0, 0.0))
        for a, b in zip(face, face[1:] + face[:1]):              # Newell
            p, q = points[a], points[b]
            n.x += (p[1] - q[1])*(p[2] + q[2])
            n.y += (p[2] - q[2])*(p[0] + q[0])
            n.z += (p[0] - q[0])*(p[1] + q[1])
        area.append(n)
        unit.append(n.normalized())
        for i in face:
            around[i].append(k)
    limit = math.cos(math.radians(smooth_angle)) - 1e-6
    out = []
    for k, face in enumerate(faces):
        for i in face:
            total = Vector((0.0, 0.0, 0.0))
            for g in around[i]:
                if g == k or unit[k].dot(unit[g]) >= limit:
                    total += area[g]
            out.append(tuple(total.normalized()))
    return out


def build_mesh(name, points, faces, smooth_angle):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([(x*MM, y*MM, z*MM) for x, y, z in points], [], [list(f) for f in faces])
    mesh.polygons.foreach_set('use_smooth', [True]*len(mesh.polygons))
    mesh.use_auto_smooth = True
    mesh.auto_smooth_angle = math.pi
    mesh.normals_split_custom_set(corner_normals(points, faces, smooth_angle))
    side = mesh.attributes.new('uhud_side', 'FLOAT', 'FACE')      # which side colour a face takes
    side.data.foreach_set('value', [float(reader.side_of(newell([points[i] for i in f]))) for f in faces])
    mesh.update()
    return mesh


# ---------- materials
# A material reads left to right in a few named nodes:
#     [UHUD Linear / Radial] -> [UHUD Gradient] -> [UHUD Side ...] -> [UHUD Viewer Light]  or  [Principled BSDF]
# The arithmetic lives once, inside shared node groups. Colours are ordinary swatches: click to change them.
# Whatever comes to support textures only has to feed the same "Color" input.

class Nodes:
    """Adds nodes to a tree. Every node gets its own place, in columns from left to right."""
    def __init__(self, tree):
        self.tree = tree
        self.used = {}                       # column -> height already taken

    def add(self, kind, column, height=200, label='', **settings):
        node = self.tree.nodes.new(kind)
        for key, value in settings.items():
            setattr(node, key, value)
        top = self.used.get(column, 0)
        node.location = (column*220, -top)
        self.used[column] = top + height
        if label:
            node.label = label
        return node

    def feed(self, socket, value):
        """a number or a tuple sets the socket; another socket is linked to it"""
        if isinstance(value, (int, float, tuple, list)):
            socket.default_value = value
        else:
            self.tree.links.new(value, socket)

    def math(self, operation, column, a, b=None):
        node = self.add('ShaderNodeMath', column, 180, operation=operation)
        for socket, value in zip(node.inputs, (a, b)):
            if value is not None:
                self.feed(socket, value)
        return node.outputs[0]

    def vector(self, operation, column, a, b=None):
        node = self.add('ShaderNodeVectorMath', column, 200, operation=operation)
        for socket, value in zip(node.inputs, (a, b)):
            if value is not None:
                self.feed(socket, value)
        if operation == 'SCALE':
            return node
        return node.outputs['Value' if operation in ('DOT_PRODUCT', 'LENGTH') else 'Vector']

    def scale(self, column, a, factor):
        node = self.vector('SCALE', column, a)
        self.feed(node.inputs['Scale'], factor)
        return node.outputs['Vector']

    def mix(self, column, a, b, weight):
        """a + (b - a)*weight"""
        return self.vector('ADD', column + 2, a, self.scale(column + 1, self.vector('SUBTRACT', column, b, a), weight))


def group(name, inputs, outputs, build):
    """The shared node group `name`, made once. inputs/outputs = [(socket type, socket name)]."""
    tree = bpy.data.node_groups.get(name)
    if tree and tree.get('uhud'):
        return tree
    tree = bpy.data.node_groups.new(name, 'ShaderNodeTree')
    tree['uhud'] = True
    for kind, socket in inputs:
        tree.inputs.new(kind, socket)
    for kind, socket in outputs:
        tree.outputs.new(kind, socket)
    n = Nodes(tree)
    enter = n.add('NodeGroupInput', 0)
    results = build(n, enter.outputs)
    leave = n.add('NodeGroupOutput', max(n.used) + 1)
    for socket, value in zip(leave.inputs, results):
        tree.links.new(value, socket)
    return tree


def use(n, tree, column, height=200, label='', **inputs):
    node = n.add('ShaderNodeGroup', column, height, label)
    node.node_tree = tree
    node.width = 190
    for name, value in inputs.items():
        n.feed(node.inputs[name], value)
    return node


def convert(n, column, color, one):
    """apply a one-number formula to the three channels of a colour"""
    split = n.add('ShaderNodeSeparateXYZ', column)
    n.feed(split.inputs[0], color)
    join = n.add('ShaderNodeCombineXYZ', column + 6)
    for i in range(3):
        n.tree.links.new(one(n, column + 1, split.outputs[i]), join.inputs[i])
    return join.outputs[0]


def linear_formula(n, column, shown):
    low = n.math('MULTIPLY', column, shown, 1/12.92)
    high = n.math('POWER', column + 2, n.math('MULTIPLY', column + 1, n.math('ADD', column, shown, 0.055), 1/1.055), 2.4)
    is_low = n.math('LESS_THAN', column, shown, 0.04045)
    return n.math('ADD', column + 4, n.math('MULTIPLY', column + 3, is_low, low),
                  n.math('MULTIPLY', column + 3, n.math('SUBTRACT', column + 1, 1.0, is_low), high))


def display_formula(n, column, value):
    low = n.math('MULTIPLY', column, value, 12.92)
    high = n.math('SUBTRACT', column + 2, n.math('MULTIPLY', column + 1, n.math('POWER', column, value, 1/2.4), 1.055), 0.055)
    is_low = n.math('LESS_THAN', column, value, 0.0031308)
    return n.math('ADD', column + 4, n.math('MULTIPLY', column + 3, is_low, low),
                  n.math('MULTIPLY', column + 3, n.math('SUBTRACT', column + 1, 1.0, is_low), high))


def to_linear_group():
    return group('UHUD to linear', [('NodeSocketColor', 'Color')], [('NodeSocketColor', 'Color')],
                 lambda n, i: [convert(n, 1, i['Color'], linear_formula)])


def to_display_group():
    return group('UHUD to display', [('NodeSocketColor', 'Color')], [('NodeSocketColor', 'Color')],
                 lambda n, i: [convert(n, 1, i['Color'], display_formula)])


def linear_group():
    def build(n, i):
        here = n.add('ShaderNodeTexCoord', 0).outputs['Object']
        d = n.vector('SUBTRACT', 1, i['To'], i['From'])
        along = n.vector('DOT_PRODUCT', 2, n.vector('SUBTRACT', 1, here, i['From']), d)
        return [n.math('DIVIDE', 4, along, n.math('MAXIMUM', 3, n.vector('DOT_PRODUCT', 2, d, d), 1e-18))]
    return group('UHUD Linear', [('NodeSocketVector', 'From'), ('NodeSocketVector', 'To')], [('NodeSocketFloat', 'Factor')], build)


def radial_group():
    def build(n, i):
        here = n.add('ShaderNodeTexCoord', 0).outputs['Object']
        away = n.vector('LENGTH', 2, n.vector('SUBTRACT', 1, here, i['Center']))
        return [n.math('DIVIDE', 3, away, i['Radius'])]
    return group('UHUD Radial', [('NodeSocketVector', 'Center'), ('NodeSocketFloat', 'Radius')], [('NodeSocketFloat', 'Factor')], build)


def gradient_group(count):
    """Colours and their positions; blended in display numbers, as the viewer and the tool do."""
    inputs = [('NodeSocketFloat', 'Factor')]
    for k in range(1, count + 1):
        inputs += [('NodeSocketColor', 'Color %d' % k), ('NodeSocketFloat', 'Position %d' % k)]

    def build(n, i):
        def shown(k, column):
            return use(n, to_display_group(), column, Color=i['Color %d' % k]).outputs['Color']
        result = shown(1, 1)
        for k in range(2, count + 1):
            column = 1 + (k - 2)*5
            gap = n.math('MAXIMUM', column + 1, n.math('SUBTRACT', column, i['Position %d' % k], i['Position %d' % (k - 1)]), 1e-6)
            done = n.math('SUBTRACT', column, i['Factor'], i['Position %d' % (k - 1)])
            weight = n.math('MINIMUM', column + 4, n.math('MAXIMUM', column + 3, n.math('DIVIDE', column + 2, done, gap), 0.0), 1.0)
            result = n.mix(column + 2, result, shown(k, column + 1), weight)
        return [use(n, to_linear_group(), max(n.used) + 1, Color=result).outputs['Color']]

    return group('UHUD Gradient %d colours' % count, inputs, [('NodeSocketColor', 'Color')], build)


def side_group():
    def build(n, i):
        face = n.add('ShaderNodeAttribute', 0, attribute_name='uhud_side').outputs['Fac']
        off = n.math('ABSOLUTE', 2, n.math('SUBTRACT', 1, face, i['Side']))
        return [n.mix(4, i['Color'], i['Side color'], n.math('LESS_THAN', 3, off, 0.5))]
    return group('UHUD Side', [('NodeSocketColor', 'Color'), ('NodeSocketColor', 'Side color'), ('NodeSocketFloat', 'Side')],
                 [('NodeSocketColor', 'Color')], build)


def light_group(light):
    """The viewer's lighting, for the unlit "exact look". One group per light setting."""
    def build(n, i):
        normal = n.add('ShaderNodeNewGeometry', 0).outputs['Normal']
        intensity = light['ambient']
        for k, (direction, strength) in enumerate(light['directional']):
            lit = n.math('MINIMUM', 3, n.math('MAXIMUM', 2, n.vector('DOT_PRODUCT', 1, normal, direction), 0.0), 1.0)
            intensity = n.math('ADD', 5, n.math('MULTIPLY', 4, lit, strength), intensity)
        shown = use(n, to_display_group(), 1, Color=i['Color']).outputs['Color']
        shown = n.vector('MINIMUM', 7, n.scale(6, shown, n.math('MULTIPLY', 5, intensity, 1.05)), (1.0, 1.0, 1.0))
        emission = n.add('ShaderNodeEmission', 9)
        n.feed(emission.inputs['Color'], use(n, to_linear_group(), 8, Color=shown).outputs['Color'])
        return [emission.outputs[0]]
    name = 'UHUD Viewer Light %08x' % (zlib.crc32(repr((light['ambient'], light['directional'])).encode()))
    return group(name, [('NodeSocketColor', 'Color')], [('NodeSocketShader', 'Shader')], build)


def swatch(c):
    return tuple(linear(v) for v in c) + (1.0,)


def paint_nodes(n, painted, position):
    """the gradient and side nodes of one object -> the final colour socket (or a plain swatch)"""
    def local(p):
        return tuple((p[k] - position[k])*MM for k in range(3))       # object space: colours move with the object

    def fill(number, f, column):
        kind, a, b, stops = f
        name = reader.SIDES[number]
        if kind == 'solid':
            return swatch(stops[0][1])
        if kind == 'linear':
            where = use(n, linear_group(), column, 190, name + ': direction', From=local(a), To=local(b))
        else:
            where = use(n, radial_group(), column, 190, name + ': radius', Center=local(a), Radius=b[0]*MM)
        values = {'Factor': where.outputs['Factor']}
        for k, (at, c) in enumerate(stops, 1):
            values['Color %d' % k] = swatch(c)
            values['Position %d' % k] = at
        return use(n, gradient_group(len(stops)), column + 1, 90 + 50*len(stops), name + ': colours', **values).outputs['Color']

    fills = dict(painted)
    result = fill(0, fills.pop(0), 0)
    for step, (number, f) in enumerate(sorted(fills.items())):
        node = use(n, side_group(), 2 + step, 200, 'side: ' + reader.SIDES[number], Side=float(number))
        n.feed(node.inputs['Color'], result)
        n.feed(node.inputs['Side color'], fill(number, f, 0))
        result = node.outputs['Color']
    return result


# ---------- the studio that materials reflect (studio/env.py)
ZENITH, HORIZON, FLOOR = 0.80, 0.42, 0.10
BOXES = (((-0.60, -0.65, 0.47), 2.6, 0.060), ((0.78, -0.25, 0.57), 1.3, 0.100), ((0.05, 0.82, 0.57), 0.9, 0.035))
MATTE = (0.0, 0.6, 0.0, 1.45, 0.0, 0.0, None, 1.0)


def studio_group():
    """grey sky above, dark floor below and three soft boxes"""
    def build(n, i):
        direction = n.vector('NORMALIZE', 1, n.add('ShaderNodeTexCoord', 0).outputs['Generated'])
        split = n.add('ShaderNodeSeparateXYZ', 2)
        n.feed(split.inputs[0], direction)
        z = split.outputs['Z']

        def ramp(value, start, end, column):
            node = n.add('ShaderNodeMapRange', column, 320, interpolation_type='SMOOTHSTEP')
            for socket, x in (('From Min', start), ('From Max', end), ('To Min', 0.0), ('To Max', 1.0)):
                n.feed(node.inputs[socket], x)
            n.feed(node.inputs['Value'], value)
            return node.outputs['Result']

        up = n.math('ADD', 5, n.math('MULTIPLY', 4, ramp(z, 0.0, 1.0, 3), ZENITH - HORIZON), HORIZON)
        down = n.math('SUBTRACT', 5, HORIZON,
                      n.math('MULTIPLY', 4, ramp(n.math('MULTIPLY', 3, z, -1.0), 0.0, 0.35, 3), HORIZON - FLOOR))
        above = n.math('GREATER_THAN', 5, z, 0.0)
        total = n.math('ADD', 7, n.math('MULTIPLY', 6, above, up),
                       n.math('MULTIPLY', 6, n.math('SUBTRACT', 5, 1.0, above), down))
        for k, (box, strength, width) in enumerate(BOXES):
            length = math.sqrt(sum(v*v for v in box))
            facing = n.vector('DOT_PRODUCT', 2, direction, tuple(v/length for v in box))
            fall = n.math('EXPONENT', 4, n.math('DIVIDE', 3, n.math('SUBTRACT', 2, facing, 1.0), width))
            total = n.math('ADD', 8 + k, total, n.math('MULTIPLY', 6, fall, strength))
        grey = n.add('ShaderNodeCombineXYZ', 11)
        for socket in grey.inputs:
            n.feed(socket, total)
        return [grey.outputs[0]]
    return group('UHUD Studio', [], [('NodeSocketColor', 'Color')], build)


def studio_world(world, background):
    """the camera sees the plain background; reflections and light come from the studio"""
    tree = world.node_tree
    tree.nodes.clear()
    n = Nodes(tree)
    studio = use(n, studio_group(), 0, label='studio').outputs['Color']
    seen = n.add('ShaderNodeLightPath', 0, 400).outputs['Is Camera Ray']
    mixed = n.mix(1, studio, tuple(background[:3]), seen)
    shader = n.add('ShaderNodeBackground', 4)
    n.feed(shader.inputs['Color'], mixed)
    output = n.add('ShaderNodeOutputWorld', 5)
    tree.links.new(shader.outputs[0], output.inputs['Surface'])


def set_surface(n, shader, made_of):
    metallic, roughness, transmission, ior, emission, coat, glow, reflect = made_of
    for name, value in (('Metallic', metallic), ('Roughness', roughness), ('Transmission', transmission), ('IOR', ior),
                        ('Specular', reflect*((ior - 1)/(ior + 1))**2/0.08), ('Clearcoat', coat), ('Clearcoat Roughness', 0.03),
                        ('Emission Strength', emission)):
        shader.inputs[name].default_value = value
    if emission:
        base = shader.inputs['Base Color']
        if glow:
            shader.inputs['Emission'].default_value = swatch(glow)
        elif base.is_linked:
            n.tree.links.new(base.links[0].from_socket, shader.inputs['Emission'])
        else:
            shader.inputs['Emission'].default_value = base.default_value


def clear_shadow(n, column, surface):
    """glass must not throw a black shadow: for shadow rays it is simply transparent"""
    rays = n.add('ShaderNodeLightPath', column, 300)
    empty = n.add('ShaderNodeBsdfTransparent', column, 120)
    mix = n.add('ShaderNodeMixShader', column + 1, 140, label='light passes glass')
    n.tree.links.new(rays.outputs['Is Shadow Ray'], mix.inputs['Fac'])
    n.tree.links.new(surface, mix.inputs[1])
    n.tree.links.new(empty.outputs[0], mix.inputs[2])
    return mix.outputs[0]


def material(name, color, light, look, painted=None, position=None, made_of=None, lit=False):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.node_tree.nodes.clear()
    n = Nodes(mat.node_tree)
    result = paint_nodes(n, painted, position) if painted else swatch(color)
    column = max(n.used, default=-1) + 1
    output = n.add('ShaderNodeOutputMaterial', column + 2)
    if look == 'EXACT':
        shader = use(n, light_group(light), column, label='viewer light')
        n.feed(shader.inputs['Color'], result)
        mat.node_tree.links.new(shader.outputs['Shader'], output.inputs['Surface'])
    else:
        shader = n.add('ShaderNodeBsdfPrincipled', column, 600)
        n.feed(shader.inputs['Base Color'], result)
        set_surface(n, shader, made_of or MATTE)
        if made_of and made_of[2] > 0:
            mat.use_screen_refraction = True          # EEVEE: see through glass
        surface = shader.outputs['BSDF']
        if lit and made_of and made_of[2] > 0.5 and made_of[0] < 1:
            surface = clear_shadow(n, column, surface)
            mat.shadow_method = 'NONE'                # EEVEE: glass lets light through
        mat.node_tree.links.new(surface, output.inputs['Surface'])
    mat.diffuse_color = swatch(color)
    return mat


def make_camera(scene, collection, cam, lo, hi):
    W, H = cam['size']
    data = bpy.data.cameras.new('camera')
    data.sensor_fit = 'HORIZONTAL'
    data.sensor_width = 36.0
    size = [hi[i] - lo[i] for i in range(3)]
    radius = max(math.sqrt(sum(s*s for s in size))/2, 1.0)
    centre = [(lo[i] + hi[i])/2 for i in range(3)]
    # resolution is a whole number of pixels
    scene.render.resolution_x, scene.render.resolution_y = max(4, round(W)), max(4, round(H))
    scene.render.resolution_percentage = 100
    scene.render.pixel_aspect_x = scene.render.pixel_aspect_y = 1.0
    if cam['type'] == 'side':
        data.type = 'ORTHO'
        data.ortho_scale = W/cam['ppm']*MM
        ox, oy = cam['origin']
        back = radius*4
        eye = ((W/2 - ox)/cam['ppm'], centre[1] - back, (oy - H/2)/cam['ppm'])
        R, U, F = (1, 0, 0), (0, 0, 1), (0, 1, 0)
        near, distance = 0.5, back
    else:
        data.type = 'PERSP'
        data.lens = cam['f']*36.0/W
        data.shift_x = (W/2 - cam['cx'])/W
        data.shift_y = (cam['cy'] - H/2)/W
        eye, R, U, F, near = cam['position'], cam['right'], cam['up'], cam['forward'], cam['near']
        distance = math.dist(eye, centre)
    data.clip_start = max(near*MM, 1e-6)
    data.clip_end = (distance + radius*4)*MM*2
    obj = bpy.data.objects.new('camera', data)
    obj.matrix_world = Matrix(((R[0], U[0], -F[0], eye[0]*MM),
                               (R[1], U[1], -F[1], eye[1]*MM),
                               (R[2], U[2], -F[2], eye[2]*MM),
                               (0.0, 0.0, 0.0, 1.0)))
    collection.objects.link(obj)
    scene.camera = obj
    return obj


def setup_scene(scene, light, look, studio=False):
    scene.unit_settings.system = 'METRIC'
    scene.unit_settings.scale_length = 1.0
    scene.unit_settings.length_unit = 'MILLIMETERS'
    scene.render.engine = 'BLENDER_EEVEE'
    scene.display_settings.display_device = 'sRGB'
    scene.view_settings.view_transform = 'Standard'
    scene.view_settings.look = 'None'
    scene.view_settings.exposure = 0.0
    scene.view_settings.gamma = 1.0
    scene.render.dither_intensity = 0.0
    world = bpy.data.worlds.new(scene.name + ' world')
    world.use_nodes = True
    color = [linear(c) for c in light['background']] + [1.0]
    background = world.node_tree.nodes['Background']
    background.inputs['Color'].default_value = color
    background.inputs['Strength'].default_value = 1.0 if look == 'EXACT' else light['ambient']
    world.color = color[:3]
    scene.world = world
    if studio:
        studio_world(world, color)
        scene.eevee.use_ssr = True
        scene.eevee.use_ssr_refraction = True


def import_scene(context, path, look, engine='CYCLES'):
    data = reader.read(path)                  # everything is checked before anything is created
    stem = os.path.splitext(os.path.basename(path))[0]
    scene = bpy.data.scenes.new(stem)
    lit = data['lighting'] if look != 'EXACT' else None     # the exact look ignores lighting
    studio = look != 'EXACT' and (lit is not None or any(o['material'] for o in data['objects']))
    if look == 'AUTO':
        look = 'EDITABLE' if studio else 'EXACT'
    setup_scene(scene, data['light'], look, studio and lit is None)
    collection = bpy.data.collections.new(stem)
    scene.collection.children.link(collection)

    collections = {'': collection}
    placed = {}

    def group_collection(path):
        """the nested collection of a group path, created once"""
        if path not in collections:
            parent, _, name = path.rpartition('/')
            child = bpy.data.collections.new(name)
            child['uhud_group'] = path        # Blender numbers names that are already taken (legs, legs.001)
            group_collection(parent).children.link(child)
            collections[path] = child
        return collections[path]

    materials, meshes = {}, {}
    for o in data['objects']:
        color, painted = o['color'], o['paint']
        # a gradient is written in the object's own coordinates, so its material depends on where the object is
        made_of = o['material'] if studio else None
        if lit and o['name'] in lit['shine']:                # this lighting makes the part glow
            s = lit['shine'][o['name']]
            made_of = (made_of or MATTE)[:4] + (s[3], (made_of or MATTE)[5], tuple(s[:3]), (made_of or MATTE)[7])
        look_key = (color, painted, tuple(o['position']) if painted else None, made_of)
        if look_key not in materials:
            name = ('uhud %s' % o['name']) if painted else 'uhud #%02x%02x%02x' % tuple(round(c*255) for c in color)
            materials[look_key] = material(name, color, data['light'], look, painted, o['position'], made_of, lit is not None)
        key = (o['mesh'], look_key, o['smooth_angle'])
        if key not in meshes:
            points, faces = data['meshes'][o['mesh']]
            meshes[key] = build_mesh(o['name'], points, faces, o['smooth_angle'])
            meshes[key].materials.append(materials[look_key])
        obj = bpy.data.objects.new(o['name'], meshes[key])
        obj.location = [p*MM for p in o['position']]
        obj['uhud_name'] = o['name']          # Blender may shorten or number the visible name
        if o['group']:
            obj['uhud_group'] = o['group']
        group_collection(o['group'] or '').objects.link(obj)
        placed[o['name']] = obj

    make_camera(scene, collection, data['camera'], data['lo'], data['hi'])
    if lit:
        rig = bpy.data.collections.new(stem + ' lights')
        scene.collection.children.link(rig)
        lights.apply(scene, rig, lit, data['lo'], data['hi'], placed, engine, studio_group)
    elif look != 'EXACT':
        for i, (direction, strength) in enumerate(data['light']['directional']):
            sun = bpy.data.lights.new('sun %d' % (i + 1), 'SUN')
            sun.energy = strength*math.pi
            if studio:                        # the viewer's suns cast no shadows: a closed room stays lit
                sun.use_shadow = False
                sun.cycles.cast_shadow = False
            obj = bpy.data.objects.new(sun.name, sun)
            obj.rotation_euler = Vector(direction).to_track_quat('Z', 'Y').to_euler()
            collection.objects.link(obj)
    if data['recipe']:
        text = bpy.data.texts.new(stem + '.parts.cfs.json')
        text.write(data['recipe'])

    if context.window:                        # show it: new scene, camera view, rendered shading
        context.window.scene = scene
        for area in context.window.screen.areas:
            if area.type == 'VIEW_3D':
                space = area.spaces.active
                space.shading.type = 'RENDERED'
                space.region_3d.view_perspective = 'CAMERA'
                space.clip_start = min(space.clip_start, scene.camera.data.clip_start*10)
                space.clip_end = max(space.clip_end, scene.camera.data.clip_end)
    return scene, len(data['objects'])


class IMPORT_SCENE_OT_uhud(bpy.types.Operator, ImportHelper):
    """Open a scene file as a new scene"""
    bl_idname = 'import_scene.uhud'
    bl_label = 'Import UHUD scene'
    bl_options = {'REGISTER', 'UNDO'}

    filename_ext = '.' + EXT
    filter_glob: StringProperty(default='*.' + EXT, options={'HIDDEN'})
    look: EnumProperty(name='Materials', default='AUTO', items=[
        ('AUTO', 'Automatic', 'Realistic when the file has materials, otherwise the exact look of the viewer'),
        ('EXACT', 'Flat exact look', 'Colours and simple shading of the viewer, materials ignored'),
        ('EDITABLE', 'Editable materials', 'Principled materials and two sun lamps, for further work')])

    engine: EnumProperty(name='Render engine', default='CYCLES', description='Used for files that carry lighting', items=[
        ('CYCLES', 'Cycles (best)', 'True shadows, glass and bounced light'),
        ('EEVEE', 'EEVEE (fast)', 'Quick, less exact')])

    def execute(self, context):
        try:
            scene, count = import_scene(context, self.filepath, self.look, self.engine)
        except reader.BadFile as why:
            self.report({'ERROR'}, 'Cannot open: %s' % why)
            return {'CANCELLED'}
        self.report({'INFO'}, '%d objects in scene "%s"' % (count, scene.name))
        return {'FINISHED'}


def menu(self, context):
    self.layout.operator(IMPORT_SCENE_OT_uhud.bl_idname, text='UHUD scene (.%s)' % EXT)


def register():
    bpy.utils.register_class(IMPORT_SCENE_OT_uhud)
    bpy.types.TOPBAR_MT_file_import.append(menu)


def unregister():
    bpy.types.TOPBAR_MT_file_import.remove(menu)
    bpy.utils.unregister_class(IMPORT_SCENE_OT_uhud)
