"""The small pieces next to the names of the data formats, and the piece that does not fit.

    python pieces.py OUTPUT_DIR

JSON, CSV and XML have the shapes from the machine in cogs.py.
"""
import sys
from math import cos, pi, sin, tau
from os import environ
from pathlib import Path

from toy import (FACE, Cog, Vector, aim, ball, circle, cobalt, draw, empty, gear, moved, piece, plate, polygon, rod,
                 scene, sky, slate, studio)

out = Path(sys.argv[1])
SCALE = float(environ.get("SCALE", 1))


def block(x, y, w, d, bottom, top, group, mat=sky, corner=1.6, bevel=1.1):
    x, y = x-w/2, y-d/2
    corners = [(x+w-corner, y+d-corner, 0), (x+corner, y+d-corner, 1), (x+corner, y+corner, 2), (x+w-corner, y+corner, 3)]
    plate([[(cx+corner*cos((q+i/6)*pi/2), cy+corner*sin((q+i/6)*pi/2)) for cx, cy, q in corners for i in range(7)]], bottom, top, mat, bevel, group)


def balls(places, radius, group):
    for x, y in places:
        ball(radius, sky, group).location = (x, y, radius)


def json(g): balls([(0, 0)], 11.5, g)
def xml(g): plate([polygon(3, 8, 2.4, pi/2)], 0, 17, sky, 1.5, g)
def csv(g): block(0, 0, 19, 19, 0, 19, g, corner=2.4, bevel=1.5)
# The steps of its indentation.
def yaml(g):
    for i in range(3): block(-8+8*i, 0, 7.6, 20, 0, 21-6.5*i, g)
# One record per line.
def ndjson(g): balls([(-11, 6), (0, 0), (11, -6)], 6.2, g)
# Cells.
def excel(g):
    for x in (-8, 0, 8):
        for y in (-8, 0, 8): block(x, y, 7.4, 7.4, 0, 9, g, corner=1.2, bevel=.9)
# The schema lies on top of the data.
def avro(g):
    for i in range(3): plate([polygon(6, 11.5, 2.4)], 7*i, 7*i+6.2, sky, 1.3, g)
# A capsule, since everything is packed.
def protobuf(g):
    rod([(-7, -4, 7.5), (7, 4, 7.5)], 7.5, sky, g)
    for x, y in ((-7, -4), (7, 4)): ball(7.5, sky, g).location = (x, y, 7.5)
def flatfile(g): block(0, 0, 29, 19, 0, 4.5, g, corner=2.4)
def text(g):
    block(0, 8, 24, 7.5, 0, 9, g)
    block(0, -3, 7.5, 18, 0, 9, g)
# Key = value.
def properties(g):
    for y in (-6, 6): block(0, y, 25, 7, 0, 8, g)
# The percent sign of its escapes.
def urlencoded(g):
    rod([(-7, -10, 3.4), (7, 10, 3.4)], 3.2, sky, g)
    for x, y in ((-9, 6.5), (9, -6.5)): ball(5.4, sky, g).location = (x, y, 5.4)
def multipart(g):
    for i in range(3):
        a = tau*i/3+pi/6
        wedge = [(13*cos(a+t), 13*sin(a+t)) for t in [-.93+1.86*j/24 for j in range(25)]]
        plate([moved([(1.5*cos(a), 1.5*sin(a)), *wedge], 1.6*cos(a), 1.6*sin(a))], 0, 10, sky, 1.2, g)
# 1 and 0.
def binary(g):
    block(-9.5, 0, 6.6, 22, 0, 8, g, corner=2.6)
    plate([[(1*x+6, 1.12*y) for x, y in circle(10)], [(x+6, 1.12*y) for x, y in circle(4)]], 0, 8, sky, 1.3, g)
def lina(g):
    plate([gear(10, 2.5), circle(4)], 0, 9, cobalt, 1, g)


ORDER = [json, xml, csv, yaml, ndjson, excel, avro, protobuf, flatfile, text, properties, urlencoded, multipart, binary, lina]

studio(round(480*SCALE), round(480*SCALE), 96, (-20, -640, 760), (1, 0, 7), 760)
groups = [(make.__name__, empty()) for make in ORDER]
for make, (_, group) in zip(ORDER, groups):
    make(group)


def only(visible):
    for _, group in groups:
        for obj in group.children:
            obj.hide_render = group is not visible


def size(width, height):
    scene.render.resolution_x, scene.render.resolution_y = round(width*SCALE), round(height*SCALE)


for name, group in groups:
    only(group)
    draw(out/f"{name}.png")
# Next to the names they are too small for shadows.
size(120, 120)
scene.objects["Floor"].hide_render, scene.camera.data.lens = True, 930
aim(scene.camera, (0, 0, 7))
for name, group in groups:
    only(group)
    draw(out/f"{name}-small.png")
scene.objects["Floor"].hide_render = False

# A cube on a cog with round pockets.
only(None)
wheel = Cog(7, slate, (0, 0, 0), 1, "json", 41, .1)
for i in range(7):
    angle, wrong = .1+tau*i/7, i == 5
    if i in (0, 3, 4, 5, 6):
        guest = piece("csv" if wrong else "json")
        guest.location = wheel.at(angle, FACE+3.6 if wrong else 9)+Vector((2, 5, 0) if wrong else (0, 0, 0))
        guest.rotation_euler = (.12, .4, .35) if wrong else (0, 0, 0)
size(900, 640)
scene.camera.data.lens, scene.camera.location = 196, (-20, -640, 700)
aim(scene.camera, (5, -5, 8))
draw(out/"misfit.png")
