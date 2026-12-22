"""Draws the fidus logo: a Roman arch that only stands if the keystone fits.

Usage: python3 draw.py FOLDER
"""
import pathlib
import sys
from math import asin, cos, pi, sin

CX, CY = 60, 66          # center of the arch
RI, RO = 29, 50          # inner and outer radius
JOINT = 4.5              # width of the joint between stones
FOOT = 104                # where the columns end
KEY = 40               # degrees taken by the keystone
LIFT = 3                # how far the keystone sticks out

def f(x): return f"{x:.2f}".rstrip("0").rstrip(".")
def p(r, a): return CX + r*cos(a), CY - r*sin(a)

def stone(a0, a1, ri, ro, ma=1, mb=1):
    """A stone between two angles, with an even joint along its length (parallel, not a wedge)."""
    h = JOINT/2
    pts = [p(ri, a0+ma*asin(h/ri)), p(ro, a0+ma*asin(h/ro)), p(ro, a1-mb*asin(h/ro)), p(ri, a1-mb*asin(h/ri))]
    q = [f"{f(x)} {f(y)}" for x, y in pts]
    return f"M{q[0]}L{q[1]}A{ro} {ro} 0 0 0 {q[2]}L{q[3]}A{ri} {ri} 0 0 1 {q[0]}Z"

def symbol():
    k = KEY*pi/180
    d0 = pi/2-k/2
    stones = []
    n = 2
    for i in range(n):
        a0, a1 = i*d0/n, (i+1)*d0/n
        stones.append(stone(a0, a1, RI, RO))
        stones.append(stone(pi-a1, pi-a0, RI, RO))
    y0 = CY+JOINT/2
    for x in (CX-RO, CX+RI):
        stones.append(f"M{x} {f(y0)}H{x+RO-RI}V{FOOT}H{x}Z")
    # The keystone: straight sides toward the center, flat top and bottom.
    h = JOINT/2
    def side(r_y, s):
        # point on the side of the keystone (moved by half a joint) at height r_y
        t = k/2
        return CX + s*(r_y*sin(t)/cos(t) - h/cos(t)), CY - r_y
    ri_y, ro_y = RI*cos(k/2)-1, RO+LIFT
    a, b, c, d = side(ro_y,-1), side(ro_y,1), side(ri_y,1), side(ri_y,-1)
    key = "M"+"L".join(f"{f(x)} {f(y)}" for x, y in (a,b,c,d))+"Z"
    return "".join(stones), key

def letters():
    """Custom letters, with an even stroke and straight cuts, as if carved from the same stone.

    Baseline at y=0, stroke of 12, x-height of 44. Curves overshoot by 1 above and below.
    """
    out = [
        "M10 0V-52a14 14 0 0 1 14 -14h2M0 -38h26",  # f
        "M44 0V-44",  # i
        "M98 0V-72M98 -22a16.5 16 0 1 0 -33 0a16.5 16 0 1 0 33 0",  # d
        "M118 -44V-21a15.5 15 0 0 0 31 0V-44M149 -21V0",  # u
    ]
    # The s is two half ovals, slightly thinner so its gaps can breathe.
    cx, rx, ry = 182, 12.5, 8.6
    w = 40*pi/180
    s = (f"M{f(cx+rx*cos(w))} {f(-22-ry-ry*sin(w))}A{rx} {ry} 0 1 0 {cx} -22"
         f"A{rx} {ry} 0 1 1 {f(cx-rx*cos(w))} {f(-22+ry+ry*sin(w))}")
    return out, s, 44, 200

def dot(x):
    """The dot of the i is the same keystone, scaled, with its top at ascender height."""
    k = KEY*pi/360
    height, low = 13, 4.6
    high = low + height*sin(k)/cos(k)
    return f"M{f(x-high)} -72h{f(2*high)}L{f(x+low)} {-72+height}H{f(x-low)}Z"

INK = {"light": "#17212b", "dark": "#f2efe8"}
SEAL = {"light": "#c9302c", "dark": "#ff5a4d"}

def svg(tone, full):
    stones, key = symbol()
    t, l = INK[tone], SEAL[tone]
    box = "8 5 104 104"
    text = ""
    if full:
        strokes, letter_s, px, width = letters()
        x, e = 142, 1.18
        box = f"0 0 {round(x + width*e + 10)} 114"
        text = (f'<g transform="translate({x} {FOOT}) scale({e})"><path fill="none" stroke="{t}" stroke-width="12" d="'
                 + "".join(strokes) + f'"/><path fill="none" stroke="{t}" stroke-width="11" d="{letter_s}"/><path fill="{l}" d="{dot(px)}"/></g>')
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}" role="img" aria-label="fidus">'
            f'<path fill="{t}" d="{stones}"/><path fill="{l}" d="{key}"/>{text}</svg>\n')

out = pathlib.Path(sys.argv[1])
for tone in INK:
    (out/f"fidus-{tone}.svg").write_text(svg(tone, True))
    (out/f"icon-{tone}.svg").write_text(svg(tone, False))
