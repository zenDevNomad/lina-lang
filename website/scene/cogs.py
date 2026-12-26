"""The machine at the top of the home page.

Pieces of one shape ride in on the slate cog, hop into the open letter and leave it in
the shape that fits the pale cog. Blender draws one step, in which every piece takes the
place of the one before it, so the film can repeat without a visible seam.

    python cogs.py OUTPUT_DIR SOURCE TARGET [FIRST LAST]

SOURCE and TARGET are json, csv or xml.
"""
import sys
from os import environ
from math import cos, pi, radians, sin, tau
from pathlib import Path

import bpy
from mathutils import Vector

from toy import (MODULE, RIM, STEP, Cog, blunt, circle, cobalt, dark, draw, empty, pale, paper, piece, plate, rod, sky,
                 slab, slate, steel, studio)

FRAMES = 40
out, source, target = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
SCALE = float(environ.get("SCALE", 1))

to_slate, to_pale = radians(212), radians(24)
SLATE, COBALT, PALE = 7, 5, 8
reach = lambda a, b: (a+b)*STEP*MODULE/2
place = lambda angle, far: (far*cos(angle), far*sin(angle), 0)
# The slate and the pale cog turn counterclockwise, the cobalt one clockwise.
RIDE_IN, RIDE_OUT = 4, 2
HOP, WAIT, LAND = .42, .3, .42
give, take = to_slate-pi, to_pale-pi
rest_slate = give+pi/(SLATE*STEP)                     # a gap of the slate cog faces a tooth of the cobalt one
# The cobalt cog has no tooth in the direction of the pale one, so the gap there is turned as well.
rest_pale = take+pi/(PALE*STEP)-(to_slate-to_pale) % (tau/(COBALT*STEP))*COBALT/PALE
# When a piece reaches the pale cog, a pocket has to be there.
arrive = RIDE_IN+HOP+WAIT+LAND
wheel_in = Cog(SLATE, slate, place(to_slate, reach(SLATE, COBALT)), 1, source, 41, give-rest_slate)
wheel_out = Cog(PALE, pale, place(to_pale, reach(COBALT, PALE)), 1, target, 49.5, take-arrive*tau/PALE-rest_pale)
wheel_mid = Cog(COBALT, cobalt, (0, 0, 0), -1)


def solid(obj):
    """Turns a plate into a mesh, because only meshes can be cut."""
    for other in bpy.context.selected_objects:
        other.select_set(False)
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.convert(target="MESH")
    return bpy.context.object


WIDE, DEEP, HIGH, TURN, OPEN = 66, 34, 46, radians(13), radians(72)


def machine():
    """The open letter from the logo. It stands still over its cog, takes pieces at the side and lets them out at the top."""
    letter = empty(0, 0, RIM+1)
    letter.rotation_euler.z = TURN
    body = solid(plate([slab(WIDE, HIGH, 6)], -DEEP/2, DEEP/2, cobalt, 2.2, letter))
    body.location, body.rotation_euler = (0, 0, HIGH/2), (pi/2, 0, 0)
    body.data.materials.append(dark)
    top = solid(plate([slab(WIDE-10, DEEP-8.5, 5)], 8, HIGH+8, dark, .01, letter))
    side = solid(plate([circle(12.9)], -13, 13, dark, .01, letter))
    side.location, side.rotation_euler = (-WIDE/2, 0, 17), (0, pi/2, 0)
    for cutter in (top, side):
        cut = body.modifiers.new("Cut", "BOOLEAN")
        cut.operation, cut.object, cut.solver = "DIFFERENCE", cutter, "EXACT"
        cutter.hide_render = True
    # A ring around the opening at the side.
    collar = plate([circle(15.6), circle(12.8)], -1, 2, steel, .8, letter)
    collar.location, collar.rotation_euler = (-WIDE/2, 0, 17), (0, -pi/2, 0)
    front = empty(0, -DEEP/2+.4, HIGH/2)
    front.parent, front.rotation_euler = letter, (pi/2, 0, 0)
    w, h = WIDE-5, HIGH-4
    plate([blunt([(-w*.48, h*.47), (0, -h*.2), (w*.48, h*.47)], w*.07)], 0, 1.8, paper, .6, front)
    plate([blunt([(-w*.31, h*.47), (0, h*.06), (w*.31, h*.47)], w*.05)], 1, 3, sky, .5, front)
    flap = empty(0, DEEP/2-1, HIGH-2.5)
    flap.parent, flap.rotation_euler = letter, (OPEN, 0, 0)
    plate([blunt([(-WIDE*.47, 0), (WIDE*.47, 0), (0, 31)], 6)], 0, 3, cobalt, .9, flap)
    plate([blunt([(-WIDE*.38, 2), (WIDE*.38, 2), (0, 26)], 5)], 2.4, 3.8, paper, .5, flap)
    return letter, flap


letter, flap = machine()

# How many steps before and after the first cog a piece can be in the picture.
BEFORE, AFTER = 14, 13
pieces = [(piece(source), piece(target)) for _ in range(BEFORE+AFTER)]
angle_in = give-RIDE_IN*tau/SLATE
entry, leave = wheel_in.at(angle_in), wheel_out.at(take+RIDE_OUT*tau/PALE)


def lane(a, b, c, count=60):
    """A bend from a over b to c."""
    return [(1-t)**2*Vector(a)+2*t*(1-t)*Vector(b)+t*t*Vector(c) for t in [i/count for i in range(count+1)]]


def along(points, distance):
    for a, b in zip(points, points[1:]):
        length = (b-a).length
        if distance <= length:
            return a.lerp(b, distance/length), (b-a).normalized()
        distance -= length
    return points[-1]+(points[-1]-points[-2]).normalized()*distance, (points[-1]-points[-2]).normalized()


# Both lanes start at the machine and lead out of the picture.
lane_in = lane(entry+Vector((-8, 14, 12)), entry+Vector((-26, 110, 18)), entry+Vector((96, 430, 40)))
lane_out = lane(leave+Vector((9, -24, 3)), leave+Vector((26, -78, -5)), leave+Vector((170, -160, -7)))
GAP_IN, GAP_OUT = 30, 30


def rails(points, gap, drop, radius=1.8):
    for sign in (-1, 1):
        line = []
        for i, p in enumerate(points):
            ahead = (points[min(i+1, len(points)-1)]-points[max(i-1, 0)]).normalized()
            line.append(p+ahead.cross(Vector((0, 0, 1))).normalized()*gap*sign-Vector((0, 0, drop)))
        rod(line, radius, steel)


rails(lane_in, 6, -1.2)
rails(lane_out, 6, 1.5)
for points, n in ((lane_in, 16), (lane_out, 18)):
    p = points[n]
    if p.z > 8:
        rod([(p.x, p.y, 0), (p.x, p.y, p.z)], 1.6, steel)


def hop(a, b, t, height):
    return a.lerp(b, t)+Vector((0, 0, height*4*t*(1-t)))


def pose(s):
    """Where a piece is after `s` steps: whether it has its new shape, its place and its turn."""
    if s < 0:
        p, ahead = along(lane_in, -s*GAP_IN)
        if s > -.3:
            t = 1+s/.3
            p = hop(along(lane_in, .3*GAP_IN)[0], entry, t, 3)
        return False, p, angle_in
    if s < RIDE_IN:
        a = angle_in+s*tau/SLATE
        return False, wheel_in.at(a), a
    s -= RIDE_IN
    if s < HOP:
        # The bend ends in the direction of the opening at the side.
        t, side = s/HOP, Vector((cos(TURN), sin(TURN), 0))
        a, b, c = wheel_in.at(give), Vector((0, 0, RIM+15))-side*62, Vector((0, 0, RIM+7.5))-side*16
        return False, (1-t)**2*a+2*t*(1-t)*b+t*t*c, give+(TURN-give)*min(1, 2*t)
    s -= HOP
    if s < WAIT:
        return None, Vector(), 0
    s -= WAIT
    if s < LAND:
        t = s/LAND
        return True, hop(Vector((0, 0, RIM+20)), wheel_out.at(take), t, 56), take
    s -= LAND
    if s < RIDE_OUT:
        a = take+s*tau/PALE
        return True, wheel_out.at(a), a
    s -= RIDE_OUT
    exit_angle = take+RIDE_OUT*tau/PALE
    if s < .3:
        t = s/.3
        return True, hop(leave, along(lane_out, .3*GAP_OUT)[0], t, 9), exit_angle
    p, ahead = along(lane_out, s*GAP_OUT)
    return True, p, exit_angle


def show(phase):
    wheel_in.group.rotation_euler.z = rest_slate+phase*wheel_in.step
    wheel_mid.group.rotation_euler.z = to_slate+phase*wheel_mid.step
    wheel_out.group.rotation_euler.z = rest_pale+phase*wheel_out.step
    for i, pair in enumerate(pieces):
        fresh, place, angle = pose(phase+i-BEFORE)
        for shape, part in zip((False, True), pair):
            hidden = shape != fresh
            part.location, part.rotation_euler = place, (0, 0, angle)
            for obj in part.children:
                obj.hide_render = hidden
    # The letter gives out a piece with a small hiccup, and its flap swings back.
    since = (phase-(HOP+WAIT)) % 1
    wobble = .07*sin(since*tau*2.2)*max(0, 1-since*2.2) if since < .46 else 0
    letter.scale = (1-wobble*.5, 1-wobble*.5, 1+wobble)
    flap.rotation_euler.x = OPEN-3*wobble


studio(round(1360*SCALE), round(920*SCALE), int(64*min(1, SCALE*1.2)), (-20, -640, 700), (12, -9, 12), 80)
first, last = (int(value) for value in sys.argv[4:6]) if len(sys.argv) > 4 else (0, FRAMES-1)
for frame in range(first, last+1):
    show(frame/FRAMES)
    draw(out/f"{frame:03}.png")
