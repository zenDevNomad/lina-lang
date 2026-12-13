"""Special Delivery. Original score in D, 18 bars at 120 BPM, and Foley."""
from math import pi
from pathlib import Path
import sys

import numpy as np
from scipy.io.wavfile import write
from scipy.signal import butter, fftconvolve, sosfilt

SR = 48_000
BEAT = .5
rng = np.random.default_rng(108)
timeline = np.arange(36 * SR) / SR
mix = np.zeros((len(timeline), 2))


def band(source, lo, hi):
    return sosfilt(butter(2, (lo, hi), btype="bandpass", fs=SR, output="sos"), source)


def times(duration):
    return np.arange(round(SR * duration)) / SR


def stereo(start, wave, strength, pan=0):
    pos = round(start * SR)
    levels = np.sqrt([.5-.5*pan, .5+.5*pan]) * strength
    stop = min(len(mix)-pos, len(wave))
    if stop > 0:
        mix[pos:pos+stop] += wave[:stop, None] * levels


def voice(beat, note, instrument, volume, pan=0, length=1.1):
    t = times(length)
    freq = 440 * 2 ** ((note-69)/12)
    ph = t * 2 * pi * freq
    if instrument == "keys":
        # Felt hammers, slightly stretched partials.
        tone = np.sin(ph + 1.24 * np.exp(-13*t) * np.sin(2*ph))
        tone += .27*np.sin(2.001*ph) + .1*np.cos(3.017*ph)*np.exp(-5*t)
        env = (1-np.exp(-170*t))*np.exp(-2.7*t)
    elif instrument == "bass":
        tone = np.sin(ph) + .38*np.sin(ph*2) + .16*np.sin(ph*3)*np.exp(-8*t)
        env = (1-np.exp(-100*t))*np.exp(-2.0*t)
    elif instrument == "bell":
        tone = np.cos(ph) + np.exp(-9*t)*(.32*np.cos(ph*3.018)+.19*np.sin(ph*4.74))
        env = (1-np.exp(-480*t))*np.exp(-3.7*t)
    elif instrument == "pluck":
        tone = np.sin(ph)+.39*np.sin(ph*2.002)+.22*np.sin(ph*3.014)*np.exp(-3*t)
        tone += band(rng.normal(size=len(t)), 380, 4200)*np.exp(-82*t)
        env = (1-np.exp(-450*t))*np.exp(-8.2*t)
    else:
        # A small section with an independent bow speed for every player.
        tone = 0
        for offset in (-4.2, 1, 4):
            phi = ph * 2**(offset/1200) + rng.random()*pi
            phi += .28*np.sin(t*rng.uniform(29, 34)+rng.random()*pi)
            tone += sum(np.sin(phi*i)/i**1.53 for i in range(1, 6))/2
        env = np.sin(pi*t/length)**1.35
    wave = tone * env * np.clip((length-t)*12, 0, 1)
    stereo(max(0, BEAT*beat + rng.uniform(-.005, .005)), wave, volume, pan)


chords = {
    "D": (38, 57, 62, 66, 76), "A": (33, 57, 61, 64, 71),
    "G": (31, 55, 62, 66, 71), "Bm": (35, 54, 59, 62, 69),
    "E": (40, 55, 59, 62, 66), "F#": (42, 57, 61, 66, 73),
    "Asus": (33, 55, 62, 64, 69), "D6": (38, 54, 59, 64, 69),
}
progression = "D G Bm A D6 F# G E Asus D G A Bm G E Asus D D".split()
for bar, name in enumerate(progression):
    base = bar*4
    root, *notes = chords[name]
    quiet = 4 <= bar < 9
    for i, pitch in enumerate(notes):
        pan = (i-1.5)*.4
        voice(base+i*.03, pitch, "keys", .096 if quiet else .114, pan, 2.4)
        if bar not in (4, 5, 6, 7, 17):
            voice(base-.58 if bar else 0, pitch+12, "string", .064, -pan, 2.9)
    if bar == 17:
        break
    voice(base, root, "bass", .235, 0, 1.32)
    voice(base+2.35, root+7, "bass", .152, 0, .8)
    for i, order in enumerate([0,2,1,3,2,0,1,2]):
        if 5 <= bar <= 8 and i%2 == 0:
            continue
        voice(base+i/2+.065*(i%2), notes[order], "pluck", .069+(i%3)*.016, (-1)**i*.46, .57)

# Pickup, four-note theme, answer, woodwind-like middle eight and final cadence.
melody = [
    [(1.5, 69), (2, 74), (2.5, 76), (3, 78)],
    [(0, 81), (1.5, 78), (2, 76), (3, 74)],
    [(0, 73), (.5, 74), (1.5, 78), (3, 81)],
    [(0, 83), (1, 81), (2.5, 76), (3, 73)],
    [(0, 74), (2, 69), (3, 66)], [(0, 73), (3, 69)],
    [(0, 71), (1.5, 74), (2, 76), (3, 78)],
    [(0, 79), (2, 78), (2.5, 76), (3, 74)],
    [(.5, 69), (1, 73), (1.5, 76), (2, 81), (3.5, 83)],
    [(0, 86), (2.5, 81), (3, 78)],
    [(0, 79), (.5, 78), (1.5, 76), (2.5, 74), (3, 71)],
    [(0, 73), (1, 76), (1.5, 81), (2.5, 83), (3, 85)],
    [(0, 86), (1.5, 85), (2, 81), (3, 78)],
    [(0, 79), (2, 74), (3.5, 71)],
    [(0, 76), (1.5, 71), (2, 74), (2.5, 76), (3, 78)],
    [(0, 81), (1, 83), (1.5, 81), (2, 76), (3, 73)],
    [(0, 74), (1, 78), (2, 81), (3, 86)],
    [(.5, 90)],
]
for bar, line in enumerate(melody):
    for step, note in line:
        beat = bar*4+step
        voice(beat, note, "keys", .205, .09, 1.65)
        voice(beat, note+(0 if note > 79 else 12), "bell", .075, -.26, 1.9)

for beat in range(4, 67):
    at = beat*BEAT
    if beat%2 == 0:
        t = times(.42)
        kick = np.sin(2*pi*(54*t+1.6*(1-np.exp(-41*t)))) * np.exp(-14*t)
        stereo(at, kick, .27 if beat%4 == 0 else .19)
    else:
        for i in range(3):
            t = times(.14)
            tap = band(rng.normal(size=len(t)), 780, 7900) * np.exp(-46*t)
            stereo(at+i*.012, tap, .103-i*.021, -.19+.2*i)
    for sub in (.05, .56):
        t = times(.18)
        brush = band(rng.normal(size=len(t)), 6540, 14000) * np.exp(-35*t)
        stereo(at+sub*BEAT, brush, .069, .48 if sub>.1 else -.5)

# The music shares a short, wide room. Leave the effects up front.
for ch in range(2):
    t = times(1.76)
    room = rng.normal(size=len(t))*np.exp(-3.9*t)*(t>.034)
    room = band(room, 240, 6800)
    room /= np.linalg.norm(room)
    mix[:, ch] += fftconvolve(mix[:, ch], room)[:len(mix)]*.265

for start, stop, speed in [(0, 7, 1), (20, 26.8, .83), (30.4, 36, .72)]:
    t = times(stop-start)
    x = t/(stop-start)
    # Pitched propeller whir and a wash of air as it passes the camera.
    angle = 2*pi*speed*(85*t+12*np.sin(t*.85)+.23*np.sin(9*t))
    hum = np.sin(angle)+.35*np.sin(3*angle)+.18*np.cos(6*angle)
    air = band(rng.normal(size=len(t)), 100, 1450)
    flutter = hum*.32+air*(.78+.22*np.cos(angle))
    env = (.28+.66*np.cos(x*pi)**6)*np.clip((1-x)*7, 0, 1)
    if start:
        env *= np.clip(x*9, 0, 1)
    for side in (-1, 1):
        stereo(start, flutter*env*(1+side*(1-2*x)), .177, side*.81)

for end in [2.28, 7.07, 10.77, 17.76, 20.48, 26.72, 30.68]:
    t = times(.84)
    sweep = band(rng.normal(size=len(t)), 240, 2350)
    for side in (-1, 1):
        stereo(end-.67, sweep*np.sin(pi*t/.84)**4*(1+side*(t-.42)*2), .162, side*.83)

for start in [7.28, 7.86, 8.53, 11.02, 12.30, 13.66, 15.18, 17.8, 18.17, 18.52, 27.1, 28.18, 28.57, 28.91]:
    for j in range(4):
        t = times(.094)
        clack = band(rng.normal(size=len(t)), 1500, 8300)*np.exp(-150*t)
        clack += .36*np.sin(2*pi*(480+j*170)*t)*np.exp(-89*t)
        stereo(start+.057*j, clack, .14, rng.uniform(-.43, .43))

for at in [7.09, 19.23, 31.52]:
    t = times(.37)
    thump = (band(rng.normal(size=len(t)), 140, 7400)*np.exp(-73*t)
             + np.sin(2*pi*119*t)*np.exp(-20*t))
    stereo(at, thump, .479)

# Leave headroom for AAC. Resolve the last chime into silence.
mix *= (np.clip(timeline/.025, 0, 1)*np.clip((36-timeline)/1.12, 0, 1)**1.3)[:, None]
master = np.tanh(mix*1.52)
write(Path(sys.argv[1]) / "score.wav", SR, (master*(29300/np.max(abs(master)))).astype("<i2"))
