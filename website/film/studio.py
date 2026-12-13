"""Small Blender studio for the Lina film. All distances in scene units."""

from math import cos, sin, tau

import os

import bpy
from mathutils import Vector

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.max_bounces = 5
scene.cycles.diffuse_bounces = 2
scene.cycles.glossy_bounces = 3
scene.cycles.use_denoising = True
scene.render.use_persistent_data = True
scene.render.film_transparent = True
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
scene.render.image_settings.compression = 12
scene.render.resolution_percentage = 100
scene.view_settings.view_transform = "Khronos PBR Neutral"
cycles = bpy.context.preferences.addons["cycles"].preferences
for backend in (() if os.environ.get("CPU") else ("METAL", "OPTIX", "CUDA", "HIP")):
    try:
        cycles.compute_device_type = backend
    except TypeError:
        continue
    cycles.refresh_devices()
    if any(d.type == backend for d in cycles.devices):
        scene.cycles.device = "GPU"
        for device in cycles.devices:
            device.use = device.type == backend
        break


def color(code):
    return tuple((int(code[i:i+2], 16) / 255) ** 2.2 for i in (0, 2, 4)) + (1,)


def material(name, code, roughness=.43, metal=0, coat=0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    inputs = m.node_tree.nodes.get("Principled BSDF").inputs
    inputs["Base Color"].default_value = color(code)
    inputs["Metallic"].default_value = metal
    inputs["Roughness"].default_value = roughness
    inputs["Coat Weight"].default_value = coat
    inputs["Coat Roughness"].default_value = .18
    return m


def node(name, parent=None, pos=(0, 0, 0), data=None):
    obj = bpy.data.objects.new(name, data)
    scene.collection.objects.link(obj)
    obj.location = pos
    obj.parent = parent
    return obj


def mesh(name, parent, vertices, faces, mat, smooth=True):
    data = bpy.data.meshes.new(name)
    data.from_pydata(vertices, [], faces)
    data.update()
    obj = node(name, parent, data=data)
    data.materials.append(mat)
    if smooth:
        data.polygons.foreach_set("use_smooth", [True] * len(data.polygons))
    return obj


def bevel(obj, radius, segments=4):
    mod = obj.modifiers.new("Edge", "BEVEL")
    mod.width = radius
    mod.segments = segments
    mod.harden_normals = True
    return obj


def box(parent, pos, size, mat, radius=.015, rot=(0, 0, 0)):
    x, y, z = (s / 2 for s in size)
    vertices = [(i*x, j*y, k*z) for k in (-1, 1) for i, j in ((-1,-1), (1,-1), (1,1), (-1,1))]
    faces = [(3,2,1,0), (4,5,6,7), (0,1,5,4), (1,2,6,5), (2,3,7,6), (3,0,4,7)]
    obj = mesh("Block", parent, vertices, faces, mat, False)
    obj.location = pos
    obj.rotation_euler = rot
    return bevel(obj, radius) if radius else obj


def rings(parent, sections, mat, name="Profile", caps=True):
    n = len(sections[0])
    faces = [(i+j, i+(j+1)%n, i+(j+1)%n+n, i+j+n)
             for i in range(0, (len(sections)-1)*n, n) for j in range(n)]
    if caps:
        faces.extend([tuple(reversed(range(n))), tuple(range((len(sections)-1)*n, len(sections)*n))])
    return mesh(name, parent, [v for ring in sections for v in ring], faces, mat)


def turned(parent, profile, mat, sides=64):
    obj = rings(parent, [
        [(x, y*cos(tau*j/sides), h+z*sin(tau*j/sides)) for j in range(sides)]
        for x, y, z, h in profile
    ], mat)
    return obj


def oval(parent, pos, radii, mat, rot=(0, 0, 0), sides=40):
    angles = [(i / (sides//2) - .5) * 3.14 for i in range(sides//2+1)]
    obj = turned(parent, [(radii[0]*sin(a), radii[1]*cos(a), radii[2]*cos(a), 0)
                          for a in angles], mat, sides)
    obj.location = pos
    obj.rotation_euler = rot
    return obj


def rod(parent, a, b, radius, mat, edge=0, sides=24):
    start, end = Vector(a), Vector(b)
    delta = end - start
    h = delta.length/2
    obj = turned(parent, [(-h, radius, radius, 0), (h, radius, radius, 0)], mat, sides)
    obj.location = (start + end)/2
    obj.rotation_euler = delta.to_track_quat("X", "Z").to_euler()
    for poly in obj.data.polygons[-2:]:
        poly.use_smooth = False
    return bevel(obj, edge) if edge else obj


def tube(parent, points, radius, mat, loop=False):
    data = bpy.data.curves.new("Stroke", "CURVE")
    data.dimensions = "3D"
    data.resolution_u = 10
    data.bevel_depth = radius
    data.bevel_resolution = 3
    data.use_fill_caps = True
    line = data.splines.new("BEZIER")
    line.bezier_points.add(len(points)-1)
    line.use_cyclic_u = loop
    for point, co in zip(line.bezier_points, points):
        point.co = co
        point.handle_left_type = point.handle_right_type = "AUTO"
    obj = node("Line", parent, data=data)
    data.materials.append(mat)
    return obj


def hoop(parent, pos, size, radius, mat, rot=(0, 0, 0)):
    obj = tube(parent, [(0, size[0]*cos(tau*i/16), size[1]*sin(tau*i/16)) for i in range(16)],
               radius, mat, True)
    obj.location = pos
    obj.rotation_euler = rot
    return obj


def point_at(obj, position, target, roll=0):
    obj.location = position
    obj.rotation_euler = (Vector(target)-Vector(position)).to_track_quat("-Z", "Y").to_euler()
    obj.rotation_euler.rotate_axis("Z", roll)


def panel(name, pos, strength, tint, width, height):
    light = bpy.data.lights.new(name, "AREA")
    light.energy = strength
    light.color = color(tint)[:3]
    light.shape = "RECTANGLE"
    light.size, light.size_y = width, height
    obj = node(name, data=light)
    point_at(obj, pos, (0,0,0))


scene.world = bpy.data.worlds.new("Sky")
scene.world.use_nodes = True
sky = scene.world.node_tree.nodes.get("Background").inputs
sky["Color"].default_value = color("d5e7ff")
sky["Strength"].default_value = .68
panel("Window", (-4, -4.5, 6), 740, "fff4e3", 5, 3)
panel("Sun", (2.5, 3.5, 4.5), 940, "fff3dc", 3, 3)
panel("Rim", (-1, 5, -.8), 200, "baddff", 5, 1.5)
camera = node("Camera", data=bpy.data.cameras.new("Lina"))
camera.data.lens = 52
scene.camera = camera


def render(destination, width, height, samples):
    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.cycles.samples = samples
    scene.render.filepath = str(destination)
    bpy.ops.render.render(write_still=True)
