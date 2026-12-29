"""One-off measurement: how Blender 3.6 'Filmic' shows a linear grey. Printed as a table."""
import bpy, sys
scene = bpy.context.scene
for o in list(bpy.data.objects): bpy.data.objects.remove(o)
cam = bpy.data.objects.new('c', bpy.data.cameras.new('c')); scene.collection.objects.link(cam); scene.camera = cam
world = bpy.data.worlds.new('w'); world.use_nodes = True; scene.world = world
scene.render.engine = 'CYCLES'; scene.cycles.samples = 1
scene.render.resolution_x = scene.render.resolution_y = 4
scene.render.dither_intensity = 0
scene.display_settings.display_device = 'sRGB'
scene.view_settings.view_transform = 'Filmic'
scene.render.image_settings.color_depth = '16'
values = []
for i in range(0, 65):
    stops = -10 + i*0.25
    x = 2.0**stops
    world.node_tree.nodes['Background'].inputs['Color'].default_value = (x, x, x, 1)
    scene.render.filepath = sys.argv[-1] + '/p.png'
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(scene.render.filepath)
    img.colorspace_settings.name = 'Raw'
    values.append(round(img.pixels[0], 4)); bpy.data.images.remove(img)
print('TONE_TABLE', values)
