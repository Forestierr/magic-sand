#!/usr/bin/env python3
"""
Génère la planche imprimable A4 des 12 pions ArUco (DICT_4X4_50, IDs 0 à 11) pour Magic Sand v2.2 :
    docs/Pions_ArUco_Magic_Sand.pdf

Répartition officielle :
  - IDs 0..5  : Village / Ville (Monde Vivant)
  - IDs 6..7  : Port / Phare orientable (Monde Vivant)
  - IDs 8..9  : Source d'eau continue (Pluie & Rivières)
  - ID  10    : Nuage / Pluie locale (Pluie & Rivières)
  - ID  11    : Girouette / Direction du vent (Pluie & Rivières)

Imprimer à l'échelle 100 % (sans ajustement) sur papier mat, découper suivant les pointillés
et coller sur des cubes en bois (5×5 cm) ou des bouchons/cartons rigides.
"""

import os
import cairo
import gi

gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Pango, PangoCairo

MM_TO_PT = 72.0 / 25.4
PAGE_W = 210.0 * MM_TO_PT
PAGE_H = 297.0 * MM_TO_PT

# Octets officiels OpenCV DICT_4X4_50 (rotation 0, identiques à crates/sand-core/src/aruco.rs)
DICT_4X4_50_ROT0 = [
    (181, 50),  # 0
    (15, 154),  # 1
    (51, 45),   # 2
    (153, 70),  # 3
    (84, 158),  # 4
    (121, 205), # 5
    (158, 46),  # 6
    (196, 242), # 7
    (254, 218), # 8
    (207, 86),  # 9
    (249, 145), # 10
    (17, 167),  # 11
]

TOKENS = [
    (0,  "Village #0",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (1,  "Village #1",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (2,  "Village #2",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (3,  "Village #3",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (4,  "Village #4",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (5,  "Village #5",       "Monde Vivant",      (0.85, 0.47, 0.02), False),
    (6,  "Port / Phare #6",  "Faisceau → 0°",     (0.86, 0.15, 0.15), True),
    (7,  "Port / Phare #7",  "Faisceau → 0°",     (0.86, 0.15, 0.15), True),
    (8,  "Source d'eau #8",  "Pluie & Rivières",  (0.01, 0.52, 0.78), False),
    (9,  "Source d'eau #9",  "Pluie & Rivières",  (0.01, 0.52, 0.78), False),
    (10, "Nuage #10",        "Pluie locale",      (0.28, 0.38, 0.52), False),
    (11, "Girouette #11",    "Sens du vent → 0°", (0.06, 0.65, 0.91), True),
]


def draw_text(ctx, x, y, width, markup, font="Sans 9", color=(0.12, 0.18, 0.25), align=Pango.Alignment.CENTER):
    layout = PangoCairo.create_layout(ctx)
    PangoCairo.context_set_resolution(layout.get_context(), 72.0)
    layout.set_font_description(Pango.FontDescription(font))
    layout.set_width(int(width * Pango.SCALE))
    layout.set_alignment(align)
    layout.set_markup(markup.replace(" & ", " &amp; "))
    ctx.save()
    ctx.set_source_rgb(*color)
    ctx.move_to(x, y)
    PangoCairo.show_layout(ctx, layout)
    ctx.restore()


def marker_grid_6x6(marker_id: int):
    b0, b1 = DICT_4X4_50_ROT0[marker_id]
    code = (b0 << 8) | b1
    grid = [[False] * 6 for _ in range(6)]
    for r in range(4):
        for c in range(4):
            bit_idx = 15 - (r * 4 + c)
            grid[r + 1][c + 1] = ((code >> bit_idx) & 1) != 0
    return grid


def draw_token(ctx, cx, cy, card_w, card_h, marker_size, token):
    marker_id, title, subtitle, accent, show_dir = token
    x0 = cx - card_w * 0.5
    y0 = cy - card_h * 0.5

    # Trait de découpe en pointillés
    ctx.save()
    ctx.set_source_rgb(0.68, 0.74, 0.80)
    ctx.set_line_width(0.75)
    ctx.set_dash([4.0, 3.0])
    ctx.rectangle(x0, y0, card_w, card_h)
    ctx.stroke()
    ctx.restore()

    # Bandeau supérieur discret (hors zone blanche de sécurité du code)
    draw_text(ctx, x0 + 2, y0 + 2.2 * MM_TO_PT, card_w - 4, f"<b>{title}</b>", font="Sans 8.2", color=accent)

    # Carré ArUco 6×6 parfaitement centré avec large bordure blanche de sécurité (quiet zone >= 6 mm)
    mx0 = cx - marker_size * 0.5
    my0 = cy - marker_size * 0.5 + 0.8 * MM_TO_PT
    cell = marker_size / 6.0
    grid = marker_grid_6x6(marker_id)

    # Fond blanc pur garanti sur la quiet zone
    qz = 4.5 * MM_TO_PT
    ctx.set_source_rgb(1.0, 1.0, 1.0)
    ctx.rectangle(mx0 - qz, my0 - qz, marker_size + 2 * qz, marker_size + 2 * qz)
    ctx.fill()

    # Dessine chaque cellule noire avec léger recouvrement (0.15 pt) pour éviter tout interstice antialiasé
    ctx.set_source_rgb(0.0, 0.0, 0.0)
    for r in range(6):
        for c in range(6):
            if not grid[r][c]:
                ctx.rectangle(mx0 + c * cell - 0.1, my0 + r * cell - 0.1, cell + 0.2, cell + 0.2)
    ctx.fill()

    # Légende inférieure + flèche d'orientation 0° (vers la droite) si pion orientable
    sub_y = y0 + card_h - 5.2 * MM_TO_PT
    draw_text(ctx, x0 + 2, sub_y, card_w - 4, subtitle, font="Sans 7.0", color=(0.35, 0.42, 0.50))

    if show_dir:
        # Petite flèche discrète sur le bord droit du cadre indiquant l'axe 0°
        ax = x0 + card_w - 3.6 * MM_TO_PT
        ay = cy + 0.8 * MM_TO_PT
        ctx.save()
        ctx.set_source_rgb(*accent)
        ctx.move_to(ax - 2.2 * MM_TO_PT, ay - 2.0 * MM_TO_PT)
        ctx.line_to(ax + 1.4 * MM_TO_PT, ay)
        ctx.line_to(ax - 2.2 * MM_TO_PT, ay + 2.0 * MM_TO_PT)
        ctx.close_path()
        ctx.fill()
        ctx.restore()


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_path = os.path.join(root, "docs", "Pions_ArUco_Magic_Sand.pdf")
    os.makedirs(os.path.dirname(out_path), exist_ok=True)

    surface = cairo.PDFSurface(out_path, PAGE_W, PAGE_H)
    ctx = cairo.Context(surface)

    # Fond blanc pur
    ctx.set_source_rgb(1.0, 1.0, 1.0)
    ctx.paint()

    # En-tête compact
    draw_text(
        ctx,
        14 * MM_TO_PT,
        10 * MM_TO_PT,
        PAGE_W - 28 * MM_TO_PT,
        "<b>Magic Sand v2.2 — Planche de pions tangibles ArUco (DICT_4X4_50, IDs 0 à 11)</b>",
        font="Sans 11.5",
        color=(0.075, 0.161, 0.239),
    )
    draw_text(
        ctx,
        14 * MM_TO_PT,
        16.5 * MM_TO_PT,
        PAGE_W - 28 * MM_TO_PT,
        "Imprimer à <b>100 % (A4, papier mat)</b> • Découper sur les pointillés et coller sur des cubes (~5 cm) ou jetons rigides • "
        "Conserver la bordure blanche autour du carré noir.",
        font="Sans 7.8",
        color=(0.35, 0.42, 0.50),
    )

    # Grille 3 colonnes × 4 lignes (12 pions de 58 mm × 60 mm, marqueur noir 38 mm × 38 mm)
    cols = 3
    rows = 4
    card_w = 58.0 * MM_TO_PT
    card_h = 60.0 * MM_TO_PT
    gap_x = 5.0 * MM_TO_PT
    gap_y = 4.5 * MM_TO_PT
    marker_size = 38.0 * MM_TO_PT

    grid_w = cols * card_w + (cols - 1) * gap_x
    start_x = (PAGE_W - grid_w) * 0.5 + card_w * 0.5
    start_y = 26.5 * MM_TO_PT + card_h * 0.5

    for idx, token in enumerate(TOKENS):
        c = idx % cols
        r = idx // cols
        cx = start_x + c * (card_w + gap_x)
        cy = start_y + r * (card_h + gap_y)
        draw_token(ctx, cx, cy, card_w, card_h, marker_size, token)

    draw_text(
        ctx,
        14 * MM_TO_PT,
        PAGE_H - 9.5 * MM_TO_PT,
        PAGE_W - 28 * MM_TO_PT,
        "Magic Sand v2 — Détection locale 100 % autonome (Kinect RGB) • 0–5 Village • 6–7 Port/Phare • 8–9 Source d'eau • 10 Nuage • 11 Girouette",
        font="Sans 7.5",
        color=(0.45, 0.50, 0.58),
    )

    surface.show_page()
    surface.finish()
    print(f"Planche ArUco générée avec succès : {out_path} ({os.path.getsize(out_path)} octets)")


if __name__ == "__main__":
    main()
