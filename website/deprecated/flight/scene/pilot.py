"""Pilot sculpt in centimetres. X forward, Y left, Z up, eyes at zero."""
import numpy as np
from scipy.interpolate import CubicSpline, PchipInterpolator
from scipy.ndimage import map_coordinates

SIZE = 1024
FACE, EAR = (0, 1, .2, 1), (.02, .5, .012, .188)
ROWS, COLS = 111, 123
EAR_ROWS, EAR_COLS = 33, 35


def step(value, low, high):
    t = np.clip((value-low)/(high-low), 0, 1)
    return t*t*(3-2*t)


def g(t):
    return np.exp(-t*t)


def mouth(y, side):
    return -6.685+.296*(y/3)**3.9+.088*g((y-1.3)/.67)+.039*side/3


def eye_position(y, side):
    return (y-2.76+.092*np.sign(side))/1.45


def lids(y, side):
    t = eye_position(y, side)
    mid = -.02+.116*t+.043*side/3-.13*np.minimum(t*t,1)
    shape = np.maximum(1-t*t, 0)
    return mid+.322*shape**.97-.085*t*shape, mid-.41*shape**.83+.059*t*shape


def brow(y, side):
    return 1.55+.24*step(y, 1.29, 3.14)-.54*step(y, 3.22, 5.82)+.018*side


# Cross sections of one continuous surface from the collar to the crown.
# Row, front height, half breadth, front, middle, back, rise at side and rear.
stations = np.array([
    (-6,-17,6.17,4.35,-1.75,-7.85,0,0),
    (-4,-15.56,5.65,4.27,-1.52,-7.28,.72,1.18),
    (-2,-13.6,5.29,4.46,-1.25,-6.76,1.37,2.4),
    (0,-12.26,5.16,4.64,-1.05,-6.55,1.54,3.04),
    (2,-12.08,5.14,5.35,-.72,-6.62,2.35,4.1),
    (4,-12.4,5.24,6.36,-.59,-6.75,3.23,5.3),
    (6,-12.04,5.43,7.44,-.46,-6.96,3.22,5.61),
    (8,-11.2,5.64,7.91,-.23,-7.19,2.84,5.19),
    (10,-10.07,5.92,7.91,.02,-7.41,2.14,4.44),
    (14,-8.7,6.27,7.84,.13,-7.76,1.36,3.49),
    (19,-7.7,6.53,8.06,.08,-8.04,1.06,2.92),
    (27,-6.6,6.73,8.18,.01,-8.41,.7,2.32),
    (33,-5.62,6.86,8.25,-.14,-8.71,.56,1.76),
    (39,-4.5,7.04,8.24,-.27,-9.12,.36,1.05),
    (46,-3.55,7.23,8.21,-.36,-9.53,.19,.56),
    (52,-2.32,7.4,8.2,-.45,-9.97,.055,.16),
    (58,-1.04,7.47,8.18,-.54,-10.3,0,0),
    (65,0,7.51,8.03,-.58,-10.46,0,0),
    (72,1.1,7.63,8.26,-.64,-10.52,0,0),
    (78,2.45,7.56,8.42,-.75,-10.43,0,0),
    (83,4.1,7.32,8.2,-.81,-10.06,0,0),
    (88,6.05,6.83,7.45,-.85,-9.26,0,0),
    (92,7.65,5.77,6.36,-.9,-8.09,0,0),
    (96,9.01,4.17,4.72,-.93,-6.24,0,0),
    (100,10,2.11,2.16,-.95,-3.63,0,0),
    (104,10.36,0,-.96,-.96,-.96,0,0)
])
profile = CubicSpline(stations[:,0], stations[:,1:])
azimuth = PchipInterpolator([0,.33,.53,.69,.8,1], [0,.435,.8,1.44,2.03,np.pi])


def features(y, side, z):
    """Relief of the facial planes, relative to a horizontal section."""
    def spot(c, h, w, r):
        return g((y-c)/w)*g((z-h)/r)

    # Temples, orbital rim, malar fat pads and buccal hollow
    d = -.31*spot(6.32, .82, 1.26, 2.26)+.35*spot(3.2, 1.86, 2.32, .72)
    d += .49*spot(4.39,-1.98,1.88,1.44)+1.03*spot(3.83,-3.63,1.9,2.23)
    d += .644*spot(4,-5.74,1.32,1.61)
    d -= .23*spot(5.57,-5.56,1.31,1.8)
    d -= 1.01*spot(3.01,.22,2.03,1.21)+.34*spot(1.59,.18,.81,1.11)
    top, low = lids(y, side)
    t = eye_position(y, side)
    fall = g(t/1.03)
    d += .89*spot(3.09,-.01,1.39,.99)+.12*t*fall*g(z/.63)
    d += fall*(.205*g((z-top-.16)/.261)+.176*g((z-low+.064)/.17))
    d -= .17*fall*g((z-top-.49)/.161)
    d += .265*spot(3.15,-.85,1.54,.39)-.155*spot(3.15,-1.24+.16*t*t,1.75,.19)
    d -= .165*spot(4.55,.03-.24*(y-4.3),.52,.23)

    # Bridge, tip, columella and wings
    ridge = PchipInterpolator(
        [-6.4,-5.75,-5.1,-4.55,-4.06,-3.65,-3.24,-2.61,-1.21,0,1.75,3],
        [0,.068,.35,.76,1.17,1.44,1.57,1.43,.88,.53,.19,0])
    width = 1.24+.17*g((z+2.42)/1.44)+.21*g((z+4.96)/.94)
    d += ridge(np.clip(z,-6.4,3))*g(y/width)
    d += .371*spot(0,-3.56,1.19,.87)+.195*spot(.11,-4.66,.72,.95)
    d += .535*spot(1.46,-3.94,.56,.81)-.128*spot(1.99,-4.03,.254,.63)
    d -= .024*spot(1.01,-4.33,.43,.23)
    d += .097*spot(.48,-5.33,.68,.88)

    # Smile crease and the two lobes of the upper lip
    line = mouth(y, side)
    q = z-line
    fold = 1.8+1.78*step(-z,3.35,7.8)
    d -= .11*spot(fold,-5.64,.39,1.62)+.243*spot(2.94,-6.43,.44,.39)
    d += .29*spot(3.13,-4.61,1.12,1.23)
    d += .316*spot(3.49,-6.53,.56,1.04)-.225*spot(3.86,-6.56,.33,.83)
    d += .314*spot(.79,-6.4,1.48,.438)+.056*spot(0,-6.49,.58,.32)
    d += .319*spot(0,-7.06,1.91,.51)
    d -= .118*g(q/.11)*step(3.09-y,0,.64)
    d -= .114*spot(0,-7.93,1.64,.51)
    d += .35*spot(0,-10.13,2.5,1.61)-.09*spot(0,-10.88,.35,.48)
    return d


def face(u, v):
    angle = np.sign(u-.5)*azimuth(abs(2*u-1))
    s, c = np.sin(angle), np.cos(angle)
    row = v*(ROWS-1)-6
    z, width, front, middle, back, rise, rear = np.moveaxis(profile(row), -1, 0)
    side = width*s
    z += rise*(1-c)+(rear-2*rise)*np.minimum(c,0)**2
    # Tuck behind the mandible and bring out the tendons above the collar.
    tendon = .26*g((abs(angle)-1.75+.077*(-z-5))/.29)*g((z+12)/4.3)
    side += s*tendon-.58*s*g((row-5)/4.8)*step(c,0,.62)
    # The lower edge of the jaw turns up just in front of the ear.
    jawline = g((z+8.32+2.92*np.maximum(c,0)+.57*c*c)/.66)
    ramus = g((c-.052+.032*(z+8))/.155)*g((z+7.13)/1.57)
    side += s*(.224*jawline*step(c,-.13,.14)*step(.89-c,0,.4)+.184*ramus)
    side -= s*.225*g((c+.142)/.22)*g((z+7.91)/1.36)
    z += .61*g((row-4)/4.6)*s*s*step(c,-.25,.48)
    z -= .27*g((row-8)/4.8)*g((c-.05)/.28)
    # Flatter across the front of the face than around the occiput.
    x = middle+c*np.where(c > 0, front-middle, middle-back)
    # Give the nape an even curve despite the tighter rings around the lips.
    nape = CubicSpline([-17,-13,-10,-8,-6,-4,-2,0,2],
                       [-7.85,-7,-6.59,-6.65,-7.2,-8.6,-10,-10.46,-10.46])
    x += (nape(np.minimum(z,2))-back)*step(-c,.03,.87)*step(-z,0,2)
    jaw = step(row,2,12)
    x += c*tendon+(front-middle)*np.maximum(0,c)**2*s*s*jaw*(.21+.11*g((z+2)/4))
    x += step(row,3,7)*step(c,.12,.58)*features(abs(side),side,z)
    # Bring the cornea forward between the lids. Keep the iris round in oblique views.
    y = abs(side)
    top, low = lids(y, side)
    gap = np.minimum(top-z,z-low)
    r2 = (y-2.85)**2+z*z
    eye = 6.29+np.sqrt(np.maximum(0,1.49**2-r2))
    x += (eye-x)*step(x,5,6.6)*step(gap,-.17,.036)*step(1.48-r2,0,.79)
    # Seat the auricle in a shallow depression, clear of the ear canal.
    side -= np.clip(side/4,-1,1)*.76*g((x+.48+.2*(z+2))/1.34)*g((z+1.94)/2.5)
    return np.stack((x,side,z),-1)


def ear(u, v, sign):
    # Concentric loops run out from the canal, over the helix and back
    # across the inner surface. Most of the rings are on the visible side.
    a = (2*u-1)*np.pi
    t = v*(EAR_ROWS-1)
    r = np.sin(np.minimum(t/25,1)*np.pi/2)*np.cos(np.maximum(t-25,0)*np.pi/14)
    z = 2.94*r*np.sin(a)
    x = (1.62+.1*z+.23*g((z+2.37)/.48))*r*np.cos(a)
    helix = g((r-.891)/.105)*step(z,-2.32,-1.15)*step(1.54-x,0,.82)
    canal = g((x-.19)/.67)*g((z+.31)/.93)
    ridge = g((x+.79-.13*(z+.05)**2)/.25)*g((z+.25)/1.37)
    fork = g((x+.96-1.07*z)/.237)*g((z-.98)/.51)
    tragus = g((x-.84)/.29)*g((z+.51)/.51)
    lobe = g((z+2.24)/.58)*g(x/.84)
    visible = step(25-t,0,3)
    roll = .44*helix+.39*ridge+.32*fork+.54*tragus+.25*lobe-.37*canal
    h = .46*np.sqrt(np.maximum(0,1-r*r))*np.sign(25-t)+visible*roll
    shell = np.stack((.92*x+.42*h-.17*z-.55,sign*(7.21+.93*h-.43*x+.079*z),z-1.8),-1)
    shade = .52+.63*canal-.6*helix-.55*ridge-.47*fork-.51*tragus-.44*lobe+.34*g((r-.72)/.06)
    return shell, visible*shade


def head():
    """Quad strips with UV seams at the back. Blender welds the borders."""
    vertices, faces, uv = [], [], []
    def sheet(rows, cols, box, shape, reverse=False):
        v,u = np.mgrid[0:1:rows*1j,0:1:cols*1j]
        i = np.arange(rows*cols).reshape(rows,cols)[:-1,:-1].ravel()+sum(map(len,vertices))
        quads = np.stack((i,i+1,i+cols+1,i+cols),1)
        faces.append(quads[:,::-1] if reverse else quads)
        vertices.append(shape(u,v).reshape(-1,3))
        l,r,b,t = box
        uv.append(np.stack((l+(r-l)*u,b+(t-b)*v),-1).reshape(-1,2))
    sheet(ROWS,COLS,FACE,face)
    for sign in (-1,1):
        sheet(EAR_ROWS,EAR_COLS,EAR,lambda u,v: ear(u,v,sign)[0],sign<0)
    return tuple(np.concatenate(a) for a in (vertices,faces,uv))


def rgb(code):
    return np.frombuffer(bytes.fromhex(code), dtype=np.uint8)/255


def complexion(u, v, box, rng):
    """Paint in sRGB. Shape and paint share the same landmark curves."""
    if box == FACE:
        p = face(u,v)
    else:
        p, shade = ear(u,v,1)
    x,side,z = np.moveaxis(p,-1,0)
    y = abs(side)
    grain = rng.standard_normal(x.shape)
    field = rng.standard_normal((32,32,32))
    def noise(scale):
        return map_coordinates(field, np.moveaxis(p*scale,-1,0),mode="grid-wrap",order=1)

    color = np.broadcast_to(rgb("e1ac90"),p.shape).copy()
    def tint(amount, code):
        color[:] += (rgb(code)-color)*np.clip(amount,0,1)[...,None]

    variation = .48+.52*step(x,2,6)
    tint(variation*(.115*noise(1)+.147*noise(4)), "b76950")
    tint(.16*variation*noise(1.8),"f6d5bd")
    color += (.012*grain)[...,None]
    if box == EAR:
        tint(.24,"c45f47")
        tint(shade,"632b20")
        return color
    jawline = g((z+8.93+.49*np.maximum(x-.5,0))/.44)*step(x,-.48,.46)
    hinge = g((x+.41+.26*(z+8.3))/.57)*g((z+7.72)/1.44)
    tint((.25*jawline+.215*hinge)*step(y,3.4,5.2),"90573d")
    tint(.4*step(-z,9,12.9)*step(6.6-x,0,2.5)*step(x,-5,1.5),"855137")
    tint(.22*g((z+12.05)/1.07)*step(x,-3,1)*step(6.5-x,0,1.9),"79432e")
    # Shaved scalp, freckles, cheek colour
    tint(.095*step(z-.35*x,1.6,5)*step(5-x,0,4),"645549")
    tint(.23*step(z,2,6)*step(x,-3,6),"f6c4a4")
    tint(.5*variation*step(noise(4.6),1.36,1.96),"ae6346")
    tint(.22*variation*step(noise(8),1.28,1.79),"a45b40")
    front = step(x,2,5)*step(v*(ROWS-1),6,11)
    def spot(c,h,w,r):
        return front*g((y-c)/w)*g((z-h)/r)

    tint(.2*spot(5.04,-1.7,1.25,1.93)*step(noise(5.6),.82,1.32),"8b452d")
    for level in (4.39,5.48,6.42):
        crease = level-.037*y*y+.073*np.sin(side*2.7+level)
        tint(.128*spot(1.33,crease,2.52,.052),"b0674d")
    tint(.13*spot(4.01,-5.65,1.39,1.21),"c76f53")
    tint(.373*spot(3.84,-6.47,.38,.77),"a16648")
    tint(.253*spot(3.87,-6.49,.194,.57),"925742")
    tint(.185*spot(3.71,-3.1,1.44,1.48),"f5cabb")
    tint(.41*spot(4.07,-3.45,2,1.76)+.34*spot(0,-3.96,2,.97),"cd7861")
    tint(.167*spot(1.29,-2.45,.65,1.73),"955c47")
    ala = np.hypot((y-1.43)/.52,(z+3.89)/.62)
    tint(.24*spot(1.88,-4.09,.27,.68),"985f42")
    tint(.29*front*g((ala-1)/.213)*step(y,1.29,1.83)*step(-z,3.2,3.7),"864530")
    tint(.43*spot(1.52,-3.94,.41,.32),"f2bb93")
    tint(.407*spot(.22,-3.6,.79,.51),"ffd7b4")
    tint(.26*spot(.12,-4.23,1.24,.47),"a05240")
    tint(.31*spot(1.03,-4.49,1.08,.32)+.16*spot(.21,-4.62,.52,.34),"8d4e3b")
    tint(.86*spot(1.03,-4.37-.13*(y-1)+.09*g((y-1)/.4),.397,.124),"4c241a")
    fold = 1.8+1.78*step(-z,3.35,7.8)
    tint(.22*spot(fold,-5.52,.194,1.32),"995c46")
    tint(.24*spot(fold+.39,-5.41,.36,1.19),"fbd1aa")
    tint(.45*spot(3.49,-6.58,.26,.88),"ffd6b5")

    # Short, patchy whiskers, densest under the chin.
    line = mouth(y,side)
    beard = (1.16*spot(0,-12.17,4.14,1.27)+.29*spot(3.72,-10,1.53,1.29)
             +.21*spot(0,-8.09,1,.48)+.213*spot(1.32,-5.48-.2*y,1.87,.68)
             +.16*spot(3.06,-6.27,.46,.54))
    hairs = noise((17,20,8))
    tint(beard*(.5+.37*hairs+.2*grain),"473326")
    tint(.071*spot(0,-8.06,1.66,.35),"8c5947")

    shape = np.maximum(1-(y/2.95)**2,0)**.96
    high = line+(.37+.152*g((y-.86)/.52))*shape
    low = line-.54*shape
    lips = front*step(3.11-y,0,.29)*step(z-low,-.17,.23)*step(high-z,-.13,.14)
    tint(lips*.736,"aa5654")
    tint(lips*step(line-z,0,.33),"e19a91")
    tint(lips*.185*g((line-z-.28)/.17)*(1+noise((14,9,1))),"ffd6c4")
    tint(.83*front*g((z-line)/.076)*step(3.08-y,0,.61)+.79*spot(2.86,line,.37,.164),"48201b")

    arch = brow(y,side)
    browshape = g((z-arch)/(.383-.034*y))*step(y,1.14,2.05)*step(5.94-y,0,1.66)*front
    tint(.43*spot(3,.64,2.38,1.38),"81432b")
    tint(.27*spot(4.39,.18,.77,.71),"6d3e2a")
    tint(.69*spot(1.52,.34,.65,.81),"96543a")
    strands = map_coordinates(field, [side*2, (z-arch-.28*y)*21, y*3], mode="grid-wrap", order=1)
    tint(browshape*(.29+.32*strands+.13*grain+.55*g((y-2.79+.134*np.sign(side))/.65)),"674a34")
    top,low = lids(y,side)
    t = eye_position(y, side)
    tint(.528*spot(3.17,-.87,1.75,.68),"875141")
    tint(.308*spot(3.12,-.74+.21*t*t,1.42,.158),"ffd5b5")
    tint(.192*spot(2.98,top+.243,1.41,.148)*step(y,1.26,1.68),"ffcfac")
    tint(.645*spot(3.17,-1.23+.21*t*t,1.47,.093)*step(y,1.25,1.79),"895240")
    tint(.872*spot(2.98,top+.518-.142*t*t,1.64,.074)*step(y,1.08,1.65),"582817")
    tint(.7*spot(3.17,low-.09,1.68,.08)*step(y,1.12,1.55),"793f31")
    tint(.425*spot(2.84,low-.013,1.26,.061),"ffc6ad")
    tint(.48*spot(4.5,.04-.28*(y-4.25),.57,.073),"663326")
    tint(.24*spot(4.6,-.21-.49*(y-4.25),.51,.062),"83432b")
    tint(.25*spot(4.57,-1.09-.32*(y-4.25)**2,.86,.053),"874a31")
    tint(.34*spot(4.4,-1.52-.26*(y-4.1)**2,.66,.051),"915342")
    tint(.51*spot(1.35,-.28,.29,.21),"8d3e2d")
    eye = front*step(1-abs(t),0,.09)*step(top-z,-.035,.035)*step(z-low,-.035,.035)
    tint(eye,"c9bcb7")
    tint(eye*(.65*t*t+.55*g((top-z)/.23)+.17*g((low-z)/.14)),"72433a")
    dx, dz = side-np.sign(side)*2.81-.095, z+.015-.042*side/3
    radius = np.hypot(dx,dz)
    tint(eye*step(.63-radius,0,.081),"30271a")
    tint(eye*step(.56-radius,0,.09)*(.85+.15*grain),"554d27")
    tint(eye*step(.42-radius,0,.091),"693b1a")
    tint(eye*step(.33-radius,0,.057),"0a0807")
    tint(eye*.16*g((dz+.3)/.19)*g((radius-.42)/.14),"c99b59")
    tint(eye*.43*g((top-z)/.24),"251d1a")
    tint(eye*step(.147-np.hypot(dx+.175,dz-.095),0,.084),"f9f8ff")
    tint(eye*.76*step(.089-np.hypot(dx+.31,dz-.08),0,.05),"e7f2fe")
    tint(.97*spot(2.98,top+.034,2.23,.097)*step(1.2-abs(t),0,.23)*step(t,-1.1,-.72),"43261c")
    tint(.55*spot(1.39,-.27,.13,.067),"f6c0a8")
    color += (.016*grain)[...,None]*front[...,None]
    return color


def texture():
    """Padded UV islands, bottom row first."""
    rng = np.random.default_rng(42)
    image = np.broadcast_to(rgb("dc9d83"),(SIZE,SIZE,3)).copy()
    for box in (FACE,EAR):
        l,r,b,t = box
        left,right = max(round(l*SIZE)-5,0),min(round(r*SIZE)+5,SIZE)
        low,high = max(round(b*SIZE)-5,0),min(round(t*SIZE)+5,SIZE)
        y,x = np.mgrid[low:high,left:right]
        u = np.clip(((x+.5)/SIZE-l)/(r-l),0,1)
        v = np.clip(((y+.5)/SIZE-b)/(t-b),0,1)
        image[low:high,left:right] = complexion(u,v,box,rng)
    return np.clip(image,0,1)
