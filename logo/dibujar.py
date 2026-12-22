"""Dibuja el logo de fidus: un arco romano que solo se sostiene si la clave encaja.

Uso: python3 dibujar.py CARPETA
"""
import pathlib
import sys
from math import asin, cos, pi, sin

CX, CY = 60, 66          # centro del arco
RI, RO = 29, 50          # radios de adentro y de afuera
JUNTA = 4.5              # ancho de la junta entre piedras
PIE = 104                # dónde terminan las columnas
CLAVE = 40               # grados que ocupa la clave
SOBRE = 3                # cuánto sobresale la clave

def f(x): return f"{x:.2f}".rstrip("0").rstrip(".")
def p(r, a): return CX + r*cos(a), CY - r*sin(a)

def dovela(a0, a1, ri, ro, ma=1, mb=1):
    """Piedra entre dos ángulos, con la junta pareja a lo largo (paralela, no en cuña)."""
    h = JUNTA/2
    pts = [p(ri, a0+ma*asin(h/ri)), p(ro, a0+ma*asin(h/ro)), p(ro, a1-mb*asin(h/ro)), p(ri, a1-mb*asin(h/ri))]
    q = [f"{f(x)} {f(y)}" for x, y in pts]
    return f"M{q[0]}L{q[1]}A{ro} {ro} 0 0 0 {q[2]}L{q[3]}A{ri} {ri} 0 0 1 {q[0]}Z"

def simbolo():
    k = CLAVE*pi/180
    d0 = pi/2-k/2
    piedras = []
    n = 2
    for i in range(n):
        a0, a1 = i*d0/n, (i+1)*d0/n
        piedras.append(dovela(a0, a1, RI, RO))
        piedras.append(dovela(pi-a1, pi-a0, RI, RO))
    y0 = CY+JUNTA/2
    for x in (CX-RO, CX+RI):
        piedras.append(f"M{x} {f(y0)}H{x+RO-RI}V{PIE}H{x}Z")
    # La clave: lados rectos hacia el centro, tapa y base planas.
    h = JUNTA/2
    def lado(r_y, s):
        # punto sobre el lado de la clave (desplazado la mitad de la junta) a la altura r_y
        t = k/2
        return CX + s*(r_y*sin(t)/cos(t) - h/cos(t)), CY - r_y
    ri_y, ro_y = RI*cos(k/2)-1, RO+SOBRE
    a, b, c, d = lado(ro_y,-1), lado(ro_y,1), lado(ri_y,1), lado(ri_y,-1)
    clave = "M"+"L".join(f"{f(x)} {f(y)}" for x, y in (a,b,c,d))+"Z"
    return "".join(piedras), clave

def letras():
    """Letras propias, de trazo parejo y cortes rectos, como talladas en la misma piedra.

    Línea base en y=0, trazo de 12, altura de la x 44. Las curvas se pasan 1 arriba y abajo.
    """
    out = [
        "M10 0V-52a14 14 0 0 1 14 -14h2M0 -38h26",  # f
        "M44 0V-44",  # i
        "M98 0V-72M98 -22a16.5 16 0 1 0 -33 0a16.5 16 0 1 0 33 0",  # d
        "M118 -44V-21a15.5 15 0 0 0 31 0V-44M149 -21V0",  # u
    ]
    # La s son dos medios óvalos; va un poco más delgada para que respiren sus huecos.
    cx, rx, ry = 182, 12.5, 8.6
    w = 40*pi/180
    s = (f"M{f(cx+rx*cos(w))} {f(-22-ry-ry*sin(w))}A{rx} {ry} 0 1 0 {cx} -22"
         f"A{rx} {ry} 0 1 1 {f(cx-rx*cos(w))} {f(-22+ry+ry*sin(w))}")
    return out, s, 44, 200

def punto(x):
    """El punto de la i es la misma clave, a escala, con la tapa a la altura de las ascendentes."""
    k = CLAVE*pi/360
    alto, abajo = 13, 4.6
    arriba = abajo + alto*sin(k)/cos(k)
    return f"M{f(x-arriba)} -72h{f(2*arriba)}L{f(x+abajo)} {-72+alto}H{f(x-abajo)}Z"

TINTA = {"claro": "#17212b", "oscuro": "#f2efe8"}
LACRE = {"claro": "#c9302c", "oscuro": "#ff5a4d"}

def svg(tono, completo):
    piedras, clave = simbolo()
    t, l = TINTA[tono], LACRE[tono]
    caja = "8 5 104 104"
    texto = ""
    if completo:
        trazos, ese, px, fin = letras()
        x, e = 142, 1.18
        caja = f"0 0 {round(x + fin*e + 10)} 114"
        texto = (f'<g transform="translate({x} {PIE}) scale({e})"><path fill="none" stroke="{t}" stroke-width="12" d="'
                 + "".join(trazos) + f'"/><path fill="none" stroke="{t}" stroke-width="11" d="{ese}"/><path fill="{l}" d="{punto(px)}"/></g>')
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{caja}" role="img" aria-label="fidus">'
            f'<path fill="{t}" d="{piedras}"/><path fill="{l}" d="{clave}"/>{texto}</svg>\n')

out = pathlib.Path(sys.argv[1])
for tono in TINTA:
    (out/f"fidus-{tono}.svg").write_text(svg(tono, True))
    (out/f"icono-{tono}.svg").write_text(svg(tono, False))
