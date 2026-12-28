"""Import a scene file as an exact copy: meshes, normals, colours, camera and look."""
bl_info = {
    "name": "UHUD scene import",
    "author": "UHUD",
    "version": (0, 3, 0),
    "blender": (3, 6, 0),
    "location": "File > Import > UHUD scene",
    "description": "Opens a scene file as a new scene, seen from the file's camera",
    "category": "Import-Export",
}

import importlib
import json
import math
import os

import bpy
from bpy.props import EnumProperty, StringProperty
from bpy_extras.io_utils import ImportHelper
from mathutils import Matrix, Vector

from . import reader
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


class Nodes:
    """Small helper to write arithmetic as shader nodes."""
    def __init__(self, tree):
        self.tree = tree

    def add(self, kind, **settings):
        node = self.tree.nodes.new(kind)
        for key, value in settings.items():
            setattr(node, key, value)
        return node

    def math(self, operation, a, b=None):
        node = self.add('ShaderNodeMath', operation=operation)
        for socket, value in zip(node.inputs, (a, b)):
            if value is None:
                continue
            if isinstance(value, (int, float)):
                socket.default_value = value
            else:
                self.tree.links.new(value, socket)
        return node.outputs[0]


def to_linear(n, shown):
    """the exact sRGB -> linear curve, because Blender converts back when it displays"""
    low = n.math('MULTIPLY', shown, 1/12.92)
    high = n.math('POWER', n.math('MULTIPLY', n.math('ADD', shown, 0.055), 1/1.055), 2.4)
    is_low = n.math('LESS_THAN', shown, 0.04045)
    return n.math('ADD', n.math('MULTIPLY', is_low, low), n.math('MULTIPLY', n.math('SUBTRACT', 1.0, is_low), high))


def painted_colour(n, painted, position):
    """Three sockets: the colour of this point of the surface (display numbers), by the file's rule.
    Coordinates are the object's own, so the colours stay on the object when it is moved."""
    links = n.tree.links
    here = n.add('ShaderNodeTexCoord').outputs['Object']
    side = n.add('ShaderNodeAttribute')
    side.attribute_name = 'uhud_side'
    side = side.outputs['Fac']

    def vector(operation, a, b):
        node = n.add('ShaderNodeVectorMath', operation=operation)
        for socket, value in zip(node.inputs, (a, b)):
            if isinstance(value, tuple):
                socket.default_value = value
            else:
                links.new(value, socket)
        return node.outputs['Value' if operation in ('DOT_PRODUCT', 'LENGTH') else 'Vector']

    def one(fill):
        kind, a, b, stops = fill
        if kind == 'solid':
            return list(stops[0][1])
        local = tuple((a[k] - position[k])*MM for k in range(3))
        offset = vector('SUBTRACT', here, local)
        if kind == 'linear':
            d = tuple((b[k] - a[k])*MM for k in range(3))
            t = n.math('DIVIDE', vector('DOT_PRODUCT', offset, d), max(sum(x*x for x in d), 1e-18))
        else:
            t = n.math('DIVIDE', vector('LENGTH', offset, (0.0, 0.0, 0.0)), max(b[0]*MM, 1e-9))
        out = list(stops[0][1])
        for (t0, _), (t1, c1) in zip(stops, stops[1:]):
            if t1 > t0:
                w = n.math('MINIMUM', n.math('MAXIMUM', n.math('DIVIDE', n.math('SUBTRACT', t, t0), t1 - t0), 0.0), 1.0)
            else:
                w = n.math('GREATER_THAN', t, t0 - 1e-6)
            out = [n.math('ADD', v, n.math('MULTIPLY', n.math('SUBTRACT', c1[i], v), w)) for i, v in enumerate(out)]
        return out

    fills = dict(painted)
    result = one(fills.pop(0))
    for number, fill in fills.items():
        other = one(fill)
        here_it_is = n.math('LESS_THAN', n.math('ABSOLUTE', n.math('SUBTRACT', side, float(number))), 0.5)
        result = [n.math('ADD', v, n.math('MULTIPLY', n.math('SUBTRACT', o, v), here_it_is)) for v, o in zip(result, other)]
    return result


def exact_material(name, color, light, painted=None, position=None):
    """Unlit material computing the viewer's shading, so the colours on screen are the same numbers."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.node_tree.nodes.clear()
    n = Nodes(mat.node_tree)
    geometry = n.add('ShaderNodeNewGeometry')
    intensity = light['ambient']
    for direction, strength in light['directional']:
        dot = n.add('ShaderNodeVectorMath', operation='DOT_PRODUCT')
        mat.node_tree.links.new(geometry.outputs['Normal'], dot.inputs[0])
        dot.inputs[1].default_value = direction
        lit = n.math('MINIMUM', n.math('MAXIMUM', dot.outputs['Value'], 0.0), 1.0)
        intensity = n.math('ADD', n.math('MULTIPLY', lit, strength), intensity)
    base = painted_colour(n, painted, position) if painted else color
    combine = n.add('ShaderNodeCombineXYZ')
    for i in range(3):
        tone = base[i]*1.05 if isinstance(base[i], float) else n.math('MULTIPLY', base[i], 1.05)
        shown = n.math('MINIMUM', n.math('MULTIPLY', intensity, tone), 1.0)
        mat.node_tree.links.new(to_linear(n, shown), combine.inputs[i])
    emission = n.add('ShaderNodeEmission')
    output = n.add('ShaderNodeOutputMaterial')
    mat.node_tree.links.new(combine.outputs[0], emission.inputs['Color'])
    mat.node_tree.links.new(emission.outputs[0], output.inputs['Surface'])
    mat.diffuse_color = [linear(c) for c in color] + [1.0]
    return mat


def editable_material(name, color, painted=None, position=None):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    base = [linear(c) for c in color] + [1.0]
    shader = mat.node_tree.nodes['Principled BSDF']
    shader.inputs['Base Color'].default_value = base
    shader.inputs['Roughness'].default_value = 0.6
    if painted:
        n = Nodes(mat.node_tree)
        combine = n.add('ShaderNodeCombineXYZ')
        for i, value in enumerate(painted_colour(n, painted, position)):
            if isinstance(value, float):
                combine.inputs[i].default_value = linear(value)
            else:
                mat.node_tree.links.new(to_linear(n, value), combine.inputs[i])
        mat.node_tree.links.new(combine.outputs[0], shader.inputs['Base Color'])
    mat.diffuse_color = base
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


def setup_scene(scene, light, look):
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


def import_scene(context, path, look):
    data = reader.read(path)                  # everything is checked before anything is created
    stem = os.path.splitext(os.path.basename(path))[0]
    scene = bpy.data.scenes.new(stem)
    setup_scene(scene, data['light'], look)
    collection = bpy.data.collections.new(stem)
    scene.collection.children.link(collection)

    collections = {'': collection}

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
        look_key = (color, painted, tuple(o['position']) if painted else None)
        if look_key not in materials:
            name = ('uhud %s' % o['name']) if painted else 'uhud #%02x%02x%02x' % tuple(round(c*255) for c in color)
            materials[look_key] = (exact_material(name, color, data['light'], painted, o['position']) if look == 'EXACT'
                                   else editable_material(name, color, painted, o['position']))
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

    make_camera(scene, collection, data['camera'], data['lo'], data['hi'])
    if look != 'EXACT':
        for i, (direction, strength) in enumerate(data['light']['directional']):
            sun = bpy.data.lights.new('sun %d' % (i + 1), 'SUN')
            sun.energy = strength*math.pi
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
    look: EnumProperty(name='Materials', default='EXACT', items=[
        ('EXACT', 'Exact look', 'Same colours and shading as the viewer (unlit materials)'),
        ('EDITABLE', 'Editable materials', 'Principled materials and two sun lamps, for further work')])

    def execute(self, context):
        try:
            scene, count = import_scene(context, self.filepath, self.look)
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
