"""Render the still artwork and the film's three animated camera moves."""

import argparse
from math import cos, sin, tau
from pathlib import Path

from airmail import fly, head, plane, propeller
from studio import camera, point_at, render, scene

FPS = 24
SHOTS = ((0, 7), (20, 27), (30, 36))


def ease(t, start, end):
    f = max(0, min((t - start) / (end - start), 1))
    return f * f * (3 - 2 * f)


def pose(t):
    fly(t)
    pitch = .047 * sin(t*2.7)
    if t < 7:
        # Dolly out from the spinning prop. Level off, then bank into a cloud.
        reveal = ease(t, .14, 2.64)
        bank = ease(t, 5.1, 7)
        plane.rotation_euler = (.04+.14*reveal-.63*bank+.055*sin(t*2),
                                .096*cos(t*1.1)+.27*bank, -.063*sin(t*1.9))
        position = (-4.2-2.95*reveal+.82*sin(t*.71)-1.2*bank,
                    -2.35-6.2*reveal+1.55*bank, 1.035+2.75*reveal-.49*sin(t))
        target = (-1.71+1.65*reveal, 0, .06+.062*reveal)
        roll = -.33+.23*reveal+.08*sin(t*1.2)
    elif t < 27:
        # Track the plane from the wing tip to a frontal, climbing turn.
        f = ease(t, 20, 27)
        plane.rotation_euler = (-.36+.83*f+.12*cos(t*2.3), .05+pitch+.19*f, 0)
        position = (2.1-12.47*f, -10.58+8.87*f-1.82*sin(f*tau/2), 4.93-3.89*f)
        target = (0,0,.13)
        roll = .19*cos(f*3.1)
    else:
        # Fly up through the last cloud layer to meet the pilot.
        f = ease(t, 30, 34.6)
        plane.rotation_euler = (.56-.51*f+.055*sin(t*2.2), .045+pitch, .035*sin(t))
        position = (-9.3+3.61*f,-4.88-3.71*f,1.28+2.61*f+.14*sin(t*2.3))
        target = (-.1,0,.09)
        roll = .08-.19*f
    point_at(camera,position,target,roll)


def still(out):
    fly(.285)
    propeller.rotation_euler.x = -.52
    plane.rotation_euler = (.13,-.028,0)
    point_at(camera,(-6.35,-8.05,3.75),(-.068,0,.128),-.14)
    camera.data.lens = 74
    render(out/"airmail.png",2400,1728,64)
    camera.data.lens = 54
    point_at(camera,(-1.1,-1.47,1.66),(.45,0,1.03),-.075)
    head.rotation_euler.z = .79
    render(out/"fox.png",960,960,48)


def film(out, first, last, proof):
    camera.data.lens = 52
    scene.render.fps = FPS
    scene.render.use_motion_blur = True
    scene.render.motion_blur_shutter = .185
    # The prop moves far enough during each exposure to blur optically.
    for index in (-1, FPS*36+1):
        propeller.rotation_euler.x = .27+tau*index*16.8/FPS
        propeller.keyframe_insert(data_path="rotation_euler", index=0, frame=index)
    animation = propeller.animation_data.action
    for curve in animation.layers[0].strips[0].channelbags[0].fcurves:
        for key in curve.keyframe_points:
            key.interpolation = "LINEAR"
    frames = [n for a,b in SHOTS for n in range(a*FPS,b*FPS) if first <= n < last]
    if proof:
        frames = [0, 26, 48, 87, 148, 166, 481, 530, 588, 625, 721, 748, 803, 860]
    for index in frames:
        dest = out / f"{'test-' if proof else ''}{index:04}.png"
        if not proof and dest.is_file():
            continue
        camera.data.lens = 46 if 20*FPS <= index < 27*FPS else 52
        pose(index / FPS)
        scene.frame_set(index)
        render(dest, *( (640,416,6) if proof else (1728,1120,24) ))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("mode", choices=["still","proof","film"])
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--last", type=int, default=36*FPS)
    args = parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    if args.mode == "still":
        still(args.out)
    else:
        film(args.out, args.first, args.last, args.mode == "proof")
