"""The cogs on the home page.

Two cogs with different tooth sizes cannot mesh. The coral one between them carries both sizes.
Blender draws them with a transparent background, one picture per frame.

    python cogs.py OUTPUT_DIR [FIRST LAST]
"""
import sys
from math import acos, cos, pi, radians, sin, sqrt, tan, tau
from pathlib import Path

import bpy

out = Path(sys.argv[1])
FRAMES = 135
WIDTH, HEIGHT, SAMPLES = 1360, 920, 64

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def outline(teeth, module, steps=7):
    """The edge of a spur gear with involute teeth and a pressure angle of 20 degrees."""
    pitch, tip, root = teeth*module/2, (teeth/2+.96)*module, (teeth/2-1.2)*module
    base = pitch*cos(radians(20))
    involute = lambda r: tan(acos(min(1, base/r)))-acos(min(1, base/r))
    # Half the angle of a tooth where it touches the other gear, with a little play.
    half = pi/2/teeth-.018*module/pitch+involute(pitch)
    start = max(base, root)
    radii = [start+(tip-start)*i/steps for i in range(steps+1)]
    flank = [(root, half+.012*module/pitch*4)]+[(r, half-involute(r)) for r in radii]
    points = []
    for tooth in range(teeth):
        middle = tau*tooth/teeth
        points += [(r, middle-a) for r, a in flank]+[(r, middle+a) for r, a in reversed(flank)]
    return [(r*cos(a), r*sin(a)) for r, a in points]


def circle(radius, sides=128, x=0, y=0):
    return [(x+radius*cos(tau*i/sides), y+radius*sin(tau*i/sides)) for i in range(sides)]


def window(inner, outer, middle, width, corner=2.2, steps=8):
    """An opening between two spokes, with round corners. The spokes have parallel sides."""
    gap = tau/width[0]/2
    points = []
    def side(r):
        return gap-width[1]/2/r
    corners = [(inner, -1), (outer, -1), (outer, 1), (inner, 1)]
    for r, sign in corners:
        inward = 1 if r == inner else -1
        rc = r+inward*corner
        a = side(rc)-corner/rc
        cx, cy = rc*cos(middle+sign*a), rc*sin(middle+sign*a)
        # The corner turns from the spoke to the rim, or back.
        radial, along = middle+sign*a+(0 if inward < 0 else pi), middle+sign*a+sign*pi/2
        first, last = (along, radial) if (r, sign) in ((inner, 1), (outer, -1)) else (radial, along)
        turn = (last-first+pi) % tau-pi
        points += [(cx+corner*cos(first+turn*i/steps), cy+corner*sin(first+turn*i/steps)) for i in range(steps+1)]
        if (r, sign) in ((outer, -1), (inner, 1)):
            b = side(rc)-corner/rc
            span = [middle+(-b+2*b*i/24)*(1 if r == outer else -1) for i in range(1, 24)]
            points += [(r*cos(t), r*sin(t)) for t in span]
    return points


def metal(name, color, rough=.28, brushed=.75, metallic=1.0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    surface = nodes["Principled BSDF"]
    surface.inputs["Base Color"].default_value = (*color, 1)
    surface.inputs["Metallic"].default_value = metallic
    surface.inputs["Roughness"].default_value = rough
    surface.inputs["Anisotropic"].default_value = brushed
    tangent = nodes.new("ShaderNodeTangent")
    tangent.direction_type, tangent.axis = "RADIAL", "Z"
    links.new(tangent.outputs[0], surface.inputs["Tangent"])
    # Fine rings from the lathe.
    place, split, noise = nodes.new("ShaderNodeTexCoord"), nodes.new("ShaderNodeVectorMath"), nodes.new("ShaderNodeTexNoise")
    flat = nodes.new("ShaderNodeVectorMath")
    flat.operation, flat.inputs[1].default_value = "MULTIPLY", (1, 1, 0)
    split.operation = "LENGTH"
    links.new(place.outputs["Object"], flat.inputs[0])
    links.new(flat.outputs[0], split.inputs[0])
    noise.noise_dimensions = "1D"
    noise.inputs["Scale"].default_value = 5.5
    noise.inputs["Detail"].default_value = 3
    links.new(split.outputs["Value"], noise.inputs["W"])
    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = .05
    bump.inputs["Distance"].default_value = .3
    links.new(noise.outputs["Fac" if "Fac" in noise.outputs else 0], bump.inputs["Height"])
    links.new(bump.outputs[0], surface.inputs["Normal"])
    return mat


def plate(parent, contours, bottom, top, mat, bevel=.45):
    """A flat piece with its holes. All edges are broken, as on a machined part."""
    curve = bpy.data.curves.new("Plate", "CURVE")
    curve.dimensions, curve.fill_mode = "2D", "BOTH"
    curve.extrude, curve.bevel_depth, curve.bevel_resolution, curve.offset = (top-bottom)/2-bevel, bevel, 2, -bevel
    for points in contours:
        spline = curve.splines.new("POLY")
        spline.points.add(len(points)-1)
        for point, (x, y) in zip(spline.points, points):
            point.co = (x, y, 0, 1)
        spline.use_cyclic_u = True
    curve.materials.append(mat)
    obj = bpy.data.objects.new("Plate", curve)
    scene.collection.objects.link(obj)
    obj.parent, obj.location = parent, (0, 0, (top+bottom)/2)
    return obj


def cog(teeth, module, bottom, height, mat, spokes, steel, hub=11, rim=7.5, cut=True, post=0):
    """One gear: the toothed ring, a thinner web with openings and the hub."""
    body = bpy.data.objects.new("Cog", None)
    scene.collection.objects.link(body)
    ring = (teeth/2-1.2)*module-rim
    top = bottom+height
    plate(body, [outline(teeth, module), circle(ring)], bottom, top, mat)
    if cut:
        openings = [window(hub+4.5, ring-3, tau*(i+.5)/spokes, (spokes, 9)) for i in range(spokes)]
        plate(body, [circle(ring+1), *openings, circle(3)], bottom+height*.24, top-height*.24, mat, .35)
    else:
        plate(body, [circle(ring+1), circle(3)], bottom+height*.2, top-height*.2, mat, .35)
    plate(body, [circle(hub), circle(3)], bottom-.6, top+1.2, mat, .6)
    return body


def shaft(x, y, top, mat):
    base = bpy.data.objects.new("Shaft", None)
    scene.collection.objects.link(base)
    base.location = (x, y, 0)
    plate(base, [circle(5.2, 64)], 0, top, mat, .7)
    plate(base, [circle(7.4, 6)], top-4.6, top-1.6, mat, .35)
    return base


coral = metal("Coral", (.80, .058, .024), .24, .92)
navy = metal("Navy", (.014, .034, .053), .22, .92)
steel = metal("Steel", (.60, .63, .66), .21, .92)

# Tooth sizes in millimetres. The coral cog has a coarse ring below and a fine one on top.
COARSE, FINE = 4.4, 1.9
SOURCE, LOWER, UPPER, TARGET = 28, 24, 30, 75
LOW, HIGH, THICK = 5, 17.5, 9.5
to_source, to_target = radians(217), radians(27)

source = cog(SOURCE, COARSE, LOW, THICK, navy, 7, steel, hub=12)
middle = cog(LOWER, COARSE, LOW, THICK, coral, 6, steel, hub=13, cut=False)
upper = cog(UPPER, FINE, HIGH, THICK-1.5, coral, 6, steel, hub=10.5, rim=5, cut=False)
target = cog(TARGET, FINE, HIGH, THICK-1.5, steel, 5, steel, hub=12, rim=6)
upper.parent = middle
plate(middle, [circle(19), circle(3)], LOW+4, HIGH+2, coral, .5)
for i in range(6):
    a = tau*i/6
    screw = plate(upper, [circle(2.3, 32), circle(1.15, 6)], HIGH+2, HIGH+THICK-1.6, steel, .25)
    screw.location.x, screw.location.y = 15.8*cos(a), 15.8*sin(a)

far = (SOURCE+LOWER)*COARSE/2
source.location = (far*cos(to_source), far*sin(to_source), 0)
near = (UPPER+TARGET)*FINE/2
target.location = (near*cos(to_target), near*sin(to_target), 0)
for x, y, top in [(*source.location[:2], LOW+THICK+5), (0, 0, HIGH+THICK+4.5), (*target.location[:2], HIGH+THICK+4.5)]:
    shaft(x, y, top, steel)

# A tooth of the source points at a gap of the coral cog, and one of its upper teeth at a gap of the target.
first = {source: to_source+pi, middle: to_source-pi/LOWER, target: to_target+pi-pi/TARGET}
upper.rotation_euler.z = to_target-first[middle]


def turn(angle):
    """Turns the coral cog. The other two follow with the ratio of their teeth."""
    middle.rotation_euler.z = first[middle]+angle
    source.rotation_euler.z = first[source]-angle*LOWER/SOURCE
    target.rotation_euler.z = first[target]-angle*UPPER/TARGET


floor = bpy.data.meshes.new("Floor")
floor.from_pydata([(-900, -900, 0), (900, -900, 0), (900, 900, 0), (-900, 900, 0)], [], [(0, 1, 2, 3)])
ground = bpy.data.objects.new("Floor", floor)
scene.collection.objects.link(ground)
ground.is_shadow_catcher = True
# The page has no floor that metal could mirror.
ground.visible_glossy = False


def lamp(pos, size, power, tint=(1, 1, 1)):
    light = bpy.data.lights.new("Lamp", "AREA")
    light.shape, light.size, light.size_y, light.energy, light.color = "RECTANGLE", *size, power, tint
    obj = bpy.data.objects.new("Lamp", light)
    scene.collection.objects.link(obj)
    obj.location = pos
    aim(obj, (0, 0, 10))
    return obj


def aim(obj, point):
    from mathutils import Vector
    obj.rotation_euler = (Vector(point)-obj.location).to_track_quat("-Z", "Y").to_euler()


lamp((-300, 330, 520), (110, 330), 3.4e6)
lamp((620, 260, 330), (60, 420), 1.4e6, (.9, .95, 1))
lamp((90, -760, 330), (560, 40), 1.3e6, (1, .97, .94))
# Metal mirrors a dim room, while the floor gets even light, so that its shadows stay soft.
world = scene.world = bpy.data.worlds.new("Studio")
world.use_nodes = True
nodes, links = world.node_tree.nodes, world.node_tree.links
room = nodes["Background"]
rays, mix, place, axes, blend = (nodes.new("ShaderNode"+kind) for kind in ("LightPath", "MixRGB", "TexCoord", "SeparateXYZ", "ValToRGB"))
links.new(place.outputs["Generated"], axes.inputs[0])
links.new(axes.outputs["Z"], blend.inputs[0])
blend.color_ramp.elements[0].color, blend.color_ramp.elements[0].position = (.16, .18, .20, 1), .2
blend.color_ramp.elements[1].color, blend.color_ramp.elements[1].position = (.38, .41, .44, 1), 1
mix.inputs[1].default_value = (1.6, 1.6, 1.6, 1)
links.new(rays.outputs["Is Glossy Ray"], mix.inputs[0])
links.new(blend.outputs[0], mix.inputs[2])
links.new(mix.outputs[0], room.inputs[0])

camera = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
scene.collection.objects.link(camera)
scene.camera = camera
camera.data.lens, camera.data.clip_end = 87, 5000
camera.location = (-20, -600, 700)
aim(camera, (6, -6, 6))

scene.render.engine = "CYCLES"
if sys.platform == "darwin":
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "METAL"
    prefs.get_devices()
    scene.cycles.device = "GPU"
scene.cycles.samples = SAMPLES
scene.cycles.use_denoising = True
scene.cycles.max_bounces = 6
scene.render.film_transparent = True
scene.render.resolution_x, scene.render.resolution_y = WIDTH, HEIGHT
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
scene.view_settings.view_transform = "Khronos PBR Neutral"
scene.render.use_persistent_data = True

# Half a turn brings every cog into a position that looks like the first one.
TURN = pi


def ease(t):
    """Slow, steady, slow."""
    return t*t*t*(t*(6*t-15)+10)


for frame in range(FRAMES):
    turn(TURN*ease(frame/(FRAMES-1)))
    for wheel in first:
        wheel.keyframe_insert("rotation_euler", index=2, frame=frame)
scene.render.use_motion_blur = True
scene.render.motion_blur_shutter = .5

first_frame, last_frame = (int(value) for value in sys.argv[2:4]) if len(sys.argv) > 3 else (0, FRAMES-1)
for frame in range(first_frame, last_frame+1):
    scene.frame_set(frame)
    scene.render.filepath = str(out/f"{frame:03}.png")
    bpy.ops.render.render(write_still=True)
