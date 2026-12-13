"""Original model of Lina's mail plane and pilot."""

from math import cos, sin, tau, pi

from studio import box, hoop, material, mesh, node, oval, rings, rod, tube, turned

red = material("Air mail", "f03820", .26, .12, .42)
cherry = material("Stitching", "ab291d", .34, .12, .2)
ivory = material("Ivory", "fff2cf", .33, .05, .23)
white = material("Enamel", "fffdf2", .3, .15)
rubber = material("Rubber", "192332", .56)
navy = material("Struts", "26354b", .3, .32, .15)
silver = material("Nickel", "b6c1cb", .23, .79, .2)
brass = material("Brass", "ffb249", .27, .61)
black = material("Leather", "4b231c", .43)
apricot = material("Ginger", "eb7623", .65)
blush = material("Cheeks", "fa8c73", .7)
cream = material("Cream", "fff3d4", .65)
teal = material("Scarf", "069baf", .49)
blue = material("Lenses", "134567", .14, .43, .52)
plane = node("Lina")
propeller = node("Propeller", plane, (-1.88, 0, .025))
head = node("Pilot", plane, (.52, 0, .94))
eyes = []
scarves = []


def band(x, radius, length, mat, height=.025):
    return turned(plane, [(x-length/2, radius, radius, height), (x+length/2, radius, radius, height)], mat)


def envelope(parent, pos, scale, rot=(0, 0, 0)):
    mail = node("Envelope", parent, pos)
    mail.rotation_euler = rot
    mail.scale = (scale,)*3
    box(mail, (0,0,0), (1, .073, .68), ivory, .033)
    for side in (-1, 1):
        for j in (-1, 1):
            rod(mail, (.47*j, side*.036, .302), (0, side*.036, -.065), .018, red)
            rod(mail, (.47*j, side*.036, -.30), (.123*j, side*.036, .025), .012, red)
        rod(mail, (0, side*.036, -.065), (0, side*.076, -.065), .085, red, .009)
    return mail


def fuselage():
    profile = [(-1.21,.508,.505,.025), (-1,.523,.527,.02), (-.6,.529,.535,.013),
               (-.3,.52,.528,.01), (0,.501,.505,.003), (.25,.477,.482,0),
               (.5,.444,.451,-.005), (.74,.4,.405,-.008), (.97,.353,.36,-.012),
               (1.28,.287,.298,-.02), (1.65,.21,.23,-.025), (1.98,.158,.17,-.025),
               (2.27,.125,.129,-.017), (2.4,.108,.107,0), (2.5,.059,.069,0),
               (2.53,.014,.017,0)]
    turned(plane, profile, red, 96)
    # A pinstripe follows the taper and wraps around the tail.
    for sign in (-1, 1):
        for z, w in [(.09,.112), (-.097,.022)]:
            line = []
            for x, y, h, offset in profile[:-1]:
                for angle in (z-w, z+w):
                    line.append((x, sign*(y+.002)*cos(angle), offset+(h+.002)*sin(angle)))
            mesh("Livery", plane, line, [(i,i+2,i+3,i+1) for i in range(0,len(line)-2,2)], ivory)
        oval(plane, (1.13,sign*.319,.028), (.246,.031,.236), ivory,
             (0,0,-sign*.205))
        oval(plane, (1.13,sign*.342,.028), (.198,.027,.194), red, (0,0,-sign*.205))
        envelope(plane, (1.126,sign*.369,.028), .267, (0,0,-sign*.205))
    # Layered radial engine, cowl, rivets and exhaust outlets.
    turned(plane, [(-1.765,.38,.38,.025),(-1.72,.513,.513,.025),(-1.665,.55,.55,.025),
                   (-1.61,.564,.564,.025),(-1.22,.564,.564,.025),(-1.165,.545,.545,.025),
                   (-1.16,.5,.5,.025)], red, 96)
    band(-1.195,.556,.046, cherry)
    band(-1.225,.567,.052, ivory)
    band(-1.08,.531,.114, navy)
    band(-1.015,.533,.025, brass)
    band(-1.755,.431,.091, navy)
    hoop(plane, (-1.75,0,.025), (.451,.451), .035, silver)
    hoop(plane, (-1.79,0,.025), (.36,.36), .018, black)
    for i in range(20):
        angle = tau*i/20
        c, s = cos(angle), sin(angle)
        oval(plane, (-1.28, .563*c,.025+.563*s), (.016,)*3, brass, sides=12)
        rod(plane, (-1.802,.182*c,.025+.182*s),(-1.802,.34*c,.025+.34*s),.024,silver,.009)
    for side in (-1,1):
        for x in (-.88,-.75,-.62):
            rod(plane,(x,.39*side,-.11),(x+.062,.564*side,-.215),.05,navy,.009)
            rod(plane,(x+.062,.564*side,-.215),(x+.07,.583*side,-.223),.048,brass,.005)
    for side in (-1,1):
        blade = node("Blade", propeller)
        blade.rotation_euler.x = pi if side == 1 else 0
        # Rounded, swept blades with painted tips.
        profile = [(0,.048,0),(.28,.071,0),(.48,.095,-.014),(.79,.099,-.064),
                   (.9,.086,-.086),(.931,.078,-.09),(.99,.049,-.1),(1,.015,-.1)]
        for a,b,paint in [(0,4,navy),(4,5,ivory),(5,7,red)]:
            rings(blade, [[(.032*cos(tau*j/24), mid+w*sin(tau*j/24), z)
                           for j in range(24)] for z,w,mid in profile[a:b+1]], paint)
    band(-1.893,.214,.052,brass)
    oval(plane,(-1.944,0,.025),(.145,.213,.213),red)
    oval(plane,(-2.086,0,.025),(.025,.051,.051),brass)
    # Tail
    oval(plane, (2.074,0,.26),(.439,.057,.58), red, (0,-.48,0))
    oval(plane, (2.33,0,.24),(.2,.056,.465), red, (0,-.295,0))
    for sign in (-1,1):
        oval(plane, (2.15,sign*.05,.43),(.145,.012,.145), ivory)
        oval(plane, (2.15,sign*.06,.43),(.078,.01,.078), red)
    oval(plane,(2.044,0,.016),(.422,.948,.051),red)

    rod(plane,(1.98,0,-.1),(2.21,0,-.315),.028,navy)
    rod(plane,(2.21,-.055,-.316),(2.21,.055,-.316),.092,rubber,.018)
    # Cockpit and split perspex windshield
    oval(plane, (.32,0,.432),(.463,.347,.105),black,(0,.115,0))
    hoop(plane, (.32,0,.46), (.342,.459),.032,brass,(0,pi/2+.116,0))
    oval(plane, (-.021,0,.53),(.13,.317,.204),blue,(0,.16,0))
    tube(plane,[(.014,.297*cos(pi*i/12),.51+.225*sin(pi*i/12)) for i in range(13)],.014,silver)
    oval(plane,(.752,0,.46),(.12,.29,.196),black,(0,.22,0))


def wings():
    for upper in (False, True):
        base, z, span = (-.78,.9,2.88) if upper else (-.48,-.305,2.69)
        for side in (-1,1):
            # Elliptical sections with a slight dihedral and rounded tips.
            profile = [(0,1),(.41,1),(.76,1),(.9,.985),(.935,.965),(.953,.91),
                       (.974,.78),(.99,.555),(.998,.295),(1,.024)]
            def rail(frac, taper):
                return [(base+.145*frac**2 + taper*.588*cos(tau*j/48), side*frac*span,
                         z+.052*frac**2 - side*taper*.085*sin(tau*j/48)
                         - taper*.024*cos(tau*j/48)) for j in range(48)]
            for a,b,paint in [(0,3,red),(3,4,ivory),(4,9,red)]:
                rings(plane,[rail(f,t) for f,t in profile[a:b+1]],paint)
            # Fabric ribs, inspection caps and ailerons
            for k in range(2,10):
                coords = rail(.092*k,1.005)
                tube(plane, coords[::4],.0035,cherry,True)
            f = .68
            if upper:
                oval(plane,(base+.145*f*f,side*span*f,z+.11),(.26,.26,.008),ivory)
                oval(plane,(base+.145*f*f,side*span*f,z+.116),(.148,.148,.009),red)
    for side in (-1,1):
        for x in (-.894,-.13):
            rod(plane,(x,side*1.83,-.273),(x-.33,side*1.943,.928),.036,navy,.008)
            rod(plane,(x,side*1.83,-.273),(x-.04,side*1.842,-.144),.04,brass,.009)
            rod(plane,(x,side*.312,.31),(x-.2,side*.637,.89),.026,navy)
        for x in (-.94,-.145):
            rod(plane,(x,side*.49,-.266),(x-.3,side*1.93,.896),.007,silver)
            rod(plane,(x,side*1.83,-.256),(x-.3,side*.638,.9),.007,silver)
        # Landing gear
        for x in (-.949,.024):
            rod(plane,(x,side*.23,-.318),(-.83,side*.637,-.89),.036,navy,.008)
        rod(plane,(-.83,.56*side,-.89),(-.83,.745*side,-.89),.272,rubber,.058,64)
        for y, rad, paint in [(.748,.16,silver),(.765,.13,red),(.778,.045,brass)]:
            rod(plane,(-.83,(y-.038)*side,-.89),(-.83,y*side,-.89),rad,paint,.012,48)
        hoop(plane,(-.83,side*.739,-.89),(.19,.19),.006,navy,(0,0,pi/2))
    rod(plane,(-.83,-.656,-.89),(-.83,.656,-.89),.044,silver)
def pilot():
    # A small fox with leather flying cap, brass goggles and a silk scarf.
    oval(plane,(.49,0,.58),(.279,.3,.334),black)
    oval(head,(0,0,.05),(.263,.302,.287),apricot)
    oval(head,(.064,0,.118),(.247,.314,.265),black)
    oval(head,(-.18,0,-.013),(.148,.213,.129),cream)
    oval(head,(-.309,0,.015),(.064,.061,.05),rubber)
    tube(head,[(-.317,-.07,-.044),(-.322,-.039,-.056),(-.33,0,-.042),
               (-.322,.039,-.056),(-.317,.07,-.044)],.008,black)
    tube(head,[(-.332,0,-.025),(-.33,0,-.042)],.008,black)
    for sign in (-1,1):
        oval(plane,(.335,sign*.248,.582),(.228,.091,.114),black,(0,-.58,0))
        oval(plane,(.184,sign*.255,.492),(.113,.084,.093),black)
        oval(head,(-.25,sign*.179,.004),(.015,.032,.015),blush,(0,0,-sign*.28))
        cap = node("Ear", head,(-.017,sign*.205,.241))
        cap.rotation_euler.x = -sign*.49
        for inner,paint in [(False,apricot),(True,black)]:
            face = node("Ear tufts",cap)
            if inner:
                face.scale = (.72,.7,.69)
                face.location = (-.03,0,.028)
            rings(face, [[(.082*scale*cos(tau*j/24), .132*scale*sin(tau*j/24), z)
                          for j in range(24)]
                         for z,scale in [(0,.98),(.083,.86),(.168,.55),(.254,.166),(.262,.021)]],paint)
        oval(head,(-.109,.168*sign,-.015),(.148,.142,.093),cream,(sign*.35,0,0))
        eye = oval(head,(-.249,sign*.131,.071),(.035,.035,.048),rubber)
        eyes.append(eye)
        oval(eye,(-.029,sign*.011,.016),(.011,)*3,white,sides=12)
        oval(head,(-.01,sign*.286,.069),(.103,.051,.133),black)
        oval(head,(-.01,sign*.32,.069),(.071,.018,.081),brass)
        # Goggle glass tilted up from the eyes.
        lens = node("Goggle",head,(-.19,sign*.13,.236))
        lens.rotation_euler = (0,.595,-sign*.39)
        oval(lens,(0,0,0),(.059,.14,.114),black)
        hoop(lens,(-.044,0,0),(.116,.093),.017,brass)
        oval(lens,(-.042,0,0),(.034,.118,.089),blue)
        tube(lens,[(-.07,-.068,.022),(-.07,-.042,.044),(-.07,-.012,.052)],.006,white)
    tube(head,[(-.26,-.016,.226),(-.278,0,.23),(-.26,.016,.226)],.019,brass)
    hoop(head,(0,0,-.158),(.252,.25),.049,teal,(0,pi/2,0))
    oval(head,(.223,-.142,-.122),(.102,.098,.087),teal)
    for length in (1, .72):
        verts = [(0,0,0)]*98
        scarf = mesh("Silk",plane,verts,[(i,i+2,i+3,i+1) for i in range(0,96,2)],teal)
        mod = scarf.modifiers.new("Fabric","SOLIDIFY")
        mod.thickness = .024
        scarves.append((scarf,length))


def fly(t):
    propeller.rotation_euler.x = -.52 + t*tau*5.25
    head.rotation_euler = (.04*sin(t*4),-.009+.059*cos(3*t),.78+.22*sin(t*2))
    head.scale = (1.36,)*3
    head.location.z = .978+.016*sin(7*t)
    for eye in eyes:
        eye.scale.z = max(.08,min(1,abs((t+1.53) % 3.25-1.6)*15))
    for scarf,length in scarves:
        for i in range(49):
            f = i/48
            phase = f*8.4-10*t
            x = .75+1.35*f*length
            y = -.043-f*.2+.061*sin(phase)*f
            z = .906+f*(length-.91)+(.06+.061*f)*sin(phase+2*length)*min(f*6,1)
            for j in (0,1):
                scarf.data.vertices[2*i+j].co = (x+j*f**18*.06,y+.033*j*cos(phase),z+(j-.5)*.136*length)
        scarf.data.update()


fuselage()
wings()
pilot()
fly(0)
