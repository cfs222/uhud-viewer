"""Lighting of a file -> Blender lamps, sky, exposure, tone, haze and glow.
Units: strength 1 = a white surface facing the light shows as white radiance 1 (lamps: at `reach` from them)."""
import math

import bpy
from mathutils import Matrix, Vector

MM = 0.001
# Blender 3.6 "Filmic": screen value for linear 2**-10 .. 2**6 in quarter stops (measured)
FILMIC = [0.0226, 0.0266, 0.0302, 0.0334, 0.0373, 0.0416, 0.0465, 0.0521, 0.0586, 0.066, 0.0745, 0.0838, 0.0939, 0.1054, 0.1184,
    0.1319, 0.1467, 0.1625, 0.1806, 0.2004, 0.2219, 0.244, 0.2664, 0.289, 0.3126, 0.341, 0.3689, 0.3993, 0.4337, 0.4707, 0.5093,
    0.5448, 0.579, 0.6133, 0.6466, 0.6781, 0.7057, 0.7274, 0.7501, 0.7726, 0.793, 0.8184, 0.8413, 0.8615, 0.8799, 0.8971, 0.9131,
    0.9273, 0.9397, 0.9508, 0.9608, 0.9695, 0.977, 0.9834, 0.9888, 0.9932, 0.9968, 0.9996, 1.0]


def linear(c):
    return c/12.92 if c <= 0.04045 else ((c + 0.055)/1.055) ** 2.4


def untone(screen, tone):
    """the linear light that shows as this screen colour"""
    if tone != 'filmic':
        return linear(screen)
    if screen < FILMIC[0]:
        return screen/FILMIC[0]*2.0**-10
    for k in range(1, len(FILMIC)):
        if screen <= FILMIC[k]:
            t = (screen - FILMIC[k - 1])/(FILMIC[k] - FILMIC[k - 1])
            return 2.0**(-10 + 0.25*(k - 1 + t))
    return 2.0**(-10 + 0.25*(len(FILMIC) - 1))


def world(scene, data, studio_group):
    """the camera sees the written background; light and reflections come from the sky"""
    sky = data['sky']
    made = bpy.data.worlds.new(scene.name + ' world')
    made.use_nodes = True
    tree = made.node_tree
    tree.nodes.clear()

    def add(kind, x, y, **settings):
        node = tree.nodes.new(kind)
        node.location = (x, y)
        for key, value in settings.items():
            setattr(node, key, value)
        return node

    tint = tuple(linear(c)*sky['strength'] for c in sky['color'])
    seen = tuple(untone(c, data['tone'])/2.0**data['exposure'] for c in data['background'])
    mix = add('ShaderNodeMixRGB', 450, 0, label='camera sees the background')
    mix.inputs['Color1'].default_value = tint + (1.0,)
    mix.inputs['Color2'].default_value = seen + (1.0,)
    tree.links.new(add('ShaderNodeLightPath', 200, 350).outputs['Is Camera Ray'], mix.inputs['Fac'])
    if sky['studio']:
        studio = add('ShaderNodeGroup', 0, -200, label='studio')
        studio.node_tree = studio_group()
        colored = add('ShaderNodeVectorMath', 220, -200, operation='MULTIPLY', label='sky colour and strength')
        colored.inputs[1].default_value = tuple(v/0.45 for v in tint)
        tree.links.new(studio.outputs[0], colored.inputs[0])
        tree.links.new(colored.outputs[0], mix.inputs['Color1'])
    shader = add('ShaderNodeBackground', 700, 0)
    tree.links.new(mix.outputs[0], shader.inputs['Color'])
    tree.links.new(shader.outputs[0], add('ShaderNodeOutputWorld', 920, 0).inputs['Surface'])
    made.color = seen
    scene.world = made


def lamp(collection, d):
    light = bpy.data.lights.new(d['name'], d['type'].upper())
    light.color = [linear(c) for c in d['color']]
    obj = bpy.data.objects.new(d['name'], light)
    if d['type'] == 'sun':
        light.energy = d['strength']*math.pi
        light.angle = math.radians(d['softness'])
        obj.rotation_euler = Vector(d['to_light']).normalized().to_track_quat('Z', 'Y').to_euler()
    else:
        reach = d['reach']*MM
        aim = Vector(d['direction']).normalized()
        place = Vector(d['position'])*MM
        if d['type'] == 'area':
            light.energy = d['strength']*math.pi**2*reach**2
            light.shape = 'RECTANGLE'
            light.size, light.size_y = d['size'][0]*MM, d['size'][1]*MM
            x, z = Vector(d['u']).normalized(), -aim
            obj.matrix_world = Matrix.Translation(place) @ Matrix((x, z.cross(x), z)).transposed().to_4x4()
        else:
            light.energy = d['strength']*4*math.pi**2*reach**2
            light.shadow_soft_size = d['size']*MM
            obj.location = place
            obj.rotation_euler = aim.to_track_quat('-Z', 'Y').to_euler()
        if d['type'] == 'spot':
            light.spot_size = math.radians(d['angle'])
            light.spot_blend = d['soft']
    if not d['shadow']:
        light.use_shadow = False
        light.cycles.cast_shadow = False
    obj.visible_camera = False
    collection.objects.link(obj)
    return obj


def haze(scene, collection, amount, lo, hi):
    """a box of thin mist around the scene: beams and halos become visible"""
    size = [(hi[i] - lo[i])*MM for i in range(3)]
    diagonal = max(math.sqrt(sum(s*s for s in size)), 1e-3)
    a = [lo[i]*MM - 0.25*diagonal for i in range(3)]
    b = [hi[i]*MM + 0.25*diagonal for i in range(3)]
    points = [(b[0] if i & 1 else a[0], b[1] if i & 2 else a[1], b[2] if i & 4 else a[2]) for i in range(8)]
    faces = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    mesh = bpy.data.meshes.new('haze')
    mesh.from_pydata(points, [], faces)
    mat = bpy.data.materials.new('uhud haze')
    mat.use_nodes = True
    tree = mat.node_tree
    tree.nodes.clear()
    volume = tree.nodes.new('ShaderNodeVolumeScatter')
    volume.inputs['Density'].default_value = amount/diagonal
    volume.inputs['Anisotropy'].default_value = 0.3
    out = tree.nodes.new('ShaderNodeOutputMaterial')
    out.location = (260, 0)
    tree.links.new(volume.outputs[0], out.inputs['Volume'])
    mesh.materials.append(mat)
    obj = bpy.data.objects.new('haze', mesh)
    obj.display_type = 'BOUNDS'
    obj.hide_select = True
    collection.objects.link(obj)


def glow(scene, amount):
    """bright things bleed light around them (compositor)"""
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    layers = tree.nodes.new('CompositorNodeRLayers')
    layers.scene = scene
    glare = tree.nodes.new('CompositorNodeGlare')
    glare.location = (320, 0)
    glare.glare_type, glare.quality, glare.size, glare.threshold = 'FOG_GLOW', 'HIGH', 7, 1.0
    glare.mix = amount - 1.0
    out = tree.nodes.new('CompositorNodeComposite')
    out.location = (640, 0)
    tree.links.new(layers.outputs['Image'], glare.inputs['Image'])
    tree.links.new(glare.outputs['Image'], out.inputs['Image'])


def apply(scene, collection, data, lo, hi, objects, engine, studio_group):
    """objects = {name: Blender object}"""
    scene.view_settings.view_transform = 'Filmic' if data['tone'] == 'filmic' else 'Standard'
    scene.view_settings.exposure = data['exposure']
    scene.render.dither_intensity = 1.0
    world(scene, data, studio_group)
    for d in data['lights']:
        lamp(collection, d)
        for name in d['ignore']:
            # a lamp inside a solid part (a bulb in its globe): that part must not shade it
            if d['type'] == 'area' and name in objects:
                corners = [objects[name].matrix_basis @ Vector(c) for c in objects[name].bound_box]
                p = Vector(d['position'])*MM
                if not all(min(c[i] for c in corners) <= p[i] <= max(c[i] for c in corners) for i in range(3)):
                    continue                       # a window light stands outside its window already
            objects[name].visible_shadow = False
    if data['haze']:
        haze(scene, collection, data['haze'], lo, hi)
    if data['glow']:
        glow(scene, data['glow'])
    cycles, eevee = scene.cycles, scene.eevee
    cycles.samples, cycles.preview_samples = 256, 48
    cycles.use_denoising = cycles.use_preview_denoising = True
    eevee.use_soft_shadows = eevee.use_gtao = True
    eevee.use_ssr = eevee.use_ssr_refraction = True
    eevee.use_bloom = data['glow'] > 0
    eevee.shadow_cube_size, eevee.shadow_cascade_size = '1024', '2048'
    scene.render.engine = 'CYCLES' if engine == 'CYCLES' else 'BLENDER_EEVEE'
