#!/usr/bin/env python3
"""
Génère le Guide Enseignant illustré et imprimable au format PDF (A4, 4 pages) :
    docs/Guide_Enseignant_Magic_Sand.pdf

Utilise Cairo + PangoCairo (natif Linux/Fedora, 100 % vectoriel, UTF-8 complet).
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
MARGIN = 42.0
CONTENT_W = PAGE_W - 2 * MARGIN

# Palette éducative claire et lisible à l'impression comme à l'écran
C_NAVY = (0.075, 0.161, 0.239)       # #13293D
C_BLUE = (0.055, 0.647, 0.914)       # #0EA5E9
C_BLUE_DARK = (0.012, 0.412, 0.631)  # #0369A1
C_BLUE_SOFT = (0.941, 0.976, 1.000)  # #F0F9FF
C_GREEN = (0.086, 0.639, 0.290)      # #16A34A
C_GREEN_SOFT = (0.941, 0.992, 0.957) # #F0FDF4
C_AMBER = (0.851, 0.467, 0.024)      # #D97706
C_AMBER_SOFT = (1.000, 0.984, 0.922) # #FFFBEB
C_RED = (0.863, 0.149, 0.149)        # #DC2626
C_RED_SOFT = (0.996, 0.949, 0.949)   # #FEF2F2
C_SAND = (0.945, 0.882, 0.725)       # #F1E1B9
C_SAND_DARK = (0.769, 0.635, 0.396)  # #C4A265
C_TEXT = (0.145, 0.204, 0.286)       # #253449
C_MUTED = (0.392, 0.455, 0.545)      # #64748B
C_CARD = (0.973, 0.980, 0.988)       # #F8FAFC
C_BORDER = (0.820, 0.863, 0.910)     # #D1DCE8
C_WHITE = (1.0, 1.0, 1.0)


def rounded_rect(ctx, x, y, w, h, r=8.0):
    r = min(r, w / 2.0, h / 2.0)
    ctx.new_path()
    ctx.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    ctx.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    ctx.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    ctx.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    ctx.close_path()


def draw_card(ctx, x, y, w, h, fill=C_CARD, stroke=C_BORDER, radius=10.0, lw=1.0):
    rounded_rect(ctx, x, y, w, h, radius)
    ctx.set_source_rgb(*fill)
    ctx.fill_preserve()
    if stroke is not None:
        ctx.set_source_rgb(*stroke)
        ctx.set_line_width(lw)
        ctx.stroke()
    else:
        ctx.new_path()


def escape_pango_amp(markup: str) -> str:
    return markup.replace(" & ", " &amp; ")


def make_layout(ctx, width, markup, font="Sans 9.5", align=Pango.Alignment.LEFT, spacing=3.0):
    layout = PangoCairo.create_layout(ctx)
    PangoCairo.context_set_resolution(layout.get_context(), 72.0)
    layout.set_font_description(Pango.FontDescription(font))
    layout.set_width(int(width * Pango.SCALE))
    layout.set_wrap(Pango.WrapMode.WORD_CHAR)
    layout.set_alignment(align)
    layout.set_spacing(int(spacing * Pango.SCALE))
    layout.set_markup(escape_pango_amp(markup))
    return layout


def draw_markup(ctx, x, y, width, markup, font="Sans 9.5", color=C_TEXT, align=Pango.Alignment.LEFT, spacing=3.0):
    """Dessine du texte Pango à 72 DPI exacts et retourne la hauteur rendue en points."""
    layout = make_layout(ctx, width, markup, font=font, align=align, spacing=spacing)

    ctx.save()
    ctx.new_path()
    ctx.set_source_rgb(*color)
    ctx.move_to(x, y)
    PangoCairo.show_layout(ctx, layout)
    ctx.restore()

    _, logical = layout.get_pixel_extents()
    return logical.height


def measure_markup(ctx, width, markup, font="Sans 9.5", spacing=3.0):
    layout = make_layout(ctx, width, markup, font=font, spacing=spacing)
    _, logical = layout.get_pixel_extents()
    return logical.height


def draw_section_title(ctx, x, y, num_badge, title):
    ctx.save()
    ctx.new_path()
    ctx.set_source_rgb(*C_BLUE)
    ctx.arc(x + 11, y + 10, 11, 0, 2 * math.pi)
    ctx.fill()
    draw_markup(ctx, x, y + 4, 22, f"<b>{num_badge}</b>", font="Sans 10.5", color=C_WHITE, align=Pango.Alignment.CENTER)
    draw_markup(ctx, x + 28, y + 2, CONTENT_W - 28, f"<b>{title}</b>", font="Sans 13.5", color=C_NAVY)
    ctx.new_path()
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(1.0)
    ctx.move_to(x + 28, y + 23)
    ctx.line_to(x + CONTENT_W, y + 23)
    ctx.stroke()
    ctx.restore()
    return y + 32


def draw_footer(ctx, page_num, total_pages=4):
    y = PAGE_H - 30
    ctx.set_source_rgb(*C_BORDER)
    ctx.set_line_width(0.8)
    ctx.move_to(MARGIN, y - 6)
    ctx.line_to(PAGE_W - MARGIN, y - 6)
    ctx.stroke()
    draw_markup(
        ctx,
        MARGIN,
        y,
        CONTENT_W * 0.72,
        "Magic Sand v2 — Guide pratique pour la salle de classe (macOS / Linux / Windows)",
        font="Sans 8",
        color=C_MUTED,
    )
    draw_markup(
        ctx,
        MARGIN + CONTENT_W * 0.72,
        y,
        CONTENT_W * 0.28,
        f"<b>Page {page_num} / {total_pages}</b>",
        font="Sans 8",
        color=C_NAVY,
        align=Pango.Alignment.RIGHT,
    )


def draw_wiring_diagram(ctx, x, y, w, h):
    """Dessine un schéma vectoriel clair du montage complet : Bac, Kinect, Projecteur, 12V, Mac."""
    draw_card(ctx, x, y, w, h, fill=(0.985, 0.992, 1.0), stroke=C_BLUE, radius=12, lw=1.2)
    draw_markup(
        ctx,
        x + 12,
        y + 8,
        w - 24,
        "<b>Schéma de branchement complet (vue d'ensemble)</b>",
        font="Sans 10",
        color=C_BLUE_DARK,
        align=Pango.Alignment.CENTER,
    )

    # --- 1. Potence / Support en haut à gauche ---
    sx = x + 36
    sy = y + 36
    # Cône de lumière du projecteur + champ Kinect vers le bac
    ctx.save()
    ctx.move_to(sx + 135, sy + 28)
    ctx.line_to(sx + 18, y + h - 55)
    ctx.line_to(sx + 215, y + h - 55)
    ctx.close_path()
    pat = cairo.LinearGradient(sx + 115, sy + 28, sx + 115, y + h - 55)
    pat.add_color_stop_rgba(0, 0.055, 0.647, 0.914, 0.22)
    pat.add_color_stop_rgba(1, 0.055, 0.647, 0.914, 0.05)
    ctx.set_source(pat)
    ctx.fill()
    ctx.restore()

    # Barre de support horizontale
    ctx.set_source_rgb(0.45, 0.50, 0.58)
    ctx.set_line_width(4.0)
    ctx.move_to(sx + 22, sy + 12)
    ctx.line_to(sx + 195, sy + 12)
    ctx.stroke()

    # Boîtier Kinect Xbox 360
    draw_card(ctx, sx + 32, sy + 6, 78, 22, fill=(0.15, 0.18, 0.22), stroke=(0.05, 0.05, 0.08), radius=5, lw=1.2)
    # 3 optiques + LED verte Kinect
    for ox in (sx + 48, sx + 68, sx + 88):
        ctx.set_source_rgb(0.35, 0.42, 0.52)
        ctx.arc(ox, sy + 17, 4.0, 0, 2 * math.pi)
        ctx.fill()
    ctx.set_source_rgb(*C_GREEN)
    ctx.arc(sx + 100, sy + 17, 2.8, 0, 2 * math.pi)
    ctx.fill()
    draw_markup(ctx, sx + 18, sy + 30, 108, "<b>Kinect 360 (1414)</b>", font="Sans 8.2", color=C_NAVY, align=Pango.Alignment.CENTER)

    # Boîtier Vidéoprojecteur
    draw_card(ctx, sx + 126, sy + 4, 64, 26, fill=C_WHITE, stroke=C_NAVY, radius=5, lw=1.3)
    ctx.set_source_rgb(*C_BLUE)
    ctx.arc(sx + 146, sy + 24, 6.0, 0, 2 * math.pi)
    ctx.fill()
    draw_markup(ctx, sx + 114, sy + 32, 92, "<b>Projecteur</b>", font="Sans 8.2", color=C_NAVY, align=Pango.Alignment.CENTER)

    # Cote de hauteur (80 à 120 cm)
    ctx.save()
    ctx.set_source_rgb(*C_MUTED)
    ctx.set_line_width(1.0)
    ctx.set_dash([3, 3])
    ctx.move_to(sx + 8, sy + 18)
    ctx.line_to(sx + 8, y + h - 55)
    ctx.stroke()
    ctx.set_dash([])
    draw_markup(ctx, sx - 26, sy + 68, 68, "<b>80 à\n120 cm</b>", font="Sans 7.8", color=C_MUTED, align=Pango.Alignment.CENTER)
    ctx.restore()

    # Bac à sable en bas à gauche
    bx = sx + 16
    by = y + h - 62
    bw = 200
    bh = 44
    # Sable coloré (relief topographique stylisé)
    ctx.save()
    ctx.move_to(bx + 4, by + 18)
    ctx.curve_to(bx + 45, by - 4, bx + 85, by + 26, bx + 125, by + 4)
    ctx.curve_to(bx + 155, by - 8, bx + 180, by + 20, bx + bw - 4, by + 14)
    ctx.line_to(bx + bw - 4, by + bh - 4)
    ctx.line_to(bx + 4, by + bh - 4)
    ctx.close_path()
    ctx.set_source_rgb(*C_SAND)
    ctx.fill_preserve()
    ctx.set_source_rgb(*C_SAND_DARK)
    ctx.set_line_width(1.2)
    ctx.stroke()
    ctx.restore()
    # Cadre en bois du bac
    draw_card(ctx, bx, by + 10, bw, bh - 10, fill=(0.55, 0.38, 0.22), stroke=(0.35, 0.22, 0.12), radius=4, lw=1.4)
    draw_markup(ctx, bx, by + 18, bw, "<b>Bac à sable (sable clair / fin)</b>", font="Sans 8.5", color=C_WHITE, align=Pango.Alignment.CENTER)

    # --- 2. Bloc d'alimentation 12 V (en haut à droite) ---
    px = x + w - 185
    py = y + 32
    draw_card(ctx, px, py, 165, 50, fill=C_RED_SOFT, stroke=C_RED, radius=8, lw=1.2)
    draw_markup(
        ctx,
        px + 8,
        py + 6,
        149,
        "<b>1. Prise électrique (12 V)</b>\n<span foreground='#991B1B'>Obligatoire ! Le voyant vert de la Kinect doit s'allumer.</span>",
        font="Sans 7.8",
        color=C_RED,
    )

    # --- 3. Ordinateur Mac (au milieu à droite) ---
    mx = x + w - 185
    my = y + 104
    draw_card(ctx, mx, my, 165, 98, fill=(0.14, 0.18, 0.25), stroke=C_NAVY, radius=9, lw=1.5)
    # Écran du Mac stylisé
    draw_card(ctx, mx + 10, my + 8, 145, 56, fill=(0.08, 0.12, 0.18), stroke=C_BLUE, radius=5, lw=1.0)
    draw_markup(
        ctx,
        mx + 14,
        my + 15,
        137,
        "<b>Mac de l'enseignant</b>\n<span foreground='#7DD3FC'>Tableau de bord Magic Sand</span>\n<span foreground='#86EFAC'>● Kinect  ● Proj.  ● Calibré</span>",
        font="Sans 7.7",
        color=C_WHITE,
        align=Pango.Alignment.CENTER,
    )
    draw_markup(
        ctx,
        mx + 8,
        my + 70,
        149,
        "<b>Adaptateur USB-C → USB-A</b>\ndirect conseillé (éviter les hubs)",
        font="Sans 7.5",
        color=(0.82, 0.88, 0.95),
        align=Pango.Alignment.CENTER,
    )

    # --- 4. Câbles colorés reliant les éléments ---
    # Câble 1 : Rouge (Kinect -> Prise 12V)
    ctx.new_path()
    ctx.set_source_rgb(*C_RED)
    ctx.set_line_width(2.2)
    ctx.move_to(sx + 108, sy + 14)
    ctx.curve_to(sx + 165, sy - 6, px - 30, py + 20, px, py + 24)
    ctx.stroke()

    # Câble 2 : Bleu (Kinect -> Mac USB)
    ctx.new_path()
    ctx.set_source_rgb(*C_BLUE)
    ctx.set_line_width(2.2)
    ctx.move_to(sx + 104, sy + 24)
    ctx.curve_to(sx + 155, sy + 72, mx - 55, my + 24, mx, my + 30)
    ctx.stroke()

    # Câble 3 : Vert (Projecteur -> Mac HDMI)
    ctx.new_path()
    ctx.set_source_rgb(*C_GREEN)
    ctx.set_line_width(2.2)
    ctx.move_to(sx + 190, sy + 18)
    ctx.curve_to(sx + 248, sy + 52, mx - 40, my + 78, mx, my + 76)
    ctx.stroke()

    # Étiquettes câbles dessinées au-dessus des fils
    draw_card(ctx, mx - 96, my + 8, 78, 20, fill=C_BLUE_SOFT, stroke=C_BLUE, radius=5, lw=0.9)
    draw_markup(ctx, mx - 94, my + 13, 74, "<b>2. Câble USB</b>", font="Sans 7.6", color=C_BLUE_DARK, align=Pango.Alignment.CENTER)

    draw_card(ctx, mx - 98, my + 62, 84, 20, fill=C_GREEN_SOFT, stroke=C_GREEN, radius=5, lw=0.9)
    draw_markup(ctx, mx - 96, my + 67, 80, "<b>3. Câble HDMI</b>", font="Sans 7.6", color=C_GREEN, align=Pango.Alignment.CENTER)


def page_1(ctx):
    # Bandeau titre avec logo intégré
    draw_card(ctx, MARGIN, 30, CONTENT_W, 86, fill=C_NAVY, stroke=None, radius=14)
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    logo_path = os.path.join(root, "assets", "branding", "logo-256.png")
    text_x = MARGIN + 22
    if os.path.exists(logo_path):
        logo_surf = cairo.ImageSurface.create_from_png(logo_path)
        lw = logo_surf.get_width()
        lh = logo_surf.get_height()
        target = 62.0
        ctx.save()
        ctx.translate(MARGIN + 16, 42)
        ctx.scale(target / lw, target / lh)
        ctx.set_source_surface(logo_surf, 0, 0)
        ctx.paint()
        ctx.restore()
        text_x = MARGIN + 92

    # Petit accent topographique discret à droite du bandeau
    ctx.save()
    rounded_rect(ctx, MARGIN + CONTENT_W - 125, 30, 125, 86, 14)
    ctx.clip()
    for i, col in enumerate([(0.05, 0.45, 0.72), (0.09, 0.65, 0.85), (0.16, 0.65, 0.36), (0.85, 0.72, 0.42)]):
        ctx.new_path()
        ctx.set_source_rgba(*col, 0.22)
        ctx.arc(MARGIN + CONTENT_W - 15, 118, 88 - i * 16, math.pi, 2 * math.pi)
        ctx.fill()
    ctx.restore()

    draw_markup(
        ctx,
        text_x,
        44,
        CONTENT_W - (text_x - MARGIN) - 60,
        "<b>Magic Sand v2 — Guide Enseignant</b>",
        font="Sans 19",
        color=C_WHITE,
    )
    draw_markup(
        ctx,
        text_x,
        72,
        CONTENT_W - (text_x - MARGIN) - 60,
        "Mode d'emploi simple pour installer, brancher et animer le bac à sable topographique en classe",
        font="Sans 9.6",
        color=(0.78, 0.88, 0.96),
    )

    y = 132
    y = draw_section_title(ctx, MARGIN, y, "1", "Le matériel et les branchements")

    # Schéma vectoriel complet
    draw_wiring_diagram(ctx, MARGIN, y, CONTENT_W, 224)
    y += 238

    # 3 règles d'or du branchement
    col_w = (CONTENT_W - 16) / 3.0
    tips = [
        (
            "Prise 12 V indispensable",
            "La Kinect Xbox 360 ne fonctionne pas sur USB seul. Vérifiez que son <b>voyant vert</b> s'allume.",
            C_RED_SOFT,
            C_RED,
        ),
        (
            "Lumière de la classe",
            "Les néons et LED ne gênent pas. Évitez juste le <b>soleil direct</b> sur le sable (il éblouit l'infrarouge).",
            C_AMBER_SOFT,
            C_AMBER,
        ),
        (
            "Adaptateur Mac USB-C",
            "Branchez la Kinect via un <b>adaptateur USB-C → USB-A simple</b> plutôt qu'un gros hub multiprise.",
            C_BLUE_SOFT,
            C_BLUE_DARK,
        ),
    ]
    for idx, (title, body, bg, accent) in enumerate(tips):
        cx = MARGIN + idx * (col_w + 8)
        draw_card(ctx, cx, y, col_w, 82, fill=bg, stroke=accent, radius=9, lw=1.0)
        draw_markup(ctx, cx + 10, y + 8, col_w - 20, f"<b>{title}</b>", font="Sans 9", color=accent)
        draw_markup(ctx, cx + 10, y + 25, col_w - 20, body, font="Sans 8.2", color=C_TEXT)
    y += 96

    # Section 2 : Installer sur Mac (1 seule fois)
    y = draw_section_title(ctx, MARGIN, y, "2", "Installation sur Mac & réglage du vidéoprojecteur")

    # Carte Installation Mac (hauteur calculée automatiquement)
    install_text = (
        "<b>A. Installer l'application en 1 commande (recommandé, sans passage par les Réglages) :</b>\n"
        "  <b>1.</b> Ouvrez l'application <b>Terminal</b> sur le Mac et collez cette ligne puis appuyez sur Entrée :\n"
        "      <tt>curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash</tt>\n"
        "  <b>2.</b> <b>Magic Sand</b> est aussitôt prêt dans vos <b>Applications</b> (désinstallation : glisser à la Corbeille).\n\n"
        "<b>B. Régler le vidéoprojecteur en « Écran étendu » (très important) :</b>\n"
        "  Sur le Mac, ouvrez <b>Réglages Système → Moniteurs</b>, sélectionnez le vidéoprojecteur et choisissez "
        "<b>« Utiliser comme : Écran étendu »</b> (et <i>non</i> « Recopie vidéo »). Ainsi, vos boutons restent sur l'écran du Mac "
        "pendant que seule la carte colorée est projetée sur le sable !"
    )
    ih = measure_markup(ctx, CONTENT_W - 28, install_text, font="Sans 8.6", spacing=2.6)
    draw_card(ctx, MARGIN, y, CONTENT_W, ih + 22, fill=C_CARD, stroke=C_BORDER, radius=10)
    draw_markup(ctx, MARGIN + 14, y + 11, CONTENT_W - 28, install_text, font="Sans 8.6", color=C_TEXT, spacing=2.6)

    draw_footer(ctx, 1)


def page_2(ctx):
    y = 36
    y = draw_section_title(ctx, MARGIN, y, "3", "Démarrer Magic Sand (2 clics chaque matin)")

    intro = (
        "Double-cliquez sur <b>Magic Sand</b> dans vos Applications : la fenêtre native du "
        "<b>Tableau de bord Enseignant</b> s'ouvre directement (sans passer par le navigateur). "
        "En haut, <b>3 voyants simples</b> vous indiquent immédiatement si tout est prêt :"
    )
    y += draw_markup(ctx, MARGIN, y, CONTENT_W, intro, font="Sans 9.5", color=C_TEXT) + 12

    # 3 voyants visuels réalistes
    pill_w = (CONTENT_W - 16) / 3.0
    pills = [
        (
            "Kinect 1414 • 30 FPS",
            "<b>Vert</b> : la caméra fonctionne.\n<b>Rouge / Orange</b> : vérifiez la prise secteur 12 V et le câble USB.",
            C_GREEN,
        ),
        (
            "Projecteur connecté",
            "Cliquez sur <b>« Ouvrir le Projecteur »</b> (⌘P) : la 2e fenêtre s'ouvre <b>automatiquement en plein écran</b> sur le vidéoprojecteur !",
            C_GREEN,
        ),
        (
            "Bac calibré",
            "<b>Vert</b> : les réglages précédents ont été rechargés automatiquement. Vous pouvez commencer !",
            C_GREEN,
        ),
    ]
    for i, (label, desc, dot_col) in enumerate(pills):
        px = MARGIN + i * (pill_w + 8)
        draw_card(ctx, px, y, pill_w, 108, fill=C_CARD, stroke=C_BORDER, radius=10)
        # Pastille façon interface sombre
        draw_card(ctx, px + 10, y + 10, pill_w - 20, 26, fill=C_NAVY, stroke=None, radius=13)
        ctx.set_source_rgb(*dot_col)
        ctx.arc(px + 24, y + 23, 5.0, 0, 2 * math.pi)
        ctx.fill()
        draw_markup(ctx, px + 34, y + 17, pill_w - 48, f"<b>{label}</b>", font="Sans 8.2", color=C_WHITE)
        draw_markup(ctx, px + 10, y + 44, pill_w - 20, desc, font="Sans 8.3", color=C_TEXT, spacing=2.5)
    y += 124

    # Section 4 : Assistant de calibration en 4 étapes
    y = draw_section_title(ctx, MARGIN, y, "4", "Calibrer le bac à sable (Assistant guidé en 4 étapes)")
    sub = (
        "À faire uniquement lors de la <b>première installation</b> (ou si le projecteur / la Kinect a été déplacé). "
        "Cliquez sur le bouton <b>« Assistant de calibration »</b> en haut de l'écran et laissez-vous guider :"
    )
    y += draw_markup(ctx, MARGIN, y, CONTENT_W, sub, font="Sans 9.5", color=C_TEXT) + 12

    steps = [
        (
            "Étape 1",
            "Vérifier le projecteur (écran blanc)",
            "Le logiciel projette automatiquement une lumière blanche unie et affiche la caméra couleur sur votre Mac. "
            "Vérifiez que la fenêtre Projecteur est bien en <b>plein écran (touche F)</b> sur le vidéoprojecteur et que la lumière couvre tout le sable.",
            C_BLUE,
            C_BLUE_SOFT,
        ),
        (
            "Étape 2",
            "Délimiter l'intérieur du bac à sable",
            "Avec la souris sur l'écran du Mac, <b>cliquez et glissez un rectangle</b> autour du sable uniquement "
            "(sans inclure les rebords en bois autour du bac). Cliquez ensuite sur <b>Suivant</b>.",
            C_BLUE_DARK,
            C_BLUE_SOFT,
        ),
        (
            "Étape 3",
            "Mesurer le sol plat (plan de base)",
            "Aplatissez grossièrement le sable avec une règle ou à la main, <b>retirez vos mains</b> au-dessus du bac, "
            "puis cliquez sur <b>« Mesurer le sol plat »</b>. Magic Sand compense l'inclinaison de la Kinect et règle automatiquement le plafond anti-mains.",
            C_GREEN,
            C_GREEN_SOFT,
        ),
        (
            "Étape 4",
            "Aligner les couleurs exactement sur le sable",
            "Deux choix très simples sur le même écran :\n"
            "  • <b>Calibration auto (4 cibles — 3 secondes)</b> : le projecteur affiche 4 ronds blancs successifs que la caméra repère toute seule !\n"
            "  • <b>Ou réglage manuel (Mire 4 coins)</b> : si la salle est très lumineuse, glissez simplement les <b>4 poignées jaunes</b> sur les 4 coins du bac (et utilisez <b>Miroir H / V</b> si l'image est inversée).\n"
            "Cliquez sur <b>« Terminer et projeter »</b> : c'est prêt !",
            C_AMBER,
            C_AMBER_SOFT,
        ),
    ]

    for num, title, body, accent, bg in steps:
        h_body = measure_markup(ctx, CONTENT_W - 96, body, font="Sans 8.6", spacing=2.6)
        card_h = max(66, h_body + 34)
        draw_card(ctx, MARGIN, y, CONTENT_W, card_h, fill=bg, stroke=accent, radius=10, lw=1.1)
        # Badge gauche
        draw_card(ctx, MARGIN + 10, y + 10, 62, 24, fill=accent, stroke=None, radius=6)
        draw_markup(ctx, MARGIN + 10, y + 16, 62, f"<b>{num}</b>", font="Sans 8.5", color=C_WHITE, align=Pango.Alignment.CENTER)
        draw_markup(ctx, MARGIN + 82, y + 11, CONTENT_W - 94, f"<b>{title}</b>", font="Sans 10", color=C_NAVY)
        draw_markup(ctx, MARGIN + 82, y + 29, CONTENT_W - 94, body, font="Sans 8.6", color=C_TEXT, spacing=2.6)
        y += card_h + 10

    # Encadré Sauvegarde automatique
    draw_card(ctx, MARGIN, y + 4, CONTENT_W, 56, fill=C_NAVY, stroke=None, radius=10)
    draw_markup(
        ctx,
        MARGIN + 16,
        y + 14,
        CONTENT_W - 32,
        "<b>Sauvegarde automatique :</b> votre calibration et vos préférences sont enregistrées automatiquement. "
        "Le lendemain matin, il suffit d'allumer le projecteur, de lancer Magic Sand et de cliquer sur « Ouvrir le Projecteur » : aucune recalibration nécessaire !",
        font="Sans 8.8",
        color=C_WHITE,
        spacing=2.6,
    )

    draw_footer(ctx, 2)


def page_3(ctx):
    y = 36
    y = draw_section_title(ctx, MARGIN, y, "5", "Animer une séance en classe : les commandes essentielles")

    # 4 commandes quotidiennes (grille 2x2)
    cw = (CONTENT_W - 12) / 2.0
    controls = [
        (
            "Pause / Écran noir (touche Espace)",
            "Coupe instantanément la lumière sur le bac quand vous donnez une consigne aux élèves. Appuyez de nouveau sur <b>Espace</b> ou <b>Lancer</b> pour reprendre.",
            C_NAVY,
        ),
        (
            "Curseur « Niveau de l'eau »",
            "Si les élèves ont fait de gros tas ou creusé profond, faites simplement glisser ce curseur pour monter ou baisser la mer <b>sans recalibrer</b>.",
            C_BLUE_DARK,
        ),
        (
            "Courbes de niveau & Relief 3D",
            "Activez ou masquez les lignes topographiques noires (espacement réglable de 5 à 80 mm) pour travailler la lecture de cartes IGN en géographie.",
            C_GREEN,
        ),
        (
            "Bouton rouge « Quitter »",
            "En fin de séance, cliquez sur <b>Quitter</b> en haut à droite pour sauvegarder vos réglages et éteindre proprement la caméra Kinect.",
            C_RED,
        ),
    ]
    for idx, (title, body, col) in enumerate(controls):
        rx = MARGIN + (idx % 2) * (cw + 12)
        ry = y + (idx // 2) * 76
        draw_card(ctx, rx, ry, cw, 68, fill=C_CARD, stroke=C_BORDER, radius=9)
        ctx.set_source_rgb(*col)
        rounded_rect(ctx, rx, ry, 5, 68, 3)
        ctx.fill()
        draw_markup(ctx, rx + 14, ry + 8, cw - 22, f"<b>{title}</b>", font="Sans 9", color=col)
        draw_markup(ctx, rx + 14, ry + 24, cw - 22, body, font="Sans 8.1", color=C_TEXT, spacing=2.2)
    y += 160

    # Bandeau des 5 thèmes visuels avec vrais dégradés vectoriels
    draw_card(ctx, MARGIN, y, CONTENT_W, 74, fill=C_CARD, stroke=C_BORDER, radius=10)
    draw_markup(ctx, MARGIN + 12, y + 8, CONTENT_W - 24, "<b>5 thèmes visuels changeables en 1 clic :</b>", font="Sans 9.2", color=C_NAVY)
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
        ty = y + 29
        draw_markup(ctx, tx, ty, tw, f"<b>{tname}</b>", font="Sans 7.9", color=C_TEXT, align=Pango.Alignment.CENTER)
        pat = cairo.LinearGradient(tx, 0, tx + tw, 0)
        for ci, c in enumerate(cols):
            pat.add_color_stop_rgb(ci / (len(cols) - 1), *c)
        rounded_rect(ctx, tx, ty + 16, tw, 14, 7)
        ctx.set_source(pat)
        ctx.fill_preserve()
        ctx.set_source_rgb(*C_BORDER)
        ctx.set_line_width(0.8)
        ctx.stroke()
    y += 88

    # Section 6 : Les 3 jeux éducatifs + Addon Pluie
    y = draw_section_title(ctx, MARGIN, y, "6", "Les 3 jeux éducatifs & l'addon Pluie / Rivières")

    games = [
        (
            "Jeu 1 — Les Animaux et leurs Mamans  (touche M)",
            "Une <b>Maman Poisson</b> (dans l'eau) et une <b>Maman Lapin</b> (sur la terre) apparaissent dans le bac. "
            "Les élèves doivent <b>creuser des rivières</b> pour les bébés poissons et <b>bâtir des ponts de sable</b> pour les bébés lapins afin de les réunir ! "
            "Quand un bébé retrouve sa maman, il devient <b>arc-en-ciel</b>.\n"
            "<i>Idée classe :</i> idéal dès la maternelle / cycle 2 pour travailler la coopération et le vocabulaire du relief (île, détroit, isthme, canal).",
            C_BLUE,
            C_BLUE_SOFT,
        ),
        (
            "Jeu 2 — Les Animaux du bac : 2 Joueurs  (touches 1 à 4)",
            "Le bac est partagé en deux camps (<b>Joueur 1 à gauche</b>, <b>Joueur 2 à droite</b>) pendant 2 ou 5 minutes (4 niveaux : Débutant à Expert). "
            "Chaque équipe marque des points grâce aux <b>poissons</b> (nourriture) et aux <b>lapins</b> (peaux) présents de son côté, "
            "tout en surveillant les <b>2 requins</b> (estomac blanc = rassasié, noir = affamé, rouge = en chasse !).\n"
            "<i>Idée classe :</i> découvrir les équilibres proies/prédateurs et l'aménagement d'habitats eau/terre.",
            C_AMBER,
            C_AMBER_SOFT,
        ),
        (
            "Jeu 3 — Façonne une Île  (9 îles, rotation auto & ↻ 90°)",
            "Les élèves choisissent une île (<b>Australie, Groenland, Islande, Madagascar, Sicile, Crète, Royaume-Uni, Bornholm, Ærø</b>) "
            "et la sculptent selon son <b>contour lumineux</b> (<b>rotation auto ±45° / 360°</b> et taille adaptative). Score en % et zones à corriger "
            "(<b>vert</b> = parfait, <b>rouge</b> = creuser, <b>jaune</b> = ajouter). Disponible en <b>Mode chronométré</b> ou <b>Mode libre</b>.\n"
            "<i>Idée classe :</i> géographie ludique et repérage spatial en cycle 3 / collège.",
            C_GREEN,
            C_GREEN_SOFT,
        ),
        (
            "Addon — Pluie & Rivières  (cumulable avec Monde Vivant et tous les thèmes)",
            "Activez l'écoulement d'eau pour faire vivre le <b>cycle de l'eau</b> : <b>Nuages mobiles</b> (évaporation sur la mer → pluie sur les reliefs), "
            "<b>Nuage sous la main</b> (main tenue à 15–30 cm du sable), <b>Sources de montagne</b>, <b>Averse</b> et <b>Crue progressive</b> depuis les sommets.\n"
            "<i>Idée classe :</i> observer bassins versants, rivières, lacs et barrages. Le thème <b>Monde Vivant</b> ajoute villages, routes, trafic et bateaux !",
            C_BLUE_DARK,
            C_CARD,
        ),
    ]

    for title, body, accent, bg in games:
        hb = measure_markup(ctx, CONTENT_W - 26, body, font="Sans 8.2", spacing=2.3)
        ch = hb + 30
        draw_card(ctx, MARGIN, y, CONTENT_W, ch, fill=bg, stroke=accent, radius=9, lw=1.0)
        draw_markup(ctx, MARGIN + 13, y + 7, CONTENT_W - 26, f"<b>{title}</b>", font="Sans 9.2", color=accent)
        draw_markup(ctx, MARGIN + 13, y + 23, CONTENT_W - 26, body, font="Sans 8.2", color=C_TEXT, spacing=2.3)
        y += ch + 9

    draw_footer(ctx, 3)


def page_4(ctx):
    y = 36
    y = draw_section_title(ctx, MARGIN, y, "7", "Dépannage express (en 10 secondes)")

    rows = [
        (
            "Voyant Kinect rouge ou orange\n(« Kinect non détectée »)",
            "1. Vérifiez que la <b>prise secteur 12 V</b> de la Kinect est bien branchée (son voyant vert doit être allumé).\n"
            "2. Débranchez puis rebranchez le câble USB (de préférence via un adaptateur USB-C → USB-A direct).",
        ),
        (
            "L'image s'affiche en double sur le Mac\net le projecteur",
            "Ouvrez <b>Réglages Système → Moniteurs</b> sur le Mac et passez le projecteur en mode <b>« Écran étendu »</b> (pas en Recopie vidéo).",
        ),
        (
            "Les couleurs sont inversées\n(gauche/droite ou haut/bas)",
            "Ouvrez <b>Réglages avancés</b> (ou l'étape 4 de l'Assistant) et cochez <b>Miroir horizontal</b> et/ou <b>Miroir vertical</b>.",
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
            "Ouvrez <b>Réglages avancés → Moteur caméra Kinect</b> pour ajuster l'inclinaison motorisée (<b>-27° à +27°</b>) directement depuis le tableau de bord.",
        ),
        (
            "La main d'un élève fait apparaître\nune montagne blanche",
            "Dans <b>Réglages avancés</b>, ajustez le <b>Plafond de détection</b> (ou refaites l'étape 3 « Sol plat »). Activez <i>Nuage sous la main</i> pour transformer les mains en pluie !",
        ),
        (
            "macOS bloque l'application\n(installée via .dmg)",
            "Utilisez la commande Terminal d'installation (page 1) pour éviter ce blocage, ou ouvrez <i>Réglages Système → Confidentialité et sécurité → Ouvrir quand même</i>.",
        ),
    ]

    # En-tête du tableau
    col1_w = CONTENT_W * 0.36
    col2_w = CONTENT_W * 0.64
    draw_card(ctx, MARGIN, y, CONTENT_W, 24, fill=C_NAVY, stroke=None, radius=6)
    draw_markup(ctx, MARGIN + 10, y + 6, col1_w - 14, "<b>Situation constatée</b>", font="Sans 8.6", color=C_WHITE)
    draw_markup(ctx, MARGIN + col1_w + 10, y + 6, col2_w - 14, "<b>Solution immédiate</b>", font="Sans 8.6", color=C_WHITE)
    y += 26

    for idx, (prob, sol) in enumerate(rows):
        h1 = measure_markup(ctx, col1_w - 16, f"<b>{prob}</b>", font="Sans 8.2", spacing=2.2)
        h2 = measure_markup(ctx, col2_w - 16, sol, font="Sans 8.2", spacing=2.2)
        rh = max(h1, h2) + 14
        bg = C_CARD if idx % 2 == 0 else C_WHITE
        draw_card(ctx, MARGIN, y, CONTENT_W, rh, fill=bg, stroke=C_BORDER, radius=4, lw=0.7)
        ctx.set_source_rgb(*C_BORDER)
        ctx.set_line_width(0.7)
        ctx.move_to(MARGIN + col1_w, y)
        ctx.line_to(MARGIN + col1_w, y + rh)
        ctx.stroke()

        draw_markup(ctx, MARGIN + 8, y + 7, col1_w - 16, f"<b>{prob}</b>", font="Sans 8.2", color=C_NAVY, spacing=2.2)
        draw_markup(ctx, MARGIN + col1_w + 8, y + 7, col2_w - 16, sol, font="Sans 8.2", color=C_TEXT, spacing=2.2)
        y += rh + 2

    y += 14

    # Mémo raccourcis clavier
    y = draw_section_title(ctx, MARGIN, y, "8", "Mémo des raccourcis clavier (à garder près du Mac)")
    shortcuts = [
        ("Espace", "Lancer / Pause (écran noir)"),
        ("F", "Plein écran (fenêtre Projecteur)"),
        ("M", "Jeu : Animaux & Mamans"),
        ("1  2  3  4", "Jeu 2 Joueurs (niveaux 1 à 4)"),
        ("G", "Afficher la Mire 4 coins"),
        ("W", "Écran blanc (réglage projecteur)"),
    ]
    sc_w = (CONTENT_W - 12) / 2.0
    for idx, (key, desc) in enumerate(shortcuts):
        sx = MARGIN + (idx % 2) * (sc_w + 12)
        sy = y + (idx // 2) * 30
        draw_card(ctx, sx, sy, sc_w, 25, fill=C_BLUE_SOFT, stroke=C_BORDER, radius=6, lw=0.8)
        draw_card(ctx, sx + 6, sy + 4, 62, 17, fill=C_NAVY, stroke=None, radius=4)
        draw_markup(ctx, sx + 6, sy + 7, 62, f"<b>{key}</b>", font="Sans 7.8", color=C_WHITE, align=Pango.Alignment.CENTER)
        draw_markup(ctx, sx + 76, sy + 6, sc_w - 82, desc, font="Sans 8.3", color=C_TEXT)
    y += 104

    # Crédits & Licence
    draw_card(ctx, MARGIN, y, CONTENT_W, 128, fill=C_CARD, stroke=C_BORDER, radius=10)
    credits = (
        "<b>Crédits, Remerciements & Licence libre (GNU GPL v2+)</b>\n"
        "<b>Magic Sand v2</b> est une réécriture moderne et multiplateforme directement inspirée des projets open-source :\n"
        "  • <b>Magic-Sand</b> (github.com/thomwolf/Magic-Sand) par <b>Thomas Wolf</b> et <b>Rasmus R. Paulsen</b> (DTU Compute) — "
        "architecture originale, palettes XML, icônes, jeu <i>Animaux & Mamans</i>, <i>Sandimals 2 joueurs</i> et <i>Shape an Island</i> (9 îles de référence).\n"
        "  • <b>Augmented Reality Sandbox / SARndbox</b> (arsandbox.ucdavis.edu) par <b>Oliver Kreylos</b> (UC Davis) — filtrage de profondeur et courbes de niveau.\n"
        "  • <b>ofxKinectProjectorToolkit</b> par <b>Gene Kogan</b> (calibration projective) et <b>OpenKinect / libfreenect</b> (pilote libre Kinect Xbox 360).\n"
        "Logiciel libre distribué sous licence <b>GNU General Public License v2.0 ou ultérieure</b>."
    )
    draw_markup(ctx, MARGIN + 14, y + 10, CONTENT_W - 28, credits, font="Sans 7.9", color=C_MUTED, spacing=2.6)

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
