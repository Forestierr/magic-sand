#!/usr/bin/env python3
"""
Génère le Guide Enseignant illustré et imprimable au format PDF (A4, 4 pages) :
    docs/Guide_Enseignant_Magic_Sand.pdf

Design éditorial sobre et structuré (palette cohérente sur les 4 pages :
Ardoise #0F172A + Bleu Océan #0284C7 + Surfaces claires #F8FAFC / #CBD5E1).
Utilise Cairo + PangoCairo (100 % vectoriel, UTF-8 complet).
"""

import math
import os
import cairo
import gi

gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Pango, PangoCairo

PAGE_W = 595.28
PAGE_H = 841.89
MARGIN = 40.0
CONTENT_W = PAGE_W - 2 * MARGIN

# =============================================================================
# Palette éditoriale unifiée (sobre, structurée, lisible à l'écran et imprimée)
# =============================================================================
C_INK = (0.059, 0.090, 0.165)         # #0F172A — Titres & surfaces sombres
C_SLATE = (0.118, 0.161, 0.231)       # #1E293B — Sous-titres / blocs techniques
C_TEXT = (0.200, 0.255, 0.333)        # #334155 — Texte courant
C_MUTED = (0.392, 0.455, 0.545)       # #64748B — Légendes & notes
C_ACCENT = (0.008, 0.518, 0.780)      # #0284C7 — Couleur principale unique
C_ACCENT_DARK = (0.012, 0.412, 0.631) # #0369A1 — Texte accent lisible
C_ACCENT_SOFT = (0.941, 0.976, 1.000) # #F0F9FF — Surface accent très douce
C_ACCENT_LINE = (0.729, 0.902, 0.992) # #BAE6FD — Filet accent doux
C_SURFACE = (0.973, 0.980, 0.988)     # #F8FAFC — Fond de carte standard
C_SURFACE_ALT = (0.945, 0.961, 0.976) # #F1F5F9 — Fond de panneau léger
C_BORDER = (0.796, 0.835, 0.882)      # #CBD5E1 — Bordure fine standard
C_WHITE = (1.0, 1.0, 1.0)

# Accents sémantiques discrets (uniquement pour voyants & alerte 12 V)
C_OK = (0.086, 0.639, 0.290)          # #16A34A — Voyant vert
C_WARN = (0.706, 0.325, 0.035)        # #B45309 — Alerte 12 V sobre (ambre foncé)
C_WARN_SOFT = (1.000, 0.984, 0.937)   # #FFFBEF — Fond alerte très doux
C_SAND = (0.933, 0.875, 0.745)        # #EEDFBE — Sable naturel doux
C_SAND_LINE = (0.745, 0.643, 0.455)   # #BEA474 — Contour sable


def rounded_rect(ctx, x, y, w, h, r=8.0):
    r = min(r, w / 2.0, h / 2.0)
    ctx.new_path()
    ctx.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    ctx.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    ctx.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    ctx.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    ctx.close_path()


def draw_card(ctx, x, y, w, h, fill=C_SURFACE, stroke=C_BORDER, radius=8.0, lw=0.85, left_bar=None):
    rounded_rect(ctx, x, y, w, h, radius)
    ctx.set_source_rgb(*fill)
    ctx.fill_preserve()
    if stroke is not None:
        ctx.set_source_rgb(*stroke)
        ctx.set_line_width(lw)
        ctx.stroke()
    else:
        ctx.new_path()

    if left_bar is not None:
        ctx.save()
        rounded_rect(ctx, x, y, w, h, radius)
        ctx.clip()
        ctx.set_source_rgb(*left_bar)
        ctx.rectangle(x, y, 3.5, h)
        ctx.fill()
        ctx.restore()


def draw_ortho_cable(ctx, pts, color, lw=1.8, radius=8.0):
    """Trace un câble technique orthogonal avec coudes arrondis propres et connecteurs d'extrémité."""
    if len(pts) < 2:
        return
    ctx.save()
    ctx.new_path()
    ctx.move_to(pts[0][0], pts[0][1])
    for i in range(1, len(pts) - 1):
        x0, y0 = pts[i - 1]
        x1, y1 = pts[i]
        x2, y2 = pts[i + 1]
        v1x, v1y = x1 - x0, y1 - y0
        v2x, v2y = x2 - x1, y2 - y1
        l1 = math.hypot(v1x, v1y)
        l2 = math.hypot(v2x, v2y)
        if l1 < 1e-3 or l2 < 1e-3:
            ctx.line_to(x1, y1)
            continue
        r = min(radius, l1 * 0.45, l2 * 0.45)
        ax = x1 - (v1x / l1) * r
        ay = y1 - (v1y / l1) * r
        bx = x1 + (v2x / l2) * r
        by = y1 + (v2y / l2) * r
        ctx.line_to(ax, ay)
        ctx.curve_to(x1, y1, x1, y1, bx, by)
    ctx.line_to(pts[-1][0], pts[-1][1])
    ctx.set_source_rgb(*color)
    ctx.set_line_width(lw)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    ctx.set_line_join(cairo.LINE_JOIN_ROUND)
    ctx.stroke()

    # Petits connecteurs ronds aux deux extrémités
    for ex, ey in (pts[0], pts[-1]):
        ctx.new_path()
        ctx.arc(ex, ey, 2.7, 0, 2 * math.pi)
        ctx.set_source_rgb(*color)
        ctx.fill()
    ctx.restore()


def escape_pango_amp(markup: str) -> str:
    return markup.replace(" & ", " &amp; ")


def make_layout(ctx, width, markup, font="Sans 9.2", align=Pango.Alignment.LEFT, spacing=2.8):
    layout = PangoCairo.create_layout(ctx)
    PangoCairo.context_set_resolution(layout.get_context(), 72.0)
    layout.set_font_description(Pango.FontDescription(font))
    layout.set_width(int(width * Pango.SCALE))
    layout.set_wrap(Pango.WrapMode.WORD_CHAR)
    layout.set_alignment(align)
    layout.set_spacing(int(spacing * Pango.SCALE))
    layout.set_markup(escape_pango_amp(markup))
    return layout


def draw_markup(ctx, x, y, width, markup, font="Sans 9.2", color=C_TEXT, align=Pango.Alignment.LEFT, spacing=2.8):
    layout = make_layout(ctx, width, markup, font=font, align=align, spacing=spacing)
    ctx.save()
    ctx.new_path()
    ctx.set_source_rgb(*color)
    ctx.move_to(x, y)
    PangoCairo.show_layout(ctx, layout)
    ctx.restore()
    _, logical = layout.get_pixel_extents()
    return logical.height


def measure_markup(ctx, width, markup, font="Sans 9.2", spacing=2.8):
    layout = make_layout(ctx, width, markup, font=font, spacing=spacing)
    _, logical = layout.get_pixel_extents()
    return logical.height


def draw_section_title(ctx, x, y, num_badge, title):
    ctx.save()
    draw_card(ctx, x, y + 1, 22, 20, fill=C_ACCENT, stroke=None, radius=5.5)
    draw_markup(ctx, x, y + 5, 22, f"<b>{num_badge}</b>", font="Sans 9.5", color=C_WHITE, align=Pango.Alignment.CENTER)
    draw_markup(ctx, x + 30, y + 2, CONTENT_W - 30, f"<b>{title}</b>", font="Sans 12.8", color=C_INK)
    ctx.new_path()
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(0.85)
    ctx.move_to(x + 30, y + 23)
    ctx.line_to(x + CONTENT_W, y + 23)
    ctx.stroke()
    ctx.restore()
    return y + 31


def draw_footer(ctx, page_num, total_pages=4):
    y = PAGE_H - 28
    ctx.save()
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(0.75)
    ctx.move_to(MARGIN, y - 7)
    ctx.line_to(PAGE_W - MARGIN, y - 7)
    ctx.stroke()
    ctx.restore()
    draw_markup(
        ctx,
        MARGIN,
        y,
        CONTENT_W * 0.74,
        "Magic Sand v2.2 — Guide pratique pour la salle de classe (macOS / Linux / Windows)",
        font="Sans 7.8",
        color=C_MUTED,
    )
    draw_markup(
        ctx,
        MARGIN + CONTENT_W * 0.74,
        y,
        CONTENT_W * 0.26,
        f"<b>Page {page_num} / {total_pages}</b>",
        font="Sans 7.8",
        color=C_INK,
        align=Pango.Alignment.RIGHT,
    )


def draw_wiring_diagram(ctx, x, y, w, h):
    """
    Schéma technique vectoriel sans aucun croisement ni chevauchement :
    - Zone gauche : Potence, Kinect 360, Projecteur, cote 80–120 cm, Bac à sable
    - Couloir central : 3 liaisons orthogonales distinctes (12 V en haut, HDMI au milieu, USB en bas)
    - Zone droite : Bloc Alimentation 12 V + Ordinateur (Tableau de bord)
    """
    draw_card(ctx, x, y, w, h, fill=C_WHITE, stroke=C_BORDER, radius=10, lw=0.95)
    # Bandeau discret de titre interne
    draw_card(ctx, x + 0.5, y + 0.5, w - 1, 22, fill=C_SURFACE, stroke=None, radius=9.5)
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(0.7)
    ctx.move_to(x, y + 22.5)
    ctx.line_to(x + w, y + 22.5)
    ctx.stroke()
    draw_markup(
        ctx,
        x + 12,
        y + 6,
        w - 24,
        "<b>Schéma de branchement complet — vue d'ensemble</b>",
        font="Sans 8.8",
        color=C_INK,
        align=Pango.Alignment.CENTER,
    )

    # Coordonnées relatives lisibles à partir de (x, y)
    # --- 1. Cône de projection (derrière le matériel) ---
    proj_cx = x + 193
    proj_bot = y + 79
    sand_x = x + 56
    sand_w = 176
    sand_top = y + h - 60

    ctx.save()
    ctx.move_to(proj_cx - 8, proj_bot)
    ctx.line_to(proj_cx + 8, proj_bot)
    ctx.line_to(sand_x + sand_w - 6, sand_top + 10)
    ctx.line_to(sand_x + 6, sand_top + 10)
    ctx.close_path()
    pat = cairo.LinearGradient(proj_cx, proj_bot, sand_x + sand_w * 0.5, sand_top + 10)
    pat.add_color_stop_rgba(0, *C_ACCENT, 0.20)
    pat.add_color_stop_rgba(1, *C_ACCENT, 0.04)
    ctx.set_source(pat)
    ctx.fill()
    ctx.restore()

    # --- 2. Potence / Rail de support ---
    rail_y = y + 54
    ctx.save()
    ctx.set_source_rgb(0.58, 0.64, 0.72)
    ctx.set_line_width(3.0)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    ctx.move_to(x + 56, rail_y)
    ctx.line_to(x + 234, rail_y)
    ctx.stroke()
    # Petits étriers de fixation
    ctx.set_line_width(1.8)
    for bx in (x + 102, x + 193):
        ctx.move_to(bx, rail_y)
        ctx.line_to(bx, rail_y + 6)
    ctx.stroke()
    ctx.restore()

    # --- 3. Boîtier Kinect Xbox 360 (à gauche sur le rail) ---
    kx, ky, kw, kh = x + 64, y + 58, 76, 22
    draw_card(ctx, kx, ky, kw, kh, fill=C_INK, stroke=C_SLATE, radius=5, lw=1.0)
    for ox in (kx + 16, kx + 35, kx + 53):
        ctx.new_path()
        ctx.set_source_rgb(0.39, 0.47, 0.57)
        ctx.arc(ox, ky + 11, 3.6, 0, 2 * math.pi)
        ctx.fill()
    # Voyant LED vert Kinect
    ctx.new_path()
    ctx.set_source_rgb(*C_OK)
    ctx.arc(kx + 66, ky + 11, 2.6, 0, 2 * math.pi)
    ctx.fill()
    draw_markup(ctx, kx - 8, ky + 25, kw + 16, "<b>Kinect 360 (1414)</b>", font="Sans 7.8", color=C_INK, align=Pango.Alignment.CENTER)

    # --- 4. Boîtier Vidéoprojecteur (à droite sur le rail) ---
    px_box, py_box, pw_box, ph_box = x + 160, y + 56, 66, 24
    draw_card(ctx, px_box, py_box, pw_box, ph_box, fill=C_WHITE, stroke=C_INK, radius=5, lw=1.15)
    # Objectif orienté vers le bac
    ctx.new_path()
    ctx.set_source_rgb(*C_ACCENT)
    ctx.arc(px_box + 33, py_box + ph_box - 2, 5.2, 0, math.pi)
    ctx.fill()
    # Grilles de ventilation discrètes
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(1.0)
    for gx in (px_box + 10, px_box + 14, px_box + 18):
        ctx.move_to(gx, py_box + 7)
        ctx.line_to(gx, py_box + 17)
    ctx.stroke()
    draw_markup(ctx, px_box - 6, py_box + 27, pw_box + 12, "<b>Projecteur</b>", font="Sans 7.8", color=C_INK, align=Pango.Alignment.CENTER)

    # --- 5. Cote de hauteur 80 à 120 cm (ligne interrompue proprement par une étiquette blanche) ---
    dim_x = x + 30
    dim_top = y + 58
    dim_bot = sand_top + 10
    dim_mid = (dim_top + dim_bot) * 0.5
    ctx.save()
    ctx.set_source_rgb(*C_MUTED)
    ctx.set_line_width(0.9)
    # Ticks haut et bas
    ctx.move_to(dim_x - 4, dim_top)
    ctx.line_to(dim_x + 4, dim_top)
    ctx.move_to(dim_x - 4, dim_bot)
    ctx.line_to(dim_x + 4, dim_bot)
    ctx.stroke()
    # Segment pointillé supérieur & inférieur (interrompu autour du texte)
    ctx.set_dash([3, 3])
    ctx.move_to(dim_x, dim_top)
    ctx.line_to(dim_x, dim_mid - 16)
    ctx.move_to(dim_x, dim_mid + 16)
    ctx.line_to(dim_x, dim_bot)
    ctx.stroke()
    ctx.set_dash([])
    draw_markup(ctx, x + 5, dim_mid - 12, 50, "<b>80 à\n120 cm</b>", font="Sans 7.5", color=C_MUTED, align=Pango.Alignment.CENTER, spacing=1.5)
    ctx.restore()

    # --- 6. Bac à sable (vue en coupe épurée) ---
    sand_h = 44
    # Relief de sable stylisé au-dessus du bord
    ctx.save()
    ctx.move_to(sand_x + 6, sand_top + 15)
    ctx.curve_to(sand_x + 42, sand_top - 1, sand_x + 78, sand_top + 18, sand_x + 114, sand_top + 4)
    ctx.curve_to(sand_x + 140, sand_top - 6, sand_x + 158, sand_top + 14, sand_x + sand_w - 6, sand_top + 12)
    ctx.line_to(sand_x + sand_w - 6, sand_top + 24)
    ctx.line_to(sand_x + 6, sand_top + 24)
    ctx.close_path()
    ctx.set_source_rgb(*C_SAND)
    ctx.fill_preserve()
    ctx.set_source_rgb(*C_SAND_LINE)
    ctx.set_line_width(1.1)
    ctx.stroke()
    ctx.restore()

    # Caisson bois sobre (slate/bois doux harmonisé)
    draw_card(ctx, sand_x, sand_top + 12, sand_w, sand_h - 12, fill=C_SLATE, stroke=C_INK, radius=5, lw=1.0)
    draw_markup(
        ctx,
        sand_x + 6,
        sand_top + 21,
        sand_w - 12,
        "<b>Bac à sable</b>  <span foreground='#CBD5E1'>(sable clair et fin)</span>",
        font="Sans 7.9",
        color=C_WHITE,
        align=Pango.Alignment.CENTER,
    )

    # --- 7. Zone droite : Bloc Alimentation 12 V (haut) + Ordinateur (bas) ---
    rx = x + w - 168
    rw = 154

    # Bloc 1 : Alimentation 12 V
    p1_y, p1_h = y + 36, 48
    draw_card(ctx, rx, p1_y, rw, p1_h, fill=C_WARN_SOFT, stroke=C_BORDER, radius=7, lw=0.9, left_bar=C_WARN)
    draw_markup(
        ctx,
        rx + 10,
        p1_y + 7,
        rw - 16,
        "<b>1. Prise électrique 12 V</b>\n<span foreground='#78350F'>Obligatoire : le voyant vert de la Kinect doit s'allumer.</span>",
        font="Sans 7.4",
        color=C_WARN,
        spacing=2.0,
    )

    # Bloc 2 : Ordinateur de l'enseignant
    p2_y, p2_h = y + 102, 114
    draw_card(ctx, rx, p2_y, rw, p2_h, fill=C_INK, stroke=C_SLATE, radius=8, lw=1.0)
    draw_card(ctx, rx + 9, p2_y + 8, rw - 18, 58, fill=(0.09, 0.13, 0.21), stroke=C_ACCENT, radius=5, lw=0.85)
    draw_markup(
        ctx,
        rx + 12,
        p2_y + 15,
        rw - 24,
        "<b>Ordinateur enseignant</b>\n<span foreground='#7DD3FC'>Tableau de bord Magic Sand</span>\n<span foreground='#86EFAC'>● Kinect  ● Proj.  ● Calibré</span>",
        font="Sans 7.4",
        color=C_WHITE,
        align=Pango.Alignment.CENTER,
        spacing=2.6,
    )
    draw_markup(
        ctx,
        rx + 8,
        p2_y + 73,
        rw - 16,
        "<b>macOS • Linux • Windows</b>\n<span foreground='#94A3B8'>Adaptateur USB-C → USB-A direct conseillé (éviter les hubs)</span>",
        font="Sans 7.1",
        color=C_WHITE,
        align=Pango.Alignment.CENTER,
        spacing=2.0,
    )

    # --- 8. Les 3 liaisons orthogonales (ZERO croisement, ZERO chevauchement) ---
    # Câble 1 : Alimentation 12 V (Kinect HAUT -> passe AU-DESSUS du projecteur -> Prise 12 V)
    c1_y = y + 36
    draw_ortho_cable(
        ctx,
        [(kx + 22, ky), (kx + 22, c1_y), (rx - 18, c1_y), (rx - 18, p1_y + 24), (rx, p1_y + 24)],
        C_WARN,
        lw=1.8,
        radius=7.0,
    )
    draw_card(ctx, x + 148, c1_y - 9, 98, 17, fill=C_WARN_SOFT, stroke=C_WARN, radius=4.5, lw=0.8)
    draw_markup(ctx, x + 150, c1_y - 5, 94, "<b>1. Alimentation 12 V</b>", font="Sans 7.2", color=C_WARN, align=Pango.Alignment.CENTER)

    # Câble 2 : HDMI (Projecteur DROITE -> couloir externe -> Ordinateur port haut)
    hdmi_y = p2_y + 32
    draw_ortho_cable(
        ctx,
        [(px_box + pw_box, py_box + 12), (x + 266, py_box + 12), (x + 266, hdmi_y), (rx, hdmi_y)],
        C_SLATE,
        lw=1.8,
        radius=7.0,
    )
    draw_card(ctx, x + 272, hdmi_y - 9, 60, 17, fill=C_SURFACE, stroke=C_SLATE, radius=4.5, lw=0.8)
    draw_markup(ctx, x + 273, hdmi_y - 5, 58, "<b>2. HDMI</b>", font="Sans 7.2", color=C_INK, align=Pango.Alignment.CENTER)

    # Câble 3 : USB (Kinect BAS-DROITE -> couloir entre Kinect & Proj. -> couloir interne -> Ordinateur port bas)
    usb_y = p2_y + 82
    draw_ortho_cable(
        ctx,
        [
            (kx + kw, ky + 15),
            (x + 149, ky + 15),
            (x + 149, y + 110),
            (x + 250, y + 110),
            (x + 250, usb_y),
            (rx, usb_y),
        ],
        C_ACCENT,
        lw=1.8,
        radius=7.0,
    )
    draw_card(ctx, x + 272, usb_y - 9, 60, 17, fill=C_ACCENT_SOFT, stroke=C_ACCENT, radius=4.5, lw=0.8)
    draw_markup(ctx, x + 273, usb_y - 5, 58, "<b>3. USB</b>", font="Sans 7.2", color=C_ACCENT_DARK, align=Pango.Alignment.CENTER)


def page_1(ctx):
    # Bandeau titre éditorial sobre avec logo intégré
    draw_card(ctx, MARGIN, 28, CONTENT_W, 82, fill=C_INK, stroke=None, radius=12)
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    logo_path = os.path.join(root, "assets", "branding", "logo-256.png")
    text_x = MARGIN + 20
    if os.path.exists(logo_path):
        logo_surf = cairo.ImageSurface.create_from_png(logo_path)
        lw = logo_surf.get_width()
        lh = logo_surf.get_height()
        target = 58.0
        ctx.save()
        ctx.translate(MARGIN + 15, 40)
        ctx.scale(target / lw, target / lh)
        ctx.set_source_surface(logo_surf, 0, 0)
        ctx.paint()
        ctx.restore()
        text_x = MARGIN + 86

    # Courbes topographiques monochromes très fines à droite du bandeau
    ctx.save()
    rounded_rect(ctx, MARGIN + CONTENT_W - 140, 28, 140, 82, 12)
    ctx.clip()
    for i in range(4):
        ctx.new_path()
        ctx.set_source_rgba(*C_ACCENT, 0.24 - i * 0.04)
        ctx.set_line_width(1.2)
        ctx.arc(MARGIN + CONTENT_W - 12, 114, 34 + i * 18, math.pi, 2 * math.pi)
        ctx.stroke()
    ctx.restore()

    # Badge version discret
    draw_card(ctx, MARGIN + CONTENT_W - 56, 38, 42, 17, fill=(0.11, 0.22, 0.34), stroke=C_ACCENT, radius=8.5, lw=0.7)
    draw_markup(ctx, MARGIN + CONTENT_W - 56, 41.5, 42, "<b>v2.2</b>", font="Sans 7.6", color=(0.49, 0.83, 0.99), align=Pango.Alignment.CENTER)

    draw_markup(
        ctx,
        text_x,
        42,
        CONTENT_W - (text_x - MARGIN) - 66,
        "<b>Magic Sand — Guide Enseignant</b>",
        font="Sans 18",
        color=C_WHITE,
    )
    draw_markup(
        ctx,
        text_x,
        69,
        CONTENT_W - (text_x - MARGIN) - 20,
        "Installer, calibrer et animer le bac à sable topographique en réalité augmentée en classe",
        font="Sans 9.2",
        color=(0.76, 0.84, 0.92),
    )

    y = 124
    y = draw_section_title(ctx, MARGIN, y, "01", "Le matériel et les branchements")

    # Schéma vectoriel redessiné sans aucun croisement
    draw_wiring_diagram(ctx, MARGIN, y, CONTENT_W, 232)
    y += 244

    # 3 règles d'or (style uniforme : surface claire + fine barre gauche)
    col_w = (CONTENT_W - 16) / 3.0
    tips = [
        (
            "Prise 12 V indispensable",
            "La Kinect Xbox 360 ne fonctionne pas sur USB seul. Vérifiez que son <b>voyant vert</b> s'allume.",
            C_WARN,
        ),
        (
            "Lumière de la classe",
            "Néons et LED ne gênent pas. Évitez juste le <b>soleil direct</b> sur le sable (éblouit l'infrarouge).",
            C_ACCENT,
        ),
        (
            "Adaptateur USB direct",
            "Utilisez un <b>adaptateur USB-C → USB-A direct</b> plutôt qu'un gros hub multiprise.",
            C_SLATE,
        ),
    ]
    for idx, (title, body, bar_col) in enumerate(tips):
        cx = MARGIN + idx * (col_w + 8)
        draw_card(ctx, cx, y, col_w, 78, fill=C_SURFACE, stroke=C_BORDER, radius=8, lw=0.85, left_bar=bar_col)
        draw_markup(ctx, cx + 11, y + 8, col_w - 18, f"<b>{title}</b>", font="Sans 8.6", color=C_INK)
        draw_markup(ctx, cx + 11, y + 24, col_w - 18, body, font="Sans 7.9", color=C_TEXT, spacing=2.2)
    y += 92

    # Section 2 : Installation & réglage projecteur
    y = draw_section_title(ctx, MARGIN, y, "02", "Installation rapide & réglage du vidéoprojecteur")

    install_text = (
        "<b>A. Installer Magic Sand en 1 commande (macOS &amp; Linux, sans passage par les Réglages) :</b>\n"
        "  <b>1.</b> Ouvrez le <b>Terminal</b>, collez cette commande puis appuyez sur Entrée :\n"
        "      <tt>curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash</tt>\n"
        "  <b>2.</b> L'application apparaît aussitôt dans vos <b>Applications</b> (Windows : téléchargez l'exécutable dans GitHub Releases).\n\n"
        "<b>B. Régler le vidéoprojecteur en « Écran étendu » (indispensable) :</b>\n"
        "  Dans <b>Réglages Système → Moniteurs</b> (ou Affichage), sélectionnez le vidéoprojecteur et choisissez "
        "<b>« Écran étendu »</b> (et <i>non</i> « Recopie vidéo »). Vos réglages restent ainsi sur votre écran "
        "pendant que seule la carte topographique est projetée sur le bac à sable."
    )
    ih = measure_markup(ctx, CONTENT_W - 28, install_text, font="Sans 8.4", spacing=2.5)
    draw_card(ctx, MARGIN, y, CONTENT_W, ih + 22, fill=C_SURFACE, stroke=C_BORDER, radius=8, left_bar=C_ACCENT)
    draw_markup(ctx, MARGIN + 15, y + 11, CONTENT_W - 28, install_text, font="Sans 8.4", color=C_TEXT, spacing=2.5)

    draw_footer(ctx, 1)


def page_2(ctx):
    y = 34
    y = draw_section_title(ctx, MARGIN, y, "03", "Démarrer Magic Sand (2 clics chaque matin)")

    intro = (
        "Lancez <b>Magic Sand</b> : la fenêtre native du <b>Tableau de bord Enseignant</b> s'ouvre directement. "
        "En haut, <b>3 voyants d'état</b> confirment immédiatement que la station est prête :"
    )
    y += draw_markup(ctx, MARGIN, y, CONTENT_W, intro, font="Sans 9.1", color=C_TEXT) + 12

    pill_w = (CONTENT_W - 16) / 3.0
    pills = [
        (
            "Kinect 1414 • 30 FPS",
            "<b>Vert</b> : la caméra fonctionne.\n<b>Rouge / Orange</b> : vérifiez la prise secteur 12 V et le câble USB.",
        ),
        (
            "Projecteur connecté",
            "Cliquez sur <b>« Ouvrir le Projecteur »</b> : la 2ᵉ fenêtre s'ouvre automatiquement en plein écran sur le vidéoprojecteur.",
        ),
        (
            "Bac calibré",
            "<b>Vert</b> : la calibration précédente a été rechargée automatiquement. Vous pouvez démarrer la séance.",
        ),
    ]
    for i, (label, desc) in enumerate(pills):
        px = MARGIN + i * (pill_w + 8)
        draw_card(ctx, px, y, pill_w, 102, fill=C_SURFACE, stroke=C_BORDER, radius=8)
        draw_card(ctx, px + 9, y + 9, pill_w - 18, 24, fill=C_INK, stroke=None, radius=12)
        ctx.new_path()
        ctx.set_source_rgb(*C_OK)
        ctx.arc(px + 22, y + 21, 4.4, 0, 2 * math.pi)
        ctx.fill()
        draw_markup(ctx, px + 32, y + 15.5, pill_w - 44, f"<b>{label}</b>", font="Sans 7.9", color=C_WHITE)
        draw_markup(ctx, px + 10, y + 41, pill_w - 20, desc, font="Sans 8.1", color=C_TEXT, spacing=2.3)
    y += 118

    # Section 4 : Assistant de calibration en 4 étapes
    y = draw_section_title(ctx, MARGIN, y, "04", "Calibrer le bac à sable (Assistant guidé en 4 étapes)")
    sub = (
        "À effectuer lors de la <b>première installation</b> (ou si la Kinect / le projecteur a bougé). "
        "Cliquez sur <b>« Assistant de calibration »</b> en haut du tableau de bord et suivez les 4 étapes :"
    )
    y += draw_markup(ctx, MARGIN, y, CONTENT_W, sub, font="Sans 9.1", color=C_TEXT) + 12

    steps = [
        (
            "Étape 1",
            "Vérifier le projecteur (écran blanc)",
            "Le logiciel projette une lumière blanche unie et affiche la caméra couleur. "
            "Vérifiez que la fenêtre Projecteur est bien en <b>plein écran (touche F)</b> sur le vidéoprojecteur et couvre tout le sable.",
        ),
        (
            "Étape 2",
            "Délimiter l'intérieur du bac à sable (ROI)",
            "Sur votre écran, <b>cliquez-glissez un rectangle</b> autour du sable uniquement "
            "(sans inclure les rebords en bois). Cliquez ensuite sur <b>Suivant</b>.",
        ),
        (
            "Étape 3",
            "Mesurer le sol plat (plan de base)",
            "Lissez grossièrement le sable, <b>retirez vos mains</b> au-dessus du bac, puis cliquez sur <b>« Mesurer le sol plat »</b>. "
            "Magic Sand compense l'inclinaison de la Kinect et calibre automatiquement le plafond anti-mains.",
        ),
        (
            "Étape 4",
            "Aligner exactement les couleurs sur le sable",
            "Deux méthodes simples au choix :\n"
            "  • <b>Calibration automatique (4 cibles — 3 s)</b> : le projecteur affiche 4 ronds blancs repérés tout seuls par la caméra.\n"
            "  • <b>Ou Mire 4 coins (manuel)</b> : en salle très lumineuse, glissez les <b>4 poignées jaunes</b> sur les 4 coins du bac (utilisez <b>Miroir H / V</b> si l'image est inversée).\n"
            "Cliquez enfin sur <b>« Terminer et projeter »</b>.",
        ),
    ]

    for idx, (num, title, body) in enumerate(steps):
        h_body = measure_markup(ctx, CONTENT_W - 92, body, font="Sans 8.4", spacing=2.5)
        card_h = max(64, h_body + 32)
        bg = C_ACCENT_SOFT if idx == 3 else C_SURFACE
        draw_card(ctx, MARGIN, y, CONTENT_W, card_h, fill=bg, stroke=C_BORDER, radius=8, lw=0.85, left_bar=C_ACCENT)
        draw_card(ctx, MARGIN + 12, y + 10, 56, 22, fill=C_INK, stroke=None, radius=5.5)
        draw_markup(ctx, MARGIN + 12, y + 15, 56, f"<b>{num}</b>", font="Sans 8.1", color=C_WHITE, align=Pango.Alignment.CENTER)
        draw_markup(ctx, MARGIN + 78, y + 10, CONTENT_W - 90, f"<b>{title}</b>", font="Sans 9.6", color=C_INK)
        draw_markup(ctx, MARGIN + 78, y + 27, CONTENT_W - 90, body, font="Sans 8.4", color=C_TEXT, spacing=2.5)
        y += card_h + 10

    # Encadré Sauvegarde automatique
    draw_card(ctx, MARGIN, y + 4, CONTENT_W, 56, fill=C_INK, stroke=None, radius=9)
    draw_markup(
        ctx,
        MARGIN + 16,
        y + 14,
        CONTENT_W - 32,
        "<b>Sauvegarde atomique automatique :</b> votre calibration, votre inclinaison moteur Kinect et vos préférences "
        "sont enregistrées à chaque réglage. Le lendemain matin, aucune recalibration n'est nécessaire.",
        font="Sans 8.6",
        color=C_WHITE,
        spacing=2.6,
    )

    draw_footer(ctx, 2)


def page_3(ctx):
    y = 34
    y = draw_section_title(ctx, MARGIN, y, "05", "Animer une séance en classe : les commandes essentielles")

    # 4 commandes quotidiennes (grille 2x2 uniforme)
    cw = (CONTENT_W - 12) / 2.0
    controls = [
        (
            "Pause / Écran noir (touche Espace)",
            "Coupe instantanément la projection pendant une consigne orale. Appuyez de nouveau sur <b>Espace</b> ou <b>Lancer</b> pour reprendre.",
        ),
        (
            "Curseur « Niveau de l'eau »",
            "Si les élèves ont creusé profond ou monté de grands sommets, faites glisser ce curseur pour ajuster la mer <b>sans recalibrer</b>.",
        ),
        (
            "Courbes de niveau & Coupe 2D (A → B)",
            "Activez les courbes (5 à 80 mm) et le bouton <b>Coupe 2D</b> pour afficher le profil d'altitude en direct (mm ou m) et projeter la ligne <b>A → B</b> sur le sable.",
        ),
        (
            "4 onglets compacts & Moteur Kinect",
            "Basculez entre <b>Paysage</b>, <b>Jeux</b>, <b>ArUco</b> et <b>Avancé</b> (inclinaison moteur Kinect -27° à +27°). <b>Quitter</b> (⌘Q) ferme proprement.",
        ),
    ]
    for idx, (title, body) in enumerate(controls):
        rx = MARGIN + (idx % 2) * (cw + 12)
        ry = y + (idx // 2) * 74
        draw_card(ctx, rx, ry, cw, 66, fill=C_SURFACE, stroke=C_BORDER, radius=8, left_bar=C_ACCENT)
        draw_markup(ctx, rx + 13, ry + 8, cw - 20, f"<b>{title}</b>", font="Sans 8.8", color=C_INK)
        draw_markup(ctx, rx + 13, ry + 23, cw - 20, body, font="Sans 7.9", color=C_TEXT, spacing=2.1)
    y += 156

    # Bandeau des 5 thèmes visuels
    draw_card(ctx, MARGIN, y, CONTENT_W, 70, fill=C_SURFACE, stroke=C_BORDER, radius=8)
    draw_markup(ctx, MARGIN + 12, y + 8, CONTENT_W - 24, "<b>5 thèmes visuels changeables en 1 clic (onglet Paysage) :</b>", font="Sans 8.9", color=C_INK)
    themes = [
        ("Topographie", [(0.04, 0.18, 0.45), (0.16, 0.65, 0.85), (0.12, 0.55, 0.25), (0.65, 0.35, 0.12), (0.95, 0.96, 0.98)]),
        ("Sable naturel", [(0.05, 0.35, 0.65), (0.35, 0.72, 0.88), (0.88, 0.80, 0.55), (0.76, 0.64, 0.42), (0.95, 0.92, 0.84)]),
        ("Volcan & Lave", [(0.12, 0.03, 0.04), (0.85, 0.22, 0.05), (1.00, 0.68, 0.10), (0.28, 0.24, 0.24), (0.78, 0.74, 0.72)]),
        ("Banquise", [(0.02, 0.10, 0.30), (0.08, 0.35, 0.65), (0.25, 0.68, 0.85), (0.78, 0.93, 0.98), (0.98, 0.99, 1.00)]),
        ("Monde Vivant", [(0.06, 0.25, 0.52), (0.89, 0.81, 0.59), (0.42, 0.64, 0.29), (0.22, 0.45, 0.20), (0.92, 0.94, 0.97)]),
    ]
    tw = (CONTENT_W - 24 - 4 * 8) / 5.0
    for i, (tname, cols) in enumerate(themes):
        tx = MARGIN + 12 + i * (tw + 8)
        ty = y + 27
        draw_markup(ctx, tx, ty, tw, f"<b>{tname}</b>", font="Sans 7.8", color=C_TEXT, align=Pango.Alignment.CENTER)
        pat = cairo.LinearGradient(tx, 0, tx + tw, 0)
        for ci, c in enumerate(cols):
            pat.add_color_stop_rgb(ci / (len(cols) - 1), *c)
        rounded_rect(ctx, tx, ty + 15, tw, 13, 6.5)
        ctx.set_source(pat)
        ctx.fill_preserve()
        ctx.set_source_rgb(*C_BORDER)
        ctx.set_line_width(0.75)
        ctx.stroke()
    y += 84

    # Section 6 : Jeux éducatifs, Pluie/Rivières, Monde Vivant & Pions ArUco
    y = draw_section_title(ctx, MARGIN, y, "06", "Jeux éducatifs, Monde Vivant, Pluie & Pions ArUco")

    games = [
        (
            "Jeu 1 — Les Animaux et leurs Mamans  (touche M)",
            "Une <b>Maman Poisson</b> (eau) et une <b>Maman Lapin</b> (terre) apparaissent. Les élèves creusent des rivières et bâtissent des ponts de sable pour réunir les petits (ils deviennent <b>arc-en-ciel</b>). <i>Idéal maternelle / cycle 2 :</i> coopération et vocabulaire du relief.",
            C_SURFACE,
            C_ACCENT,
        ),
        (
            "Jeu 2 — Les Animaux du bac : 2 Joueurs  (touches 1 à 4)",
            "Bac partagé en 2 camps (2 ou 5 min, 4 niveaux). Marquez des points avec les <b>poissons</b> et <b>lapins</b> de votre côté tout en surveillant les <b>2 requins</b> (blanc = rassasié, noir = affamé, rouge = chasse). <i>Idée classe :</i> proies/prédateurs et habitats.",
            C_SURFACE,
            C_ACCENT,
        ),
        (
            "Jeu 3 — Façonne une Île  (9 îles, rotation auto ±45° / 360° & 90°)",
            "Sculptez l'une des 9 îles selon son <b>contour lumineux</b> (<b>vert</b> = parfait, <b>rouge</b> = creuser, <b>jaune</b> = ajouter). Score en % et taille/rotation adaptatives. <i>Idée classe :</i> géographie et repérage spatial cycle 3 / collège.",
            C_SURFACE,
            C_ACCENT,
        ),
        (
            "Monde Vivant + Addon Pluie & Rivières",
            "Écosystème vivant complet : <b>Hameaux, Bourgs et Grandes Villes</b> évolutifs, routes optimisées avec <b>embranchements en T</b> et <b>cols de montagne en lacets</b>, <b>petit train de vallée</b>, <b>ferries</b>, troupeaux, nuages mobiles et nuage sous la main. En crue, les villages affichent <b>INONDÉ</b> et des <b>secours</b> partent les rejoindre (ou s'arrêtent si la route est coupée).",
            C_ACCENT_SOFT,
            C_ACCENT_DARK,
        ),
        (
            "Pions tangibles ArUco  (planche A4 : Pions_ArUco_Magic_Sand.pdf)",
            "Posez des cubes (~5 cm) dans le bac : <b>0–5</b> Village, <b>6–7</b> Port/Phare (orientable), <b>8–9</b> Source d'eau, <b>10</b> Nuage pluvieux, <b>11</b> Girouette (oriente le vent). <i>Sans cubes :</i> glissez-déposez directement depuis la palette, déplacez à la souris et tournez la poignée 360° !",
            C_ACCENT_SOFT,
            C_INK,
        ),
    ]

    for title, body, bg, bar_col in games:
        hb = measure_markup(ctx, CONTENT_W - 26, body, font="Sans 7.8", spacing=1.9)
        ch = hb + 26
        draw_card(ctx, MARGIN, y, CONTENT_W, ch, fill=bg, stroke=C_BORDER, radius=7.5, lw=0.85, left_bar=bar_col)
        draw_markup(ctx, MARGIN + 13, y + 6, CONTENT_W - 24, f"<b>{title}</b>", font="Sans 8.6", color=C_INK)
        draw_markup(ctx, MARGIN + 13, y + 19.5, CONTENT_W - 24, body, font="Sans 7.8", color=C_TEXT, spacing=1.9)
        y += ch + 6.5

    draw_footer(ctx, 3)


def page_4(ctx):
    y = 34
    y = draw_section_title(ctx, MARGIN, y, "07", "Dépannage express (en 10 secondes)")

    rows = [
        (
            "Voyant Kinect rouge ou orange\n(« Kinect non détectée »)",
            "1. Vérifiez que la <b>prise secteur 12 V</b> de la Kinect est bien branchée (son voyant vert doit être allumé).\n"
            "2. Débranchez puis rebranchez le câble USB (de préférence via un adaptateur USB-C → USB-A direct).",
        ),
        (
            "L'image s'affiche en double\nsur l'écran et le projecteur",
            "Ouvrez <b>Réglages Système → Moniteurs</b> (ou Affichage) et passez le projecteur en mode <b>« Écran étendu »</b> (pas en Recopie vidéo).",
        ),
        (
            "Les couleurs sont inversées\n(gauche/droite ou haut/bas)",
            "Ouvrez l'onglet <b>Avancé</b> (ou l'étape 4 de l'Assistant) et cochez <b>Miroir horizontal</b> et/ou <b>Miroir vertical</b>.",
        ),
        (
            "Tout le sable apparaît tout bleu\nou tout blanc",
            "Les élèves ont déplacé beaucoup de sable : ajustez le curseur <b>« Niveau de l'eau »</b> ou cliquez sur <b>« Calibrer le sol plat »</b> après avoir lissé le bac.",
        ),
        (
            "Trous noirs ou scintillement\nsur une partie du bac",
            "Évitez la <b>lumière directe du soleil</b> sur le sable (fermez le rideau si besoin) et vérifiez que la Kinect est à au moins <b>65 cm</b> au-dessus du sable.",
        ),
        (
            "La caméra Kinect vise trop haut\nou pas bien centrée sur le bac",
            "Ouvrez l'onglet <b>Avancé → Moteur caméra Kinect</b> pour ajuster l'inclinaison motorisée (<b>-27° à +27°</b>) directement depuis le tableau de bord.",
        ),
        (
            "La main d'un élève fait apparaître\nune montagne blanche",
            "Dans l'onglet <b>Avancé</b>, ajustez le <b>Plafond de détection</b> (ou refaites l'étape 3 « Sol plat »). Activez <i>Nuage sous la main</i> pour faire pleuvoir !",
        ),
        (
            "macOS bloque l'application\n(installée via .dmg)",
            "Utilisez la commande Terminal d'installation (page 1) pour éviter ce blocage, ou ouvrez <i>Réglages Système → Confidentialité et sécurité → Ouvrir quand même</i>.",
        ),
    ]

    col1_w = CONTENT_W * 0.35
    col2_w = CONTENT_W * 0.65
    draw_card(ctx, MARGIN, y, CONTENT_W, 23, fill=C_INK, stroke=None, radius=6)
    draw_markup(ctx, MARGIN + 10, y + 6, col1_w - 14, "<b>Situation constatée</b>", font="Sans 8.4", color=C_WHITE)
    draw_markup(ctx, MARGIN + col1_w + 10, y + 6, col2_w - 14, "<b>Solution immédiate</b>", font="Sans 8.4", color=C_WHITE)
    y += 25

    for idx, (prob, sol) in enumerate(rows):
        h1 = measure_markup(ctx, col1_w - 16, f"<b>{prob}</b>", font="Sans 8.0", spacing=2.1)
        h2 = measure_markup(ctx, col2_w - 16, sol, font="Sans 8.0", spacing=2.1)
        rh = max(h1, h2) + 13
        bg = C_SURFACE if idx % 2 == 0 else C_WHITE
        draw_card(ctx, MARGIN, y, CONTENT_W, rh, fill=bg, stroke=C_BORDER, radius=4, lw=0.65)
        ctx.set_source_rgb(*C_BORDER)
        ctx.set_line_width(0.65)
        ctx.move_to(MARGIN + col1_w, y)
        ctx.line_to(MARGIN + col1_w, y + rh)
        ctx.stroke()

        draw_markup(ctx, MARGIN + 8, y + 6.5, col1_w - 16, f"<b>{prob}</b>", font="Sans 8.0", color=C_INK, spacing=2.1)
        draw_markup(ctx, MARGIN + col1_w + 8, y + 6.5, col2_w - 16, sol, font="Sans 8.0", color=C_TEXT, spacing=2.1)
        y += rh + 2

    y += 14

    # Mémo raccourcis clavier
    y = draw_section_title(ctx, MARGIN, y, "08", "Mémo des raccourcis clavier")
    shortcuts = [
        ("Espace", "Lancer / Pause (écran noir)"),
        ("F", "Plein écran (fenêtre Projecteur)"),
        ("M", "Jeu : Animaux & Mamans"),
        ("1  2  3  4", "Jeu 2 Joueurs (niveaux 1 à 4)"),
        ("Suppr", "Retirer le pion ArUco sélectionné"),
        ("← / →", "Pivoter Port / Girouette (±15°)"),
    ]
    sc_w = (CONTENT_W - 12) / 2.0
    for idx, (key, desc) in enumerate(shortcuts):
        sx = MARGIN + (idx % 2) * (sc_w + 12)
        sy = y + (idx // 2) * 29
        draw_card(ctx, sx, sy, sc_w, 24, fill=C_SURFACE, stroke=C_BORDER, radius=6, lw=0.75)
        draw_card(ctx, sx + 5, sy + 3.5, 62, 17, fill=C_INK, stroke=None, radius=4)
        draw_markup(ctx, sx + 5, sy + 6.5, 62, f"<b>{key}</b>", font="Sans 7.6", color=C_WHITE, align=Pango.Alignment.CENTER)
        draw_markup(ctx, sx + 75, sy + 5.5, sc_w - 82, desc, font="Sans 8.1", color=C_TEXT)
    y += 100

    # Crédits & Licence
    credits = (
        "<b>Crédits, Remerciements & Licence libre (GNU GPL v2+)</b>\n"
        "<b>Magic Sand v2</b> est une réécriture moderne et multiplateforme directement inspirée des projets open-source :\n"
        "  • <b>Magic-Sand</b> (github.com/thomwolf/Magic-Sand) par <b>Thomas Wolf</b> et <b>Rasmus R. Paulsen</b> (DTU Compute) — "
        "architecture originale, palettes XML, icônes, jeu <i>Animaux &amp; Mamans</i>, <i>Sandimals 2 joueurs</i> et <i>Shape an Island</i> (9 îles de référence).\n"
        "  • <b>Augmented Reality Sandbox / SARndbox</b> (arsandbox.ucdavis.edu) par <b>Oliver Kreylos</b> (UC Davis) — filtrage de profondeur et courbes de niveau.\n"
        "  • <b>ofxKinectProjectorToolkit</b> par <b>Gene Kogan</b> (calibration projective) et <b>OpenKinect / libfreenect</b> (pilote libre Kinect Xbox 360).\n"
        "Logiciel libre distribué sous licence <b>GNU General Public License v2.0 ou ultérieure</b>."
    )
    ch = measure_markup(ctx, CONTENT_W - 28, credits, font="Sans 7.7", spacing=2.4)
    draw_card(ctx, MARGIN, y, CONTENT_W, ch + 20, fill=C_SURFACE, stroke=C_BORDER, radius=8)
    draw_markup(ctx, MARGIN + 14, y + 10, CONTENT_W - 28, credits, font="Sans 7.7", color=C_MUTED, spacing=2.4)

    draw_footer(ctx, 4)


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_path = os.path.join(root, "docs", "Guide_Enseignant_Magic_Sand.pdf")
    os.makedirs(os.path.dirname(out_path), exist_ok=True)

    surface = cairo.PDFSurface(out_path, PAGE_W, PAGE_H)
    ctx = cairo.Context(surface)

    for fn in (page_1, page_2, page_3, page_4):
        ctx.set_source_rgb(*C_WHITE)
        ctx.paint()
        fn(ctx)
        surface.show_page()

    surface.finish()
    print(f"PDF généré avec succès : {out_path} ({os.path.getsize(out_path)} octets)")


if __name__ == "__main__":
    main()
