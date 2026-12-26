"""Shapes, materials and light that all pictures of the home page share."""
import sys
from math import acos, cos, pi, radians, sin, tan, tau

import bpy
from mathutils import Vector

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def linear(color):
    """An sRGB color such as "ef4b30" in the linear values that Blender takes."""
    parts = [int(color[i:i+2], 16)/255 for i in (0, 2, 4)]
    return tuple(c/12.92 if c <= .04045 else ((c+.055)/1.055)**2.4 for c in parts)


def material(name, color, rough, metallic=0, coat=0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    surface = mat.node_tree.nodes["Principled BSDF"]
    for key, value in {"Base Color": (*linear(color), 1), "Metallic": metallic, "Roughness": rough,
                       "Coat Weight": coat, "Coat Roughness": .12}.items():
        surface.inputs[key].default_value = value
    return mat


cobalt = material("Cobalt", "0a50a0", .42, coat=.5)
slate = material("Slate", "9fb6c5", .42, coat=.5)
pale = material("Pale", "d3dde2", .42, coat=.5)
sky = material("Sky", "45aef7", .3, coat=.8)
paper = material("Paper", "eaf4ff", .5, coat=.3)
steel = material("Steel", "98a4ad", .3, metallic=1)
dark = material("Dark", "0b1830", .8)


def link(obj, parent=None, mat=None):
    scene.collection.objects.link(obj)
    obj.parent = parent
    if mat:
        obj.data.materials.append(mat)
    return obj


def empty(x=0, y=0, z=0):
    obj = link(bpy.data.objects.new("Group", None))
    obj.location = (x, y, z)
    return obj


def circle(radius, sides=96, x=0, y=0):
    return [(x+radius*cos(tau*i/sides), y+radius*sin(tau*i/sides)) for i in range(sides)]


def polygon(sides, size, corner, turn=0, steps=8):
    """A regular polygon with round corners. `size` is the distance from the middle to a side."""
    inner = (size-corner)/cos(pi/sides)
    return [(inner*cos(middle)+corner*cos(a), inner*sin(middle)+corner*sin(a))
            for i in range(sides) for middle in [turn+tau*(i+.5)/sides]
            for a in [middle+(j/steps-.5)*tau/sides for j in range(steps+1)]]


def slab(width, height, corner, steps=8):
    """A rectangle with round corners."""
    return [(x*(width/2-corner)+corner*cos(a), y*(height/2-corner)+corner*sin(a))
            for i, (x, y) in enumerate(((1, 1), (-1, 1), (-1, -1), (1, -1)))
            for a in [pi/2*(i+j/steps) for j in range(steps+1)]]


def blunt(points, corner, steps=6):
    """A polygon with round corners. `corner` is how far before a corner the bend starts."""
    out = []
    for i, point in enumerate(points):
        middle, before, after = Vector(point), Vector(points[i-1]), Vector(points[(i+1) % len(points)])
        a, b = middle+(before-middle).normalized()*corner, middle+(after-middle).normalized()*corner
        out += [tuple((1-t)**2*a+2*t*(1-t)*middle+t*t*b) for t in [j/steps for j in range(steps+1)]]
    return out


def gear(teeth, module, steps=7):
    """The edge of a spur gear with involute teeth and a pressure angle of 20 degrees."""
    pitch, tip, root = teeth*module/2, (teeth/2+.92)*module, (teeth/2-1.15)*module
    base = pitch*cos(radians(20))
    involute = lambda r: tan(acos(min(1, base/r)))-acos(min(1, base/r))
    # Half the angle of a tooth where it touches the other gear, with a little play.
    half = pi/2/teeth-.03*module/pitch+involute(pitch)
    start = max(base, root)
    radii = [start+(tip-start)*i/steps for i in range(steps+1)]
    flank = [(root, half+.05*module/pitch)]+[(r, half-involute(r)) for r in radii]
    return [(r*cos(a), r*sin(a)) for tooth in range(teeth) for middle in [tau*tooth/teeth]
            for r, a in [(r, middle-a) for r, a in flank]+[(r, middle+a) for r, a in reversed(flank)]]


def moved(points, x, y, turn=0):
    return [(x+px*cos(turn)-py*sin(turn), y+px*sin(turn)+py*cos(turn)) for px, py in points]


def plate(contours, bottom, top, mat, bevel=.8, parent=None):
    """A flat piece with its holes and soft edges."""
    curve = bpy.data.curves.new("Plate", "CURVE")
    curve.dimensions, curve.fill_mode = "2D", "BOTH"
    curve.extrude, curve.bevel_depth, curve.bevel_resolution, curve.offset = (top-bottom)/2-bevel, bevel, 3, -bevel
    for points in contours:
        spline = curve.splines.new("POLY")
        spline.points.add(len(points)-1)
        for point, (x, y) in zip(spline.points, points):
            point.co = (x, y, 0, 1)
        spline.use_cyclic_u = True
    obj = link(bpy.data.objects.new("Plate", curve), parent, mat)
    obj.location.z = (top+bottom)/2
    return obj


def rod(points, radius, mat, parent=None):
    """A bent wire through the points."""
    curve = bpy.data.curves.new("Rod", "CURVE")
    curve.dimensions, curve.bevel_depth, curve.bevel_resolution, curve.use_fill_caps = "3D", radius, 5, True
    spline = curve.splines.new("POLY")
    spline.points.add(len(points)-1)
    for point, place in zip(spline.points, points):
        point.co = (*place, 1)
    spline.use_smooth = True
    return link(bpy.data.objects.new("Rod", curve), parent, mat)


def ball(radius, mat, parent=None):
    bpy.ops.mesh.primitive_uv_sphere_add(radius=radius, segments=64, ring_count=32)
    obj = bpy.context.object
    bpy.ops.object.shade_smooth()
    obj.data.materials.append(mat)
    obj.parent = parent
    return obj


# One step moves every cog by four teeth, which is the distance between two pockets.
MODULE, STEP = 4.6, 4
FLOOR, FACE, RIM = 9, 14, 16
SIZES = {"json": (0, 10.6), "csv": (4, 9.6), "xml": (3, 7.6)}


def pocket(kind, play=1.1):
    sides, size = SIZES[kind]
    return polygon(sides, size+play, 2.6, pi/sides if sides == 4 else 0) if sides else circle(size+play, 64)


def piece(kind):
    """A piece stands on the origin of its group."""
    group = empty()
    sides, size = SIZES[kind]
    if sides:
        plate([polygon(sides, size, 2.4, pi/sides if sides == 4 else 0)], 0, 2*size if sides == 4 else 17, sky, 1.5, group)
    else:
        ball(size, sky, group).location.z = size
    return group


class Cog:
    def __init__(self, pockets, mat, place, turn, kind=None, ring=0, shift=0):
        """`turn` is 1 or -1, and `shift` turns the pockets against the teeth."""
        teeth = pockets*STEP
        self.radius, self.step, self.group, self.kind = teeth*MODULE/2, turn*tau/pockets, empty(*place), kind
        inner, self.track = self.radius-2.1*MODULE, ring
        plate([gear(teeth, MODULE), circle(inner)], 5, RIM, mat, .9, self.group)
        plate([circle(inner+1)], 5.6, FLOOR, mat, .4, self.group)
        holes = [moved(pocket(kind), *(ring*cos(a), ring*sin(a)) , a) for i in range(pockets) for a in [shift+tau*i/pockets]] if kind else []
        plate([circle(inner+1), *holes], FLOOR-.5, FACE, mat, .7, self.group)
        plate([circle(9)], FACE-1, FACE+3, mat, 1, self.group)
        plate([circle(4.6, 48)], FACE, FACE+7, steel, 1.2, self.group)

    def at(self, angle, z=FLOOR):
        x, y, _ = self.group.location
        return Vector((x+self.track*cos(angle), y+self.track*sin(angle), z))


def aim(obj, point):
    obj.rotation_euler = (Vector(point)-obj.location).to_track_quat("-Z", "Y").to_euler()


def lamp(pos, size, power, tint=(1, 1, 1)):
    light = bpy.data.lights.new("Lamp", "AREA")
    light.shape, light.size, light.size_y, light.energy, light.color = "RECTANGLE", *size, power, tint
    obj = link(bpy.data.objects.new("Lamp", light))
    obj.location = pos
    aim(obj, (0, 0, 10))


def studio(width, height, samples, location, target, lens):
    """Light, camera and a floor that only shows shadows."""
    floor = bpy.data.meshes.new("Floor")
    floor.from_pydata([(-900, -900, 0), (900, -900, 0), (900, 900, 0), (-900, 900, 0)], [], [(0, 1, 2, 3)])
    ground = link(bpy.data.objects.new("Floor", floor))
    ground.is_shadow_catcher, ground.visible_glossy = True, False
    lamp((-330, 330, 520), (260, 330), 3.6e6, (1, .98, .95))
    lamp((620, 160, 330), (160, 420), .9e6, (.92, .96, 1))
    world = scene.world = bpy.data.worlds.new("Studio")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (.92, .95, 1, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = .75
    camera = scene.camera = link(bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera")))
    camera.data.lens, camera.data.clip_end = lens, 5000
    camera.location = location
    aim(camera, target)
    scene.render.engine = "CYCLES"
    if sys.platform == "darwin":
        prefs = bpy.context.preferences.addons["cycles"].preferences
        prefs.compute_device_type = "METAL"
        prefs.get_devices()
        scene.cycles.device = "GPU"
    scene.cycles.samples, scene.cycles.use_denoising, scene.cycles.max_bounces = samples, True, 6
    scene.render.film_transparent, scene.render.use_persistent_data = True, True
    scene.render.resolution_x, scene.render.resolution_y = width, height
    scene.render.image_settings.file_format, scene.render.image_settings.color_mode = "PNG", "RGBA"
    scene.view_settings.view_transform = "Khronos PBR Neutral"


def draw(path):
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)
