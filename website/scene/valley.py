"""Cut the valley of the home page out of open geodata.

    python valley.py WORK_DIR OUTPUT_DIR

Aerial images are SWISSIMAGE and the nearby relief is swissALTI3D, both from
swisstopo. The relief further away is from Terrain Tiles on AWS, and the
positions of the buildings are from OpenStreetMap. Downloads stay in WORK_DIR,
so a second run only repeats the processing. Both areas are rectangles around
Lake Brienz whose long side follows the lake.
"""
import gzip
import io
import json
import math
import sys
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import rasterio
from PIL import Image
from pyproj import Transformer
from scipy import ndimage

Image.MAX_IMAGE_PIXELS = None
work, out = Path(sys.argv[1]), Path(sys.argv[2])

LATITUDE, LONGITUDE, BEARING = 46.722, 7.962, math.radians(61)
RADIUS = 6378137
SCALE = math.cos(math.radians(LATITUDE))
WORLD = 2*math.pi*RADIUS
EAST = RADIUS*math.radians(LONGITUDE)
NORTH = RADIUS*math.log(math.tan(math.pi/4+math.radians(LATITUDE)/2))
NEAR, FAR = (20480,10240), (51200,51200)
LAKE = 563.5

PHOTO = "https://wmts.geo.admin.ch/1.0.0/ch.swisstopo.swissimage/default/current/3857/{z}/{x}/{y}.jpeg"
RELIEF = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png"
SURVEY = "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissalti3d/items"
BUILDINGS = "https://overpass-api.de/api/interpreter"


def fetch(url, data=None):
    for attempt in range(5):
        try:
            request = urllib.request.Request(url,data=data,headers={"User-Agent":"terrain-build"})
            return urllib.request.urlopen(request,timeout=60).read()
        except OSError:
            if attempt == 4:
                raise


def grid(area, columns):
    """Metres along the lake and across it for every pixel of an area."""
    length, width = area
    rows = round(columns*width/length)
    return np.meshgrid(((np.arange(columns)+.5)/columns-.5)*length,((np.arange(rows)+.5)/rows-.5)*width)


def mercator(u, v):
    s, c = math.sin(BEARING), math.cos(BEARING)
    return EAST+(u*s+v*c)/SCALE, NORTH+(u*c-v*s)/SCALE


def along_lake(east, north):
    s, c = math.sin(BEARING), math.cos(BEARING)
    a, b = (east-EAST)*SCALE, (north-NORTH)*SCALE
    return a*s+b*c, a*c-b*s


def sample(source, x, y):
    left = np.clip(np.floor(x).astype(int),0,source.shape[1]-2)
    top = np.clip(np.floor(y).astype(int),0,source.shape[0]-2)
    a, b = np.clip(x-left,0,1)[...,None], np.clip(y-top,0,1)[...,None]
    upper = source[top,left]*(1-a)+source[top,left+1]*a
    lower = source[top+1,left]*(1-a)+source[top+1,left+1]*a
    return upper*(1-b)+lower*b


def tiles(u, v, zoom, url, decode=lambda pixels: pixels):
    """Turn web map tiles into the pixels of a rotated area."""
    east, north = mercator(u,v)
    size = 256*2**zoom
    x, y = (east/WORLD+.5)*size, (.5-north/WORLD)*size
    left, top = int(x.min()//256), int(y.min()//256)
    sheet = np.zeros(((int(y.max()//256)-top+1)*256,(int(x.max()//256)-left+1)*256,3),np.uint8)

    def place(key):
        column, row = divmod(int(key),100000)
        tile = Image.open(io.BytesIO(fetch(url.format(z=zoom,x=column,y=row)))).convert("RGB")
        sheet[(row-top)*256:(row-top+1)*256,(column-left)*256:(column-left+1)*256] = np.asarray(tile)

    with ThreadPoolExecutor(12) as pool:
        list(pool.map(place,np.unique((x//256).astype(int)*100000+(y//256).astype(int))))
    source = decode(sheet)
    result = np.zeros(u.shape+(source.shape[2],),np.float32)
    for i in range(0,len(u),256):
        result[i:i+256] = sample(source,x[i:i+256]-left*256-.5,y[i:i+256]-top*256-.5)
    return result


def terrarium(pixels):
    return (pixels[...,0].astype(np.float32)*256+pixels[...,1]+pixels[...,2]/256-32768)[...,None]


def survey(u, v):
    """The laser survey comes in squares of one kilometre on the Swiss grid."""
    x, y = Transformer.from_crs(3857,2056,always_xy=True).transform(*mercator(u,v))
    to_degrees = Transformer.from_crs(2056,4326,always_xy=True)
    columns, rows = (x//1000).astype(int), (y//1000).astype(int)
    result = np.full(u.shape,np.nan,np.float32)

    def place(key):
        column, row = divmod(int(key),10000)
        lon, lat = to_degrees.transform(column*1000+500,row*1000+500)
        box = f"{lon-.0005},{lat-.0005},{lon+.0005},{lat+.0005}"
        items = json.loads(fetch(f"{SURVEY}?bbox={box}&limit=20"))["features"]
        files = sorted(
            (item["id"],asset["href"]) for item in items for name,asset in item["assets"].items()
            if name.endswith("_2_2056_5728.tif") and f"{column}-{row}" in name
        )
        with rasterio.open(io.BytesIO(fetch(files[-1][1]))) as raster:
            heights = raster.read(1)[...,None]
        inside = (columns == column)&(rows == row)
        result[inside] = sample(heights,(x[inside]-column*1000)/2-.5,(row*1000+1000-y[inside])/2-.5)[...,0]

    with ThreadPoolExecutor(10) as pool:
        list(pool.map(place,np.unique(columns*10000+rows)))
    assert not np.isnan(result).any()
    return result


def buildings():
    length, width = NEAR
    corners = [mercator(a*length/2,b*width/2) for a in (-1,1) for b in (-1,1)]
    lon = [math.degrees(east/RADIUS) for east,_ in corners]
    lat = [math.degrees(2*math.atan(math.exp(north/RADIUS))-math.pi/2) for _,north in corners]
    query = f"[out:json][timeout:120];way[building]({min(lat)},{min(lon)},{max(lat)},{max(lon)});out center qt;"
    found = json.loads(fetch(BUILDINGS,urllib.parse.urlencode({"data":query}).encode()))["elements"]
    points = np.radians([(item["center"]["lon"],item["center"]["lat"]) for item in found])
    u, v = along_lake(RADIUS*points[:,0],RADIUS*np.log(np.tan(np.pi/4+points[:,1]/2)))
    inside = (abs(u) < length/2)&(abs(v) < width/2)
    return np.stack([u[inside],v[inside]],1)


def cached(name, make):
    path = work/f"{name}.npy"
    if not path.exists():
        np.save(path,make())
    return np.load(path)


def pack(heights, name):
    """Store whole metres as the difference to a plane through three neighbours."""
    metres = np.round(heights).astype(np.int32)
    guess = np.zeros_like(metres)
    guess[1:,1:] = metres[1:,:-1]+metres[:-1,1:]-metres[:-1,:-1]
    guess[0,1:], guess[1:,0] = metres[0,:-1], metres[:-1,0]
    rest = metres-guess
    rest = np.where(rest < 0,-2*rest-1,2*rest).astype(np.uint16)
    # Low and high bytes compress better apart from each other.
    split = (rest&255).astype(np.uint8).tobytes()+(rest>>8).astype(np.uint8).tobytes()
    (out/name).write_bytes(gzip.compress(split,9,mtime=0))


def picture(photo, span, size, quality, water, name):
    """Take the sunlight and the haze out of an aerial image and mark the water."""
    height, width = photo.shape[:2]
    resize = lambda values, shape, how: np.asarray(Image.fromarray(values).resize(shape,how))
    color = photo.astype(np.float32)/255
    water = resize(water.astype(np.float32),(width,height),Image.BICUBIC)[...,None].clip(0,1)
    light = color@np.array([.3,.59,.11],np.float32)
    small = resize(light,(width//8,height//8),Image.BOX)
    soft = resize(ndimage.gaussian_filter(small,20*width/span),(width,height),Image.BILINEAR)
    color = (color*(.34/np.maximum(soft,.05)).clip(.6,3.2)[...,None]**.55).clip(0,1)
    blue = (color[...,2]-color[...,:2].max(2)).clip(0,1)
    color[...,2] -= .9*blue*(1-water[...,0])
    # Water has an alpha of 0.5: browsers forget the color of fully transparent pixels.
    pixels = (np.dstack([color,1-water*.5])*255).clip(0,255).astype(np.uint8)
    Image.fromarray(pixels,"RGBA").resize(size,Image.LANCZOS).save(out/name,quality=quality,method=6,exact=True,alpha_quality=60)


def largest(mask, least=None):
    """The largest connected area of a mask, or all with at least so many pixels."""
    labels, count = ndimage.label(mask)
    sizes = ndimage.sum(mask,labels,range(1,count+1))
    return np.isin(labels,1+(np.flatnonzero(sizes > least) if least else np.argmax(sizes)))


near = cached("near-relief",lambda: survey(*grid(NEAR,2048)))
far = cached("far-relief",lambda: tiles(*grid(FAR,1536),12,RELIEF,terrarium)[...,0])
near_photo = cached("near-photo",lambda: tiles(*grid(NEAR,6144),15,PHOTO).clip(0,255).astype(np.uint8))
far_photo = cached("far-photo",lambda: tiles(*grid(FAR,4096),13,PHOTO).clip(0,255).astype(np.uint8))
homes = cached("homes",buildings)

# The surveys differ a little, so the near relief eases into the far one at its border.
u, v = grid(NEAR,2048)
pixel = lambda metres: (metres/FAR[0]+.5)*far.shape[0]-.5
edge = (np.minimum(NEAR[0]/2-abs(u),NEAR[1]/2-abs(v))/700).clip(0,1)
edge = edge*edge*(3-2*edge)
lake = largest((near > 562)&(near < 565.3))
near = ndimage.map_coordinates(far,[pixel(v),pixel(u)],order=1)*(1-edge)+np.where(lake,LAKE,near)*edge
pack(near,"near.relief")
pack(far,"far.relief")

# Other lakes are flat, low and blue.
rise, run = np.gradient(far)
steep = ndimage.maximum_filter(np.hypot(run,rise)/(FAR[0]/far.shape[0]),5)
tint = np.asarray(Image.fromarray(far_photo).resize(far.shape,Image.BOX)).astype(np.float32)
lakes = largest((steep < .02)&(tint[...,2] > tint[...,0]*1.12)&(far < 1000),700)
picture(near_photo,NEAR[0],(5120,2560),66,ndimage.gaussian_filter(lake.astype(np.float32),.6),"near.webp")
picture(far_photo,FAR[0],(3072,3072),62,ndimage.binary_dilation(lakes,iterations=2),"far.webp")

np.round(np.random.default_rng(1).permutation(homes)).astype("<i2").tofile(out/"homes.bin")
