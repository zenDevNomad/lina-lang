"""Paint the biplane: baked.npz from biplane.py becomes color, normal and surface maps.
The skin of the pilot comes from pilot.py.

    python paint.py INPUT_DIR OUTPUT_DIR FONT.ttf
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy import ndimage

import pilot
from parts import PARTS

source, out, font = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
baked = np.load(source/"baked.npz")
place, facing, covered = baked["place"], baked["facing"], baked["covered"]
part = np.round(baked["part"][..., 0]*32).astype(int)-1
sky = np.clip(baked["open"][..., 0], 0, 1)
size = part.shape[0]
x, y, z = (place[..., i] for i in range(3))
rng = np.random.default_rng(4)


def is_(*names):
    return np.isin(part, [PARTS.index(n) for n in names])


def rgb(code):
    return (np.array([int(code[i:i+2], 16) for i in (0, 2, 4)])/255)**2.2


lattice = rng.random((64, 64, 64)).astype(np.float32)


def noise(scale, stretch=(1, 1, 1), octaves=4):
    total, weight = np.zeros_like(x), 0
    for o in range(octaves):
        k = scale*2**o
        at = np.stack([(x*stretch[0]*k+7.3*o) % 63, (y*stretch[1]*k+3.1*o) % 63, (z*stretch[2]*k+11.7*o) % 63])
        total += ndimage.map_coordinates(lattice, at.reshape(3, -1), order=1, mode="wrap").reshape(x.shape)/2**o
        weight += 1/2**o
    return total/weight


def step(value, low, high):
    t = np.clip((value-low)/(high-low), 0, 1)
    return t*t*(3-2*t)


def line(distance, width):
    return np.clip(1-abs(distance)/width, 0, 1)


def near(value, period):
    return (value+period/2) % period-period/2


color = np.zeros((size, size, 3), np.float32)
rough = np.full((size, size), .6, np.float32)
metal = np.zeros((size, size), np.float32)
height = np.zeros((size, size), np.float32)
grime = noise(3.1)
fine = noise(26)
streak = noise(5, (.22, 3, 3))
RED, CREAM, NAVY = rgb("c41c0d"), rgb("f3e3bd"), rgb("1c2738")


def paint(mask, tint, r, m=0.):
    color[mask], rough[mask], metal[mask] = tint, r, m


paint(is_("fabric"), RED, .4)
paint(is_("metal"), RED, .24)
paint(is_("strut"), NAVY, .3)
paint(is_("steel"), rgb("b9bcbd"), .32, 1.)
paint(is_("wire"), rgb("a5a9ab"), .36, 1.)
paint(is_("brass"), rgb("c08a3e"), .33, 1.)
paint(is_("rubber"), rgb("1b1b1c"), .82)
paint(is_("leather"), rgb("4a2a19"), .52)
paint(is_("fleece"), rgb("d8c6a4"), .95)
paint(is_("engine"), rgb("6d6e6e"), .5, .85)
paint(is_("dark"), rgb("121314"), .85)
paint(is_("exhaust"), rgb("5e5148"), .5, .9)
paint(is_("jacket"), rgb("563020"), .69)
paint(is_("prop"), NAVY, .28)

# Wings: ribs under doped fabric, tapes, ailerons, tip bands and roundels.
fabric = is_("fabric")
wing = fabric & (x < .3) & ((z > .82) | ((z < -.12) & (abs(y) > .43)))
upper = wing & (z > .5)
span = np.where(upper, 2.88, 2.69)
f = abs(y)/span
chord = (x-np.where(upper, -.78, -.48)-.145*f*f)/1.176+.5
rib = near(y, .19)
sag = np.cos(rib/.19*2*np.pi)*.0026*step(chord, .06, .2)*(1-step(chord, .9, 1))
height[wing] += sag[wing]
tape = line(rib, .02) > .25
height[wing & tape] += .0011
stitches = tape & (line(near(chord, .032), .006) > 0) & (abs(rib) < .005)
height[wing & stitches] += .0012
gap = np.zeros_like(x)
for spar in (.13, .62):
    height[wing] += (line(chord-spar, .012)*.0016)[wing]
flap = wing & (f > .5) & (f < .9)
gap = np.maximum(gap, np.where(flap, line(chord-.745, .0065), 0))
for end in (.5, .9):
    gap = np.maximum(gap, np.where(wing & (chord > .745), line(abs(y)-end*span, .006), 0))
band = wing & (f > .868) & (f < .925)
color[band] = CREAM
for wing_side in (-1, 1):
    centre = (-.78+.145*.62**2-.02, wing_side*.62*2.88)
    ring = np.hypot(x-centre[0], y-centre[1])
    top = upper & (facing[..., 2] > .2)
    color[top & (ring < .3)] = CREAM
    color[top & (ring < .175)] = RED

# Fuselage: stringers under fabric behind the cockpit, metal panels in front.
hull = (fabric | is_("metal")) & (abs(y) < .56) & (x > -1.17) & ~wing & (z < .56) & (abs(z) < .56)
tail = fabric & (x > 1.6) & ((abs(facing[..., 1]) > .75) & (z > .2) | (abs(y) > .2))
around = np.arctan2(z, y)
aft = hull & fabric & ~tail
stringer = near(around, np.pi/11)
height[aft] += (np.cos(stringer*22)*.0042*step(x, -.28, .3))[aft]
frame_ = near(x-.1, .42)
height[aft & (abs(frame_) < .014)] += .0011
front = hull & is_("metal")
for seam in (-.98, -.63, -.285):
    gap = np.maximum(gap, np.where(front, line(x-seam, .0055), 0))
for turn in (.42, 1.25, np.pi-.42, np.pi-1.25, -.75, -np.pi+.75):
    gap = np.maximum(gap, np.where(front, line((around-turn)*.52, .0055), 0))
radius = np.hypot(y, z-.025)
cowl = is_("metal") & (x < -1.14) & (radius > .4)
nose = np.arctan2(z-.025, y)
for seam in (-1.6, -1.225):
    gap = np.maximum(gap, np.where(cowl & (radius > .53), line(x-seam, .005), 0))
for turn in (0, np.pi, np.pi/2, -np.pi/2):
    gap = np.maximum(gap, np.where(cowl & (radius > .53), line(near(nose-turn, 2*np.pi)*.56, .005), 0))


def rivets(mask, across, along, pitch, spot=.0085):
    d = np.hypot(across, near(along, pitch))
    bump = np.sqrt(np.clip(1-(d/spot)**2, 0, 1))
    height[mask] = np.maximum(height[mask], height[mask]+bump[mask]*.0034)
    return mask & (d < spot*1.5)


heads = np.zeros_like(fabric)
for seam in (-.98, -.63, -.285):
    for shift in (-.021, .021):
        heads |= rivets(front, x-seam-shift, around*.52, .036)
for turn in (.42, 1.25, np.pi-.42, np.pi-1.25, -.75, -np.pi+.75):
    heads |= rivets(front, (around-turn)*.52-.02, x, .036)
for shift in (-1.625, -1.25, -1.2):
    heads |= rivets(cowl & (radius > .5), x-shift, nose*.56, .044)
for turn in (0, np.pi, np.pi/2, -np.pi/2):
    heads |= rivets(cowl & (radius > .53), near(nose-turn, 2*np.pi)*.56-.018, x, .044)
color[cowl & (x > -1.262) & (x < -1.19) & (radius > .5)] = CREAM
inside = cowl & (((radius < .505) & (x > -1.74)) | (radius < .43))
color[inside] = rgb("26282a")
rough[inside] = .6
color[hull & (x < -1.03) & ~cowl] = NAVY

# Cream pinstripes along the hull, and the name on both sides.
taper = np.interp(x, [-1.1, 0, 1, 2, 2.5], [.515, .497, .345, .16, .04])
level = (z-np.interp(x, [-1.1, 0, 1, 2], [.02, 0, -.013, -.02]))/taper
flank = hull & ~tail & (abs(facing[..., 1]) > .45) & (x > -1.03) & (x < 2.2)
color[flank & (level > -.1) & (level < .1) & (x < .56)] = CREAM
color[flank & (level > -.2) & (level < -.15) & (x < .56)] = CREAM
sign = Image.new("L", (2000, 900))
face = ImageFont.truetype(font, 760)
draw = ImageDraw.Draw(sign)
box = draw.textbbox((0, 0), "Lina", font=face)
draw.text((1000-(box[0]+box[2])/2, 450-(box[1]+box[3])/2), "Lina", 255, font=face)
letters = np.asarray(sign).astype(np.float32)/255
wide = 1.02
for hand in (-1, 1):
    u = (x-1.06)*(1 if hand < 0 else -1)/wide+.5
    v = .5-(z+.015)/(wide*.45)
    on = flank & (facing[..., 1]*hand > .3) & (u > 0) & (u < 1) & (v > 0) & (v < 1)
    ink = ndimage.map_coordinates(letters, [v[on]*899, u[on]*1999], order=1)[:, None]
    color[on] = color[on]*(1-ink)+CREAM*ink

# Tail: hinges, ribs and the roundel on the fin.
fin = tail & (abs(y) < .1) & (z > .16)
plate = tail & ~fin
gap = np.maximum(gap, np.where(fin, line(x-2.2, .006), 0))
gap = np.maximum(gap, np.where(plate, line(x-2.12, .006), 0))
height[fin] += (np.cos(near(z, .15)/.15*2*np.pi)*.003)[fin]
height[plate] += (np.cos(near(y, .15)/.15*2*np.pi)*.003)[plate]
disc = np.hypot(x-2.17, z-.47)
color[fin & (disc < .15)] = CREAM
color[fin & (disc < .085)] = RED

# Propeller tips. The blades were baked at rest, along z.
reach = abs(z-.025)
blade = is_("prop")
color[blade & (reach > .84) & (reach < .9)] = CREAM
color[blade & (reach >= .9)] = RED
rubber = is_("rubber")
tread = np.hypot(x+.83, z+.89)
turn = np.arctan2(z+.89, x+.83)
height[rubber & (tread > .235)] -= (line(near(abs(y)-.66, .036), .006)*.006)[rubber & (tread > .235)]
grain = noise(40)
height[is_("leather", "jacket")] += (grain*.004)[is_("leather", "jacket")]
coat, wool = is_("jacket"), is_("fleece")
color[coat] *= (.66+.7*grain[coat])[:, None]
rough[coat] += .24*(fine[coat]-.5)
pile = noise(75)[wool]
height[wool] += pile*.012
color[wool] *= (.55+.86*pile)[:, None]
height[is_("engine", "steel")] += (fine*.0012)[is_("engine", "steel")]

# Age: gaps are dark, paint fades on top and dirt follows the airflow.
painted = is_("fabric", "metal", "strut", "prop")
height -= gap*.005
color *= (1-.82*gap)[..., None]
color[heads] *= .86
up = np.clip(facing[..., 2], 0, 1)
fade = (.1*up+.16*(grime-.5))[..., None]
color[painted] = (color*(1-fade)+fade*color.mean(-1, keepdims=True)*1.5+fade*.03)[painted]
soot = np.zeros_like(x)
for side in (-1, 1):
    trail = step(x, -.62, -.4)*(1-step(x, .2, 1.5))
    soot += np.where(hull & (y*side > 0), trail*np.exp(-((z+.25-.05*(x+.5))/.1)**2)*(.5+streak*.8), 0)
oil = np.where(hull & (z < 0), step(x, -1.1, -.9)*(1-step(x, .2, 1.8))*step(-z, .25, .5)*step(streak, .4, .7)*.7, 0)
wash = np.where(wing, step(streak, .5, .78)*.22*step(chord, .1, .5), 0)+np.where(cowl, step(streak, .5, .75)*.18, 0)
dirt = np.clip(soot*.75+oil+wash+step(1-sky, .35, .95)*.35, 0, .85)
dirt *= painted
color = color*(1-dirt[..., None])+rgb("2a211b")*dirt[..., None]
rough += dirt*.35+(grime-.5)*.14*painted+(fine-.5)*.06
rough[gap > .3] = .8
heat = is_("exhaust")
color[heat] *= (.55+.9*noise(9)[heat])[:, None]
# Bare metal where hands, stones and rain have worn the paint away.
edge = is_("metal") & (radius > .4) & (x < -1.745) & (x > -1.8) & (noise(34) > .6)
color[edge], metal[edge], rough[edge] = rgb("9b9d9d"), 1, .4
height += fine*.0004*is_("fabric")

def spread(image, times=8):
    """Extend every island so that mipmaps do not pick up the background."""
    near_ = ndimage.distance_transform_edt(~covered, return_distances=False, return_indices=True)
    return image[near_[0], near_[1]]


# Heights become a tangent-space normal map; texels are nearly square on the surface.
scale = np.linalg.norm(np.roll(place, -1, 1)-place, axis=-1)
ok = covered & np.roll(covered, -1, 1) & (part == np.roll(part, -1, 1))
texel = float(np.median(scale[ok]))
print("texel", texel, "units; atlas used", covered.mean())
solid = spread(height)
dx = (np.roll(solid, -1, 1)-np.roll(solid, 1, 1))/(2*texel)
dy = (np.roll(solid, -1, 0)-np.roll(solid, 1, 0))/(2*texel)
border = ndimage.binary_erosion(covered, iterations=2)
dx, dy = np.where(border, np.clip(dx, -1.2, 1.2), 0), np.where(border, np.clip(dy, -1.2, 1.2), 0)
normal = np.dstack([-dx, -dy, np.ones_like(dx)])
normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
def save(image, name, quality, shrink=1):
    Image.fromarray((np.clip(image, 0, 1)*255+.5).astype(np.uint8)[::-1]).reduce(shrink).save(out/name, quality=quality, method=6)
save(np.clip(spread(color), 0, 1)**(1/2.2), "biplane-color.webp", 78)
save(spread(normal*.5+.5), "biplane-normal.webp", 80)
save(spread(np.dstack([.25+.75*sky, np.clip(rough, .08, 1), metal])), "biplane-surface.webp", 80, 2)
save(pilot.texture(), "pilot.webp", 84)
for file in sorted(out.glob("*.webp")):
    print(file.name, file.stat().st_size//1024, "KB")
