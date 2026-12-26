"""The realistic biplane of the home page, with its textures.

Blender builds the shape and bakes, for every texel, where it lies on the plane and how much
sky it sees. NumPy then paints fabric, rivets, dirt and lettering from that.

    python biplane.py OUTPUT_DIR
"""
import sys
from math import cos, pi, radians, sin, tau
from pathlib import Path

import bpy
import numpy as np

import bmesh  # only exists once bpy is loaded
import pilot as sculpture
from parts import PARTS

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.world = bpy.data.worlds.new("Sky")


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


out = Path(sys.argv[1])
SIZE = 2048
paints = {}
for part in PARTS:
    paints[part] = bpy.data.materials.new(part)
plane = node("Plane")
propeller = node("Propeller", plane, (-1.88, 0, .025))
pilot = node("Pilot", plane, (.36, 0, .6))
# One centimetre of the head. It is a little larger than life, so that the face can be seen.
SCALE = .0078
head = node("Head", pilot, (.012, 0, .108))


def skin(parent, sections, part, caps=True, smooth=True, closed=True):
    n = len(sections[0])
    span = n if closed else n-1
    faces = [(i+j, i+(j+1) % n, i+(j+1) % n+n, i+j+n) for i in range(0, (len(sections)-1)*n, n) for j in range(span)]
    if caps and closed:
        faces += [tuple(reversed(range(n))), tuple(range((len(sections)-1)*n, len(sections)*n))]
    return mesh(part, parent, [v for ring in sections for v in ring], faces, paints[part], smooth)


def turned(parent, profile, part, sides=64, axis=(0, 0), caps=True, square=2.0):
    """Rings around the x axis: (x, half width, half height, centre height)."""
    def ring(x, y, z, h):
        points = []
        for j in range(sides):
            c, s = cos(tau*j/sides), sin(tau*j/sides)
            k = (abs(c)**square+abs(s)**square)**(-1/square)
            points.append((x, axis[0]+y*c*k, axis[1]+h+z*s*k))
        return points
    return skin(parent, [ring(*p) for p in profile], part, caps)


def frame(a, b):
    a, b = np.array(a, float), np.array(b, float)
    d = b-a
    d /= np.linalg.norm(d)
    side = np.cross(d, (0, 0, 1.) if abs(d[2]) < .9 else (0, 1., 0))
    side /= np.linalg.norm(side)
    return a, b, d, side, np.cross(side, d)


def rod(parent, a, b, radius, part, sides=12, end=None):
    a, b, _, u, v = frame(a, b)
    ring = lambda c, r: [tuple(c+r*(u*cos(tau*j/sides)+v*sin(tau*j/sides))) for j in range(sides)]
    return skin(parent, [ring(a, radius), ring(b, end or radius)], part)


def strut(parent, a, b, chord, part="strut", thick=.34):
    """A streamlined tube whose long side points along the airflow."""
    a, b, d, _, _ = frame(a, b)
    flow = np.array((1., 0, 0))-d*d[0]
    flow /= np.linalg.norm(flow)
    wide = np.cross(d, flow)
    ring = lambda c, k: [tuple(c+k*chord*(flow*(cos(t)*.5+.1*cos(2*t))+wide*thick*.5*sin(t)*(1-.35*cos(t)))) for t in (tau*j/20 for j in range(20))]
    return skin(parent, [ring(a, .8), ring(a+(b-a)*.06, 1), ring(b-(b-a)*.06, 1), ring(b, .8)], part)


def bent(parent, points, radius, part, sides=12, open_end=False):
    points = [np.array(p, float) for p in points]
    rings = []
    for i, p in enumerate(points):
        _, _, _, u, v = frame(points[max(0, i-1)], points[min(len(points)-1, i+1)])
        rings.append([tuple(p+radius*(u*cos(tau*j/sides)+v*sin(tau*j/sides))) for j in range(sides)])
    if open_end:
        centre = points[-1]
        rings.append([tuple(centre+(np.array(q)-centre)*.8) for q in rings[-1]])
        inner = points[-2]-points[-1]
        rings.append([tuple(np.array(q)+inner*.7) for q in rings[-1]])
    return skin(parent, rings, part)


def blob(parent, pos, radii, part, rot=(0, 0, 0), sides=28):
    angles = [(i/(sides//2)-.5)*3.12 for i in range(sides//2+1)]
    obj = turned(parent, [(radii[0]*sin(a), radii[1]*cos(a), radii[2]*cos(a), 0) for a in angles], part, sides)
    obj.location, obj.rotation_euler = pos, rot
    return obj


def ellipse(parent, pos, size, radius, part, rot=(0, 0, 0), steps=40):
    obj = bent(parent, [(0, size[0]*cos(tau*i/steps), size[1]*sin(tau*i/steps)) for i in range(steps+1)], radius, part, 10)
    obj.location, obj.rotation_euler = pos, rot
    return obj


BODY = [(-1.16, .497, .497, .025), (-1, .512, .516, .02), (-.6, .52, .527, .013), (-.3, .513, .522, .01), (0, .495, .5, .003), (.25, .47, .476, 0),
        (.5, .438, .446, -.005), (.74, .396, .402, -.008), (.97, .35, .357, -.012), (1.28, .285, .296, -.02), (1.65, .208, .228, -.025),
        (1.98, .15, .168, -.022), (2.27, .098, .115, -.012), (2.44, .05, .075, 0), (2.5, .02, .035, 0)]


def fuselage():
    xs = np.linspace(-1.16, 2.5, 70)
    body = np.array(BODY)
    rows = [(x, *[np.interp(x, body[:, 0], body[:, i]) for i in (1, 2, 3)]) for x in xs]
    # Smooth the straight pieces between the stations.
    rows = np.array(rows)
    for _ in range(3):
        rows[1:-1, 1:] = (rows[:-2, 1:]+2*rows[1:-1, 1:]+rows[2:, 1:])/4
    shell = turned(plane, [tuple(r) for r in rows], "fabric", 96, square=2.25)
    shell.data.materials.append(paints["metal"])
    shell.data.materials.append(paints["dark"])
    for face in shell.data.polygons:
        if face.center.x < -.28:
            face.material_index = 1
    # Cockpit opening
    cutter = turned(None, [(z, .205, .27, 0) for z in (-.3, .4)], "dark", 48)
    cutter.rotation_euler = (0, -pi/2, 0)
    cutter.location = (.36, 0, .47)
    cut = shell.modifiers.new("Cockpit", "BOOLEAN")
    cut.operation, cut.object, cut.solver = "DIFFERENCE", cutter, "EXACT"
    bpy.context.view_layer.objects.active = shell
    shell.select_set(True)
    bpy.ops.object.modifier_apply(modifier=cut.name)
    bpy.data.objects.remove(cutter)
    rim = []
    for i in range(49):
        a = tau*i/48
        x, y = .36+.272*cos(a), .207*sin(a)
        w, h, m = [np.interp(x, body[:, 0], body[:, i]) for i in (1, 2, 3)]
        rim.append((x, y, m+h*(1-(abs(y)/w)**2.25)**(1/2.25)+.004))
    bent(plane, rim, .021, "leather", 10)
    # Headrest fairing behind the pilot
    turned(plane, [(.6, .02, .02, .4), (.63, .1, .15, .43), (.72, .11, .17, .42), (.9, .1, .15, .37), (1.2, .07, .1, .28), (1.5, .03, .05, .2), (1.6, .01, .02, .17)], "metal", 32)
    blob(plane, (.625, 0, .53), (.035, .085, .075), "leather")
    # Windscreen: three flat panes in a metal frame
    base = [(.13, -.2, .47), (.0, -.12, .5), (.0, .12, .5), (.13, .2, .47)]
    top = [(.17, -.165, .6), (.06, -.1, .665), (.06, .1, .665), (.17, .165, .6)]
    for i in range(3):
        mesh("glass", plane, [base[i], base[i+1], top[i+1], top[i]], [(0, 1, 2, 3)], paints["glass"], False)
    for i in range(4):
        rod(plane, base[i], top[i], .0075, "steel", 8)
    for line in (base, top):
        for i in range(3):
            rod(plane, line[i], line[i+1], .0075, "steel", 8)
    blob(plane, (-.02, 0, .515), (.05, .05, .02), "metal")


def engine():
    # A cowl with a real lip and an inside.
    turned(plane, [(-1.15, .505, .505, .025), (-1.17, .545, .545, .025), (-1.22, .562, .562, .025), (-1.4, .566, .566, .025), (-1.58, .562, .562, .025),
                   (-1.66, .55, .55, .025), (-1.72, .523, .523, .025), (-1.755, .485, .485, .025), (-1.765, .452, .452, .025), (-1.755, .43, .43, .025),
                   (-1.72, .42, .42, .025), (-1.6, .43, .43, .025), (-1.3, .5, .5, .025), (-1.24, .3, .3, .025)], "metal", 96, caps=False)
    turned(plane, [(-1.23, .52, .52, .025), (-1.22, .01, .01, .025)], "dark", 48, caps=False)
    turned(plane, [(-1.3, .19, .19, .025), (-1.55, .2, .2, .025), (-1.62, .175, .175, .025), (-1.7, .13, .13, .025), (-1.78, .09, .09, .025), (-1.86, .07, .07, .025)], "steel", 40)
    for i in range(9):
        a = tau*i/9+pi/2
        c, s = cos(a), sin(a)
        at = lambda r, x, t=0: (x, r*c-t*s, .025+r*s+t*c)
        for k in range(13):
            r = .19+k*.0165
            rod(plane, at(r, -1.52), at(r+.006, -1.52), .082 if k > 7 else .072, "engine", 20)
        rod(plane, at(.17, -1.52), at(.4, -1.52), .056, "engine", 16)
        for t in (-.036, .036):
            rod(plane, at(.15, -1.625, t*.7), at(.395, -1.6, t), .0085, "steel", 8)
            blob(plane, at(.4, -1.56, t), (.05, .022, .022), "engine", (a, 0, 0), 12)
        rod(plane, at(.33, -1.6), at(.33, -1.635), .011, "brass", 8)
    for side in (-1, 1):
        for x in (-.9, -.76, -.62):
            bent(plane, [(x-.05, side*.47, -.13), (x-.02, side*.51, -.16), (x+.03, side*.55, -.2), (x+.12, side*.585, -.235)], .032, "exhaust", 16, True)
    # Spinner
    turned(propeller, [(.03, .17, .17, 0), (-.0, .19, .19, 0), (-.05, .188, .188, 0), (-.1, .172, .172, 0), (-.15, .14, .14, 0), (-.185, .1, .1, 0), (-.205, .055, .055, 0), (-.212, .012, .012, 0)], "metal", 48)
    blob(propeller, (-.212, 0, 0), (.012, .03, .03), "brass", sides=16)
    for turn in (0, pi):
        blade = node("Blade", propeller)
        blade.rotation_euler.x = turn
        sections = []
        for i in range(25):
            f = i/24
            r = .12+f*.89
            chord = .06+.15*sin(pi*min(1, f*1.05+.12)**.8)*(1 if f < .93 else max(.12, 1-((f-.93)/.07)**2*.88))
            twist = radians(64-46*f**.6)
            thick = .2*(1-f)**1.4+.07
            ring = []
            for j in range(24):
                t = tau*j/24
                u, v = chord*.5*cos(t), chord*thick*.5*sin(t)*(1+.35*cos(t))
                ring.append((u*sin(pi/2-twist)*-1+v*cos(pi/2-twist)*-1, u*cos(pi/2-twist)-v*sin(pi/2-twist), r))
            sections.append(ring)
        skin(blade, sections, "prop")


def aerofoil(count=26, thick=.125, camber=.032):
    """Points around a cambered section with its chord from 0 to 1."""
    x = (1-np.cos(np.linspace(0, pi, count)))/2
    t = 5*thick*(.2969*np.sqrt(x)-.126*x-.3516*x**2+.2843*x**3-.1036*x**4)
    c = np.where(x < .4, camber/.16*(.8*x-x*x), camber/.36*(.2+.8*x-x*x))
    return np.concatenate([np.stack([x, c+t], 1)[::-1], np.stack([x, c-t], 1)[1:-1]])


WINGS = {True: (-.78, .9, 2.88), False: (-.48, -.305, 2.69)}
OUTLINE = [(0, 1), (.2, 1), (.4, 1), (.6, 1), (.76, 1), (.86, .995), (.9, .985), (.93, .95), (.953, .885), (.974, .77), (.988, .6), (.996, .38), (1, .1)]


def wings():
    section = aerofoil()
    for upper, (base, z, span) in WINGS.items():
        rings = []
        for side in (-1, 1):
            for f, k in (OUTLINE[::-1] if side < 0 else OUTLINE[1:]):
                x0 = base+.145*f*f
                rings.append([(x0+(px-.5)*1.176*k, side*f*span, z+.052*f*f+pz*1.176*(.35+.65*k)) for px, pz in section])
        wing = skin(plane, rings, "fabric")
        edge = wing.modifiers.new("Edge", "EDGE_SPLIT")
        edge.split_angle = radians(70)
    for side in (-1, 1):
        for x in (-.894, -.13):
            strut(plane, (x, side*1.83, -.25), (x-.33, side*1.943, .945), .095)
            strut(plane, (x, side*.312, .38), (x-.2, side*.637, .92), .07)
            for a in ((x, side*1.83, -.232), (x-.325, side*1.94, .915)):
                blob(plane, a, (.055, .03, .025), "steel", sides=14)
        for x in (-.94, -.145):
            for shift in (0, .035):
                rod(plane, (x+shift, side*.45, -.22), (x-.3+shift, side*1.93, .93), .0048, "wire", 6)
            rod(plane, (x, side*1.83, -.22), (x-.3, side*.638, .93), .0048, "wire", 6)
        # Undercarriage
        for x in (-.949, .024):
            strut(plane, (x, side*.23, -.4), (-.83, side*.637, -.89), .085)
        rod(plane, (-.949, side*.23, -.42), (-.83, side*-.6, -.88), .005, "wire", 6)
        tyre = [(.0, .165), (.012, .2), (.035, .238), (.06, .256), (.085, .262), (.11, .256), (.135, .238), (.158, .2), (.17, .165)]
        wheel = lambda points, part, sides: skin(plane, [[(-.83+r*cos(tau*j/sides), side*(.575+w), -.89+r*sin(tau*j/sides)) for j in range(sides)] for w, r in points], part)
        wheel(tyre, "rubber", 56)
        wheel([(.02, .17), (.15, .172), (.168, .166), (.19, .1), (.2, .05)], "metal", 48)
        wheel([(.195, .05), (.215, .045), (.22, .02)], "brass", 24)
    rod(plane, (-.83, -.62, -.89), (-.83, .62, -.89), .022, "steel", 16)
    # Pitot tube
    rod(plane, (-1.2, 2.2, 1.0), (-1.5, 2.2, .99), .008, "steel", 8)


def flat(parent, outline, part, thick):
    """A thin surface whose outline is given for one side; it is thickest in the middle."""
    rings = []
    for front, back, place in outline:
        chord = back-front
        ring = []
        for px, pz in aerofoil(16, thick, 0):
            ring.append(place(front+px*chord, pz*max(chord, .12)))
        rings.append(ring)
    return skin(parent, rings, part)


def tail():
    lift = []
    for i in range(-14, 15):
        f = i/14
        k = max(.03, (1-abs(f)**2.6))**.5
        lift.append((2.02-.36*k+.05*abs(f), 2.06+.4*k-.02*abs(f), lambda x, t, f=f: (x, f*.93, .03+t)))
    flat(plane, lift, "fabric", .075)
    fin = []
    for i in range(17):
        f = i/16
        k = max(.03, 1-f**2.7)**.5
        fin.append((2.1-.48*k+.27*f, 2.2+.33*k+.03*f, lambda x, t, f=f: (x, t, -.02+f*.85)))
    flat(plane, fin, "fabric", .075)
    for side in (-1, 1):
        rod(plane, (2.1, side*.02, .55), (2.05, side*.62, .05), .0045, "wire", 6)
        rod(plane, (2.1, side*.05, -.12), (2.05, side*.62, .02), .0045, "wire", 6)
    strut(plane, (1.98, 0, -.15), (2.2, 0, -.3), .05)
    skin(plane, [[(2.22+r*cos(tau*j/28), w, -.32+r*sin(tau*j/28)) for j in range(28)] for w, r in ((-.03, .03), (-.026, .07), (0, .082), (.026, .07), (.03, .03))], "rubber")


def person():
    """A flying jacket with a fleece collar. The pilot sits at the origin of `pilot` and turns the head on its own."""
    # Horizontal cuts through the leather shell, from waist to neck.
    torso = [(-.262,.015,.092,.128),(-.21,.016,.105,.139),(-.16,.016,.11,.142),
             (-.123,.013,.112,.148),(-.09,.014,.106,.157),(-.068,.016,.099,.156),
             (-.052,.018,.091,.149),(-.043,.02,.086,.14),(-.033,.021,.081,.124),
             (-.022,.022,.075,.097),(-.013,.023,.066,.079),(-.008,.022,.061,.066),
             (-.003,.022,.042,.044)]
    sections = []
    for z, centre, depth, width in torso:
        ring = []
        for a in np.arange(64)*tau/64:
            c, s = cos(a), sin(a)
            k = (abs(c)**2.4+abs(s)**2.4)**(-1/2.4)
            fold = .002*sin(a*12+z*28)+.0015*sin(a*7-z*39)
            tuck = max(0,-c)**4*max(0,1+z/.082)*.029
            ring.append((centre+c*(depth*k+fold)+tuck,s*width*k,z+.007*c+.002*sin(a*6)))
        sections.append(ring)
    skin(pilot, sections, "jacket")
    # Storm flap and zip down the front.
    for y, radius, part in ((.009,.004,"leather"),(.001,.0018,"brass")):
        bent(pilot, [(ring[32][0],y,ring[32][2]) for ring in sections[:10]], radius, part, 8)

    # Sleeves turn forward from the shoulder. Compressed folds on the inside of the elbow.
    sleeve = [(.022,.116,-.036,.005),(.02,.119,-.039,.026),(.017,.125,-.047,.038),
              (.013,.133,-.061,.046),(.006,.139,-.081,.049),(-.003,.144,-.099,.048),
              (-.015,.147,-.117,.045),(-.023,.149,-.127,.047),(-.029,.15,-.136,.043),
              (-.038,.151,-.145,.046),(-.048,.151,-.156,.043),(-.061,.15,-.167,.048),
              (-.077,.147,-.175,.046),(-.091,.143,-.18,.041),(-.108,.137,-.181,.042),
              (-.119,.129,-.181,.038),(-.129,.121,-.181,.041),(-.14,.11,-.181,.039),
              (-.163,.085,-.182,.035),(-.181,.066,-.184,.031),(-.184,.063,-.184,.028)]
    for sign in (-1, 1):
        centres = [np.array([x,sign*y,z]) for x,y,z,r in sleeve]
        rings = []
        for i, (_,_,_,r) in enumerate(sleeve):
            _,_,d,_,_ = frame(centres[max(i-1,0)], centres[min(i+1,len(sleeve)-1)])
            u = np.cross(d,(0,1,0))
            u /= np.linalg.norm(u)
            v = np.cross(d,u)
            ring = []
            for a in np.arange(32)*tau/32:
                fold = 1+.042*sin(a*5+i*.46)+.03*sin(a*8-i*.8)
                ring.append(tuple(centres[i]+r*fold*(1.17*cos(a)*u+sin(a)*v)))
            rings.append(ring)
        skin(pilot, rings[:-2], "jacket")
        bent(pilot, rings[4]+[rings[4][0]], .0018, "leather", 8)
        bent(pilot, [ring[-8*sign] for ring in rings[4:-3]], .00135, "leather", 8)

        # A leather cuff and a strap from the neck to the sleeve seam.
        cuff = []
        for t, radius in ((.06,.042),(.14,.044),(.89,.039),(1,.035)):
            mid = centres[-4]*(1-t)+centres[-1]*t
            cuff.append([tuple(mid+radius*(1.21*cos(a)*u+sin(a)*v)) for a in np.arange(24)*tau/24])
        skin(pilot, cuff, "leather")
        strap = []
        for y,z in ((.069,-.012),(.087,-.016),(.107,-.024),(.125,-.033),(.143,-.045),(.15,-.054)):
            strap.append([(.018+dx,sign*y,z+dz) for dx,dz in ((-.017,-.008),(.017,-.008),(.017,0),(.014,.002),(-.014,.002),(-.017,0))])
        skin(pilot, strap, "leather")
        rod(pilot,(.018,sign*.109,-.024),(.018,sign*.109,-.02),.0045,"brass")

    # One turned-down shearling collar, high at the nape, open in a V at the chest.
    # Trace the section from the lining over the roll to the leather underneath.
    roll = [(.033,-.027),(.032,-.005),(.036,.012),(.043,.018),(.051,.018),
            (.063,.014),(.079,.005),(.089,-.005),(.092,-.011),(.091,-.017),
            (.088,-.022),(.071,-.028),(.048,-.033)]
    rings = []
    for a in np.linspace(-pi+.13,pi-.13,83):
        c, s = cos(a), sin(a)
        front = max(0,-c)**3
        ring = []
        for j,(r,z) in enumerate(roll):
            spread = (r-.032)/.06
            fuzz = .00055*sin(a*49+j*2)+.00047*sin(a*28-j)
            radius = r+front*(.016+.012*spread)+fuzz
            ring.append((.018+c*radius,s*radius,z+.011*c-front*(.008+.06*spread)+fuzz))
        rings.append(ring)
    skin(pilot, rings, "fleece")
    bent(pilot, [ring[10] for ring in rings], .0024, "leather", 8)
    vertices, faces, places = sculpture.head()
    skin_ = bpy.data.materials.new("Skin")
    obj = mesh("HeadMesh", head, (vertices*(-SCALE, -SCALE, SCALE)).tolist(), faces.tolist(), skin_)
    layer = obj.data.uv_layers.new(name="UVMap")
    corners = np.empty(len(obj.data.loops), int)
    obj.data.loops.foreach_get("vertex_index", corners)
    layer.data.foreach_set("uv", places[corners].ravel())
    # The sheets close without a visible seam.
    joined = bmesh.new()
    joined.from_mesh(obj.data)
    bmesh.ops.remove_doubles(joined, verts=joined.verts, dist=1e-6)
    joined.to_mesh(obj.data)
    joined.free()


fuselage()
engine()
wings()
tail()
person()


def descendants(obj, stop):
    for child in obj.children:
        if child not in stop:
            yield child
            yield from descendants(child, stop)


def flatten(root, stop=()):
    bpy.context.view_layer.update()
    parts = [o for o in descendants(root, stop) if o.type == "MESH"]
    bpy.ops.object.select_all(action="DESELECT")
    for part in parts:
        part.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.convert(target="MESH")
    bpy.ops.object.join()
    merged = bpy.context.view_layer.objects.active
    world = merged.matrix_world.copy()
    merged.data.transform(root.matrix_world.inverted() @ world)
    merged.parent = root
    merged.matrix_parent_inverse.identity()
    merged.matrix_basis.identity()
    merged.name = root.name+"Mesh"
    return merged


solids = [flatten(pilot, (head,)), flatten(propeller), flatten(plane, (pilot, propeller))]
for obj in solids:
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.normals_make_consistent(inside=False)
    bpy.ops.object.mode_set(mode="OBJECT")
# One atlas for all three meshes
bpy.ops.object.select_all(action="DESELECT")
for obj in solids:
    obj.data.uv_layers.new(name="UVMap")
    obj.select_set(True)
bpy.context.view_layer.objects.active = solids[-1]
bpy.ops.object.mode_set(mode="EDIT")
bpy.ops.mesh.select_all(action="SELECT")
bpy.ops.uv.smart_project(angle_limit=radians(62), island_margin=.0016, area_weight=0, correct_aspect=True, scale_to_bounds=False)
bpy.ops.uv.average_islands_scale()
bpy.ops.uv.pack_islands(margin=.0016, rotate=True)
bpy.ops.object.mode_set(mode="OBJECT")
print("vertices", sum(len(o.data.vertices) for o in solids))

scene.render.engine = "CYCLES"
scene.render.bake.margin = 6
scene.render.bake.use_selected_to_active = False
scene.cycles.use_denoising = False
images = {}


def bake(kind, wire_up, samples):
    image = bpy.data.images.new(kind, SIZE, SIZE, float_buffer=True, alpha=True)
    image.generated_color = (0, 0, 0, 0)
    for index, part in enumerate(PARTS):
        material = paints[part]
        material.use_nodes = True
        nodes, links = material.node_tree.nodes, material.node_tree.links
        nodes.clear()
        target = nodes.new("ShaderNodeTexImage")
        target.image = image
        nodes.active = target
        surface = nodes.new("ShaderNodeOutputMaterial")
        wire_up(nodes, links, surface, index)
    scene.cycles.samples = samples
    bpy.ops.object.select_all(action="DESELECT")
    for obj in solids:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = solids[-1]
    bpy.ops.object.bake(type="AO" if kind == "open" else "EMIT", use_clear=True)
    pixels = np.empty(SIZE*SIZE*4, np.float32)
    image.pixels.foreach_get(pixels)
    images[kind] = pixels.reshape(SIZE, SIZE, 4)
    print(kind, "baked", flush=True)


def emit(socket):
    def wire(nodes, links, surface, index):
        glow = nodes.new("ShaderNodeEmission")
        links.new(glow.outputs[0], surface.inputs[0])
        if socket == "part":
            glow.inputs[0].default_value = ((index+1)/32, 0, 0, 1)
        else:
            links.new(nodes.new("ShaderNodeNewGeometry").outputs[socket], glow.inputs[0])
    return wire


def matte(nodes, links, surface, index):
    links.new(nodes.new("ShaderNodeBsdfDiffuse").outputs[0], surface.inputs[0])


scene.world.light_settings.distance = 1.6
# The propeller spins, so it must not leave a shadow on the cowl.
bake("place", emit("Position"), 1)
bake("part", emit("part"), 1)
bake("facing", emit("Normal"), 1)
bake("open", matte, 96)
np.savez(out/"baked.npz", **{k: v[..., :3 if k in ("place", "facing") else 1].astype(np.float32) for k, v in images.items()},
         covered=images["place"][..., 3] > .5)

# Two materials remain: everything solid shares the atlas, glass is on its own.
body = bpy.data.materials.new("Body")
glass = bpy.data.materials.new("Glass")
for obj in solids:
    names = [m.name for m in obj.data.materials]
    kinds = [1 if names[f.material_index].startswith("glass") else 0 for f in obj.data.polygons]
    obj.data.materials.clear()
    obj.data.materials.append(body)
    if any(kinds):
        obj.data.materials.append(glass)
    obj.data.polygons.foreach_set("material_index", kinds)
for obj in list(bpy.data.objects):
    if obj.type in ("CAMERA", "LIGHT"):
        bpy.data.objects.remove(obj)
bpy.ops.export_scene.gltf(filepath=str(out/"biplane.glb"), export_format="GLB", export_apply=True, export_yup=True, export_animations=False)
