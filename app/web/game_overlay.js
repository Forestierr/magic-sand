/**
 * Rendu 2D partagé des 3 jeux de Magic-Sand-old + Addon Pluie & Eau :
 * - Jeu 1 : Les Animaux et leurs Mamans (Maman Poisson + Maman Lapin + petits arc-en-ciel quand réunis)
 * - Jeu 2 : Les Animaux du bac — 2 Joueurs (Poissons en banc, Requins, Lapins, scores Nourriture + Peaux)
 * - Jeu 3 : Façonne une Île (contour cible + carte d'écart vert/rouge/jaune + score DICE & record)
 * - Addon : Pluie & Écoulement d'eau (carte 120×90 d'eau dynamique translucide)
 *
 * Fidèle au style visuel de `Magic-Sand-old` (`vehicle.cpp`, `BoidGameController.cpp`, `MapGameController.cpp`).
 */

export class GameOverlayRenderer {
    constructor({ isProjector = false } = {}) {
        this.isProjector = isProjector;
        this.gameState = null;

        // Offscreen canvas pour la carte d'écart d'île (96x72)
        this.diffCanvas = document.createElement("canvas");
        this.diffCanvas.width = 96;
        this.diffCanvas.height = 72;
        this.diffCtx = this.diffCanvas.getContext("2d");
    }

    setGameState(msg) {
        this.gameState = msg;
    }

    /** Transforme une coordonnée normalisée du bac `[0..1]×[0..1]` en pixels écran `(px, py)`. */
    mapPoint(nx, ny, s, w, h) {
        if (!this.isProjector) {
            const px = ((s.roi_x + nx * s.roi_w) / 640.0) * w;
            const py = ((s.roi_y + ny * s.roi_h) / 480.0) * h;
            return [px, py];
        }
        const u = s.flip_x ? 1.0 - nx : nx;
        const v = s.flip_y ? 1.0 - ny : ny;
        // Interpolation bilinéaire dans les 4 coins du projecteur
        const tx = s.quad_tl_x * (1 - u) + s.quad_tr_x * u;
        const ty = s.quad_tl_y * (1 - u) + s.quad_tr_y * u;
        const bx = s.quad_bl_x * (1 - u) + s.quad_br_x * u;
        const by = s.quad_bl_y * (1 - u) + s.quad_br_y * u;
        const sx = tx * (1 - v) + bx * v;
        const sy = ty * (1 - v) + by * v;
        return [sx * w, sy * h];
    }

    /** Ajuste l'orientation d'un élément si flip_x / flip_y est activé sur le projecteur. */
    mapAngle(angle, s) {
        if (!this.isProjector) return angle;
        let dx = Math.cos(angle);
        let dy = Math.sin(angle);
        if (s.flip_x) dx = -dx;
        if (s.flip_y) dy = -dy;
        return Math.atan2(dy, dx);
    }

    /** Retourne le rectangle englobant approximatif de la zone active sur le canvas. */
    activeRect(s, w, h) {
        const [x0, y0] = this.mapPoint(0, 0, s, w, h);
        const [x1, y1] = this.mapPoint(1, 1, s, w, h);
        return {
            x: Math.min(x0, x1),
            y: Math.min(y0, y1),
            w: Math.abs(x1 - x0),
            h: Math.abs(y1 - y0),
        };
    }

    draw(ctx, w, h, settings) {
        if (!settings || !this.gameState) return;
        // Ne dessine pas les overlays sur l'écran noir (pause) ou blanc (setup) ou cibles auto
        if (this.isProjector && settings.projector_mode !== "topo") return;

        const nowSec = performance.now() * 0.001;
        const kind = this.gameState.kind;

        // 1. Thème « Monde Vivant » (forêts, villages, routes/ponts, voitures & voiliers)
        if (kind === "none" && this.gameState.living_world) {
            this._drawLivingWorld(ctx, w, h, settings, this.gameState.living_world, nowSec);
        }

        // 2. Jeu actif
        if ((kind === "mothers" || kind === "sandimals_2p") && this.gameState.boids) {
            this._drawBoidsGame(ctx, w, h, settings, this.gameState.boids, nowSec);
        } else if (kind === "island" && this.gameState.island) {
            this._drawIslandGame(ctx, w, h, settings, this.gameState.island);
        }

        // 3. Addon Pluie & Rivières : marqueurs de sources + nuages animés sous la main
        if (this.gameState.water && this.gameState.water.enabled) {
            this._drawWaterExtras(ctx, w, h, settings, this.gameState.water, nowSec);
        }
    }

    _drawMappedCanvas(ctx, srcCanvas, s, w, h, alpha) {
        const rect = this.activeRect(s, w, h);
        ctx.save();
        ctx.globalAlpha = alpha;
        ctx.imageSmoothingEnabled = true;
        ctx.translate(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
        if (this.isProjector) {
            ctx.scale(s.flip_x ? -1 : 1, s.flip_y ? -1 : 1);
        }
        ctx.drawImage(srcCanvas, -rect.w * 0.5, -rect.h * 0.5, rect.w, rect.h);
        ctx.restore();
    }

    // =========================================================================
    // JEUX 1 & 2 : Animaux & Mamans + Animaux du bac 2 Joueurs (style Magic-Sand-old)
    // =========================================================================
    _drawBoidsGame(ctx, w, h, s, boids, nowSec) {
        const rect = this.activeRect(s, w, h);
        const scaleUnit = Math.min(rect.w, rect.h) / 480.0;
        const rainbowHue = (nowSec * 140) % 360;

        // Ligne centrale en mode 2 joueurs
        if (boids.mode === "sandimals_2p") {
            const [mx0, my0] = this.mapPoint(0.5, 0.0, s, w, h);
            const [mx1, my1] = this.mapPoint(0.5, 1.0, s, w, h);
            ctx.save();
            ctx.strokeStyle = "rgba(255, 255, 255, 0.85)";
            ctx.lineWidth = Math.max(2, 3 * scaleUnit);
            ctx.setLineDash([12 * scaleUnit, 8 * scaleUnit]);
            ctx.beginPath();
            ctx.moveTo(mx0, my0);
            ctx.lineTo(mx1, my1);
            ctx.stroke();
            ctx.restore();
        }

        // Plateformes des Mamans (Jeu 1)
        if (boids.mother_fish) {
            const [mx, my] = this.mapPoint(boids.mother_fish[0], boids.mother_fish[1], s, w, h);
            this._drawMotherPlatform(ctx, mx, my, scaleUnit, nowSec, true, rainbowHue);
        }
        if (boids.mother_rabbit) {
            const [mx, my] = this.mapPoint(boids.mother_rabbit[0], boids.mother_rabbit[1], s, w, h);
            this._drawMotherPlatform(ctx, mx, my, scaleUnit, nowSec, false, rainbowHue);
        }

        // Poissons (style exact Fish::draw de vehicle.cpp)
        for (const f of boids.fish) {
            const [fx, fy] = this.mapPoint(f[0], f[1], s, w, h);
            const angle = this.mapAngle(f[2], s);
            const size = f[3] * scaleUnit * 1.35;
            const flags = f[4];
            const isFleeing = (flags & 1) !== 0;
            const isOldest = (flags & 2) !== 0;
            const isDying = (flags & 4) !== 0;
            const foundMother = (flags & 8) !== 0;

            this._drawFish(ctx, fx, fy, angle, size, nowSec, {
                isFleeing,
                isOldest,
                isDying,
                foundMother,
                rainbowHue,
            });
        }

        // Requins (style exact Shark::draw de vehicle.cpp)
        for (const sh of boids.sharks) {
            const [sx, sy] = this.mapPoint(sh[0], sh[1], s, w, h);
            const angle = this.mapAngle(sh[2], s);
            const size = sh[3] * scaleUnit * 1.5;
            const state = sh[4]; // 0=white, 1=black, 2=red
            this._drawShark(ctx, sx, sy, angle, size, nowSec, state);
        }

        // Lapins (style exact Rabbit::draw de vehicle.cpp)
        for (const r of boids.rabbits) {
            const [rx, ry] = this.mapPoint(r[0], r[1], s, w, h);
            const angle = this.mapAngle(r[2], s);
            const foundMother = r[3] === 1;
            this._drawRabbit(ctx, rx, ry, angle, scaleUnit * 1.2, foundMother, rainbowHue);
        }

        // HUD Scores & Chronomètre projeté
        if (boids.mode === "sandimals_2p") {
            this._draw2PlayerHud(ctx, rect, boids, scaleUnit);
        } else {
            this._drawMothersHud(ctx, rect, boids, scaleUnit);
        }
    }

    _drawFish(ctx, x, y, angle, sc, nowSec, opts) {
        const tailAngle = Math.sin(nowSec * (opts.isFleeing ? 22 : 11) + x * 0.1) * 0.45;
        const tailSize = sc;
        const len = 2.0 * sc;
        const head = sc;

        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);

        ctx.beginPath();
        ctx.moveTo(-len - tailSize * Math.cos(tailAngle + 0.75), tailSize * Math.sin(tailAngle + 0.75));
        ctx.lineTo(-len, 0);
        ctx.quadraticCurveTo(0, -head * 1.25, head, 0);
        ctx.quadraticCurveTo(0, head * 1.25, -len, 0);
        ctx.lineTo(-len - tailSize * Math.cos(tailAngle - 0.75), tailSize * Math.sin(tailAngle - 0.75));
        ctx.closePath();

        ctx.lineWidth = Math.max(1.5, sc * 0.26);
        if (opts.foundMother) {
            ctx.fillStyle = `hsl(${opts.rainbowHue}, 95%, 58%)`;
            ctx.fill();
            ctx.strokeStyle = "#ffffff";
            ctx.stroke();
        } else {
            ctx.fillStyle = "rgba(210, 225, 240, 0.32)";
            ctx.fill();
            ctx.strokeStyle = "rgb(215, 215, 220)";
            ctx.stroke();
        }

        // Centre coloré (exactement comme Magic-Sand-old)
        let centerColor = null;
        if (opts.foundMother) centerColor = `hsl(${(opts.rainbowHue + 180) % 360}, 95%, 55%)`;
        else if (opts.isFleeing) centerColor = "#ff2222";
        else if (opts.isOldest) centerColor = "#ffb6c1"; // Mère poisson rose
        else if (opts.isDying) centerColor = "#808080";

        if (centerColor) {
            ctx.beginPath();
            ctx.arc(0, 0, sc * 0.48, 0, Math.PI * 2);
            ctx.fillStyle = centerColor;
            ctx.fill();
        }
        ctx.restore();
    }

    _drawShark(ctx, x, y, angle, sc, nowSec, state) {
        const tailAngle = Math.sin(nowSec * (state === 2 ? 18 : 8) + y * 0.08) * 0.5;
        const tailSize = sc * 1.1;
        const len = 2.2 * sc;
        const head = sc;

        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);

        ctx.beginPath();
        ctx.moveTo(-len - tailSize * Math.cos(tailAngle + 0.8), tailSize * Math.sin(tailAngle + 0.8));
        ctx.lineTo(-len, 0);
        ctx.quadraticCurveTo(0, -head * 1.2, head * 1.15, 0);
        ctx.quadraticCurveTo(0, head * 1.2, -len, 0);
        ctx.lineTo(-len - tailSize * Math.cos(tailAngle - 0.8), tailSize * Math.sin(tailAngle - 0.8));
        ctx.closePath();

        ctx.fillStyle = "#ffffff";
        ctx.fill();
        ctx.lineWidth = Math.max(1.5, sc * 0.18);
        ctx.strokeStyle = "#111827";
        ctx.stroke();

        // Estomac du requin (blanc=rassasié, noir=affamé, rouge=en chasse)
        ctx.beginPath();
        ctx.arc(0, 0, sc * 0.48, 0, Math.PI * 2);
        ctx.fillStyle = state === 2 ? "#ff1e1e" : state === 1 ? "#111111" : "#ffffff";
        ctx.fill();
        ctx.strokeStyle = "#333";
        ctx.lineWidth = 1;
        ctx.stroke();

        ctx.restore();
    }

    _drawRabbit(ctx, x, y, angle, sc, foundMother, rainbowHue) {
        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);

        const c1 = foundMother ? `hsl(${rainbowHue}, 95%, 60%)` : "#ffffff";
        const c2 = foundMother ? `hsl(${(rainbowHue + 180) % 360}, 95%, 50%)` : "#111111";

        // Corps blanc ovale
        ctx.fillStyle = c1;
        ctx.beginPath();
        ctx.ellipse(-6 * sc, 0, 9 * sc, 6.2 * sc, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = "#000";
        ctx.lineWidth = Math.max(1, 1.2 * sc);
        ctx.stroke();

        // Petite queue ronde
        ctx.fillStyle = c2;
        ctx.beginPath();
        ctx.arc(-16 * sc, 0, 2.3 * sc, 0, Math.PI * 2);
        ctx.fill();

        // Oreilles & tête noire (exactement comme Rabbit::draw)
        ctx.fillStyle = c2;
        ctx.beginPath();
        ctx.ellipse(-3 * sc, -3.6 * sc, 5.5 * sc, 1.9 * sc, -0.25, 0, Math.PI * 2);
        ctx.ellipse(-3 * sc, 3.6 * sc, 5.5 * sc, 1.9 * sc, 0.25, 0, Math.PI * 2);
        ctx.fill();

        ctx.beginPath();
        ctx.ellipse(4.5 * sc, 0, 4.5 * sc, 3.4 * sc, 0, 0, Math.PI * 2);
        ctx.fill();

        // Nez blanc
        ctx.fillStyle = c1;
        ctx.beginPath();
        ctx.arc(9 * sc, 0, 1.3 * sc, 0, Math.PI * 2);
        ctx.fill();

        ctx.restore();
    }

    _drawMotherPlatform(ctx, x, y, sc, nowSec, isFish, rainbowHue) {
        const pulse = 1.0 + Math.sin(nowSec * 3.5) * 0.12;
        const r = 24 * sc * pulse;

        ctx.save();
        ctx.beginPath();
        ctx.arc(x, y, r, 0, Math.PI * 2);
        ctx.fillStyle = isFish ? "rgba(56, 189, 248, 0.28)" : "rgba(250, 204, 21, 0.28)";
        ctx.fill();
        ctx.lineWidth = Math.max(2, 3 * sc);
        ctx.strokeStyle = `hsl(${rainbowHue}, 95%, 60%)`;
        ctx.stroke();
        ctx.restore();

        if (isFish) {
            this._drawFish(ctx, x, y, nowSec * 0.7, 11 * sc, nowSec, {
                foundMother: true,
                rainbowHue,
            });
        } else {
            this._drawRabbit(ctx, x, y, Math.sin(nowSec) * 0.4, 1.65 * sc, true, rainbowHue);
        }
    }

    _drawMothersHud(ctx, rect, boids, sc) {
        const fontSize = Math.max(13, Math.round(18 * sc));
        ctx.save();
        ctx.font = `bold ${fontSize}px system-ui, sans-serif`;
        const text = `Animaux & Mamans • Bébés réunis : ${boids.reunited} / ${boids.total_babies}`;
        const tw = ctx.measureText(text).width + 26;
        const bx = rect.x + (rect.w - tw) * 0.5;
        const by = rect.y + 12 * sc;
        this._pill(ctx, bx, by, tw, fontSize + 14, "rgba(10,16,24,0.78)", "#38bdf8");
        ctx.fillStyle = "#ffffff";
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(text, rect.x + rect.w * 0.5, by + (fontSize + 14) * 0.5);
        ctx.restore();
    }

    _draw2PlayerHud(ctx, rect, boids, sc) {
        const fontSize = Math.max(12, Math.round(17 * sc));
        const p1Total = Math.round(boids.p1_food + boids.p1_skins);
        const p2Total = Math.round(boids.p2_food + boids.p2_skins);
        const rem = Math.ceil(boids.remaining_secs);
        const mm = String(Math.floor(rem / 60)).padStart(2, "0");
        const ss = String(rem % 60).padStart(2, "0");

        ctx.save();
        ctx.font = `bold ${fontSize}px system-ui, sans-serif`;
        ctx.textBaseline = "middle";

        // Score Joueur 1 (gauche)
        const t1 = `Joueur 1 : ${p1Total} pts (🐟 ${Math.round(boids.p1_food)} • 🐇 ${Math.round(boids.p1_skins)})`;
        const w1 = ctx.measureText(t1).width + 22;
        const yTop = rect.y + 12 * sc;
        this._pill(ctx, rect.x + 12 * sc, yTop, w1, fontSize + 14, "rgba(10,16,24,0.8)", "#38bdf8");
        ctx.fillStyle = "#fff";
        ctx.textAlign = "left";
        ctx.fillText(t1, rect.x + 23 * sc, yTop + (fontSize + 14) * 0.5);

        // Score Joueur 2 (droite)
        const t2 = `Joueur 2 : ${p2Total} pts (🐟 ${Math.round(boids.p2_food)} • 🐇 ${Math.round(boids.p2_skins)})`;
        const w2 = ctx.measureText(t2).width + 22;
        this._pill(ctx, rect.x + rect.w - w2 - 12 * sc, yTop, w2, fontSize + 14, "rgba(10,16,24,0.8)", "#f59e0b");
        ctx.fillStyle = "#fff";
        ctx.textAlign = "left";
        ctx.fillText(t2, rect.x + rect.w - w2 - 1 * sc, yTop + (fontSize + 14) * 0.5);

        // Chrono au centre
        const tc = `${mm}:${ss}`;
        const wc = ctx.measureText(tc).width + 24;
        this._pill(ctx, rect.x + (rect.w - wc) * 0.5, yTop, wc, fontSize + 14, "rgba(10,16,24,0.88)", "#ffffff");
        ctx.fillStyle = rem <= 15 ? "#f87171" : "#ffffff";
        ctx.textAlign = "center";
        ctx.fillText(tc, rect.x + rect.w * 0.5, yTop + (fontSize + 14) * 0.5);

        // Bannière de victoire en fin de partie
        if (boids.finished) {
            const winner =
                p1Total > p2Total
                    ? "🏆 Victoire Joueur 1 !"
                    : p2Total > p1Total
                    ? "🏆 Victoire Joueur 2 !"
                    : "🤝 Égalité parfaite !";
            const big = Math.max(20, Math.round(34 * sc));
            ctx.font = `bold ${big}px system-ui, sans-serif`;
            const bw = ctx.measureText(winner).width + 60;
            const bh = big + 36;
            const bx = rect.x + (rect.w - bw) * 0.5;
            const by = rect.y + (rect.h - bh) * 0.5;
            this._pill(ctx, bx, by, bw, bh, "rgba(10,16,24,0.92)", "#facc15");
            ctx.fillStyle = "#facc15";
            ctx.textAlign = "center";
            ctx.fillText(winner, rect.x + rect.w * 0.5, by + bh * 0.5);
        }
        ctx.restore();
    }

    // =========================================================================
    // JEU 3 : Façonne une Île (style Magic-Sand-old MapGameController)
    // =========================================================================
    _drawIslandGame(ctx, w, h, s, isl) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;

        // 1. Carte d'écart colorée (vert = bien placé, rouge = creuser, jaune = ajouter)
        if (isl.show_diff && isl.diff && isl.diff.length === isl.grid_w * isl.grid_h) {
            if (this.diffCanvas.width !== isl.grid_w || this.diffCanvas.height !== isl.grid_h) {
                this.diffCanvas.width = isl.grid_w;
                this.diffCanvas.height = isl.grid_h;
            }
            const img = this.diffCtx.createImageData(isl.grid_w, isl.grid_h);
            const dst = img.data;
            for (let i = 0; i < isl.diff.length; i++) {
                const code = isl.diff.charCodeAt(i) - 48;
                const j = i * 4;
                if (code === 1) {
                    // Bien placé : vert translucide
                    dst[j] = 34; dst[j + 1] = 211; dst[j + 2] = 94; dst[j + 3] = 105;
                } else if (code === 2) {
                    // Trop de sable : rouge
                    dst[j] = 239; dst[j + 1] = 68; dst[j + 2] = 68; dst[j + 3] = 125;
                } else if (code === 3) {
                    // Manque de sable : jaune vif
                    dst[j] = 250; dst[j + 1] = 204; dst[j + 2] = 21; dst[j + 3] = 125;
                } else {
                    dst[j + 3] = 0;
                }
            }
            this.diffCtx.putImageData(img, 0, 0);
            this._drawMappedCanvas(ctx, this.diffCanvas, s, w, h, 0.9);
        }

        // 2. Contour net de l'île cible directement sur le sable
        if (isl.contour && isl.contour.length > 0 && isl.phase !== "build_base") {
            ctx.save();
            ctx.fillStyle = "#ffffff";
            const dotR = Math.max(1.8, 2.8 * sc);
            for (const pt of isl.contour) {
                const [px, py] = this.mapPoint(pt[0], pt[1], s, w, h);
                ctx.fillRect(px - dotR * 0.5, py - dotR * 0.5, dotR, dotR);
            }
            ctx.restore();
        }

        // 3. Bandeau d'instruction, score DICE et record
        const fontSize = Math.max(13, Math.round(18 * sc));
        ctx.save();
        ctx.font = `bold ${fontSize}px system-ui, sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";

        const timerTxt =
            isl.phase === "free" || isl.phase === "final"
                ? ""
                : ` • ⏱ ${Math.ceil(isl.remaining_secs)} s`;
        const topText = `${isl.prompt}${timerTxt}`;
        const tw = Math.min(rect.w - 20, ctx.measureText(topText).width + 30);
        const bx = rect.x + (rect.w - tw) * 0.5;
        const by = rect.y + 12 * sc;
        this._pill(ctx, bx, by, tw, fontSize + 16, "rgba(10,16,24,0.85)", "#facc15");
        ctx.fillStyle = "#ffffff";
        ctx.fillText(topText, rect.x + rect.w * 0.5, by + (fontSize + 16) * 0.5);

        // Barre de score en bas (avec angle de rotation aligné)
        const ang = typeof isl.angle_deg === "number" ? isl.angle_deg : 0;
        const angTxt = ang >= 0 ? `+${ang}°` : `${ang}°`;
        const scoreText = `Score : ${isl.score.toFixed(0)} %   •   ∠ ${angTxt}   •   Record (${isl.island_name}) : ${isl.high_score.toFixed(0)} %`;
        const sw = ctx.measureText(scoreText).width + 32;
        const sbx = rect.x + (rect.w - sw) * 0.5;
        const sby = rect.y + rect.h - (fontSize + 28);
        this._pill(ctx, sbx, sby, sw, fontSize + 16, "rgba(10,16,24,0.85)", "#22c55e");
        ctx.fillStyle = "#86efac";
        ctx.fillText(scoreText, rect.x + rect.w * 0.5, sby + (fontSize + 16) * 0.5);

        ctx.restore();
    }

    // =========================================================================
    // THÈME « MONDE VIVANT » : champs, routes courbes, ponts, ports, forêts,
    // palmiers, éoliennes, villages, trafic, voiliers & oiseaux
    // =========================================================================
    _drawLivingWorld(ctx, w, h, s, lw, nowSec) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;

        // 0. Champs agricoles autour des villages de plaine
        if (lw.fields && lw.fields.length > 0) {
            const fills = ["rgba(217, 179, 72, 0.58)", "rgba(132, 184, 72, 0.54)", "rgba(161, 118, 68, 0.48)"];
            const lines = ["rgba(161, 120, 28, 0.42)", "rgba(77, 124, 38, 0.36)", "rgba(108, 72, 34, 0.38)"];
            ctx.save();
            for (const f of lw.fields) {
                const [fx, fy] = this.mapPoint(f[0], f[1], s, w, h);
                const ang = this.mapAngle(f[2], s);
                const kind = f[3] % 3;
                const fw = 22 * sc;
                const fh = 14 * sc;

                ctx.save();
                ctx.translate(fx, fy);
                ctx.rotate(ang);
                ctx.fillStyle = fills[kind];
                ctx.beginPath();
                ctx.roundRect(-fw * 0.5, -fh * 0.5, fw, fh, 2.5 * sc);
                ctx.fill();

                // Sillons agricoles parallèles
                ctx.strokeStyle = lines[kind];
                ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                for (let sy = -fh * 0.36; sy <= fh * 0.36; sy += 3.2 * sc) {
                    ctx.beginPath();
                    ctx.moveTo(-fw * 0.44, sy);
                    ctx.lineTo(fw * 0.44, sy);
                    ctx.stroke();
                }
                ctx.restore();
            }
            ctx.restore();
        }

        // 1. Routes courbes & Ponts courts
        if (lw.roads && lw.roads.length > 0) {
            ctx.save();
            ctx.lineCap = "round";
            ctx.lineJoin = "round";
            for (const road of lw.roads) {
                if (road.length < 2) continue;
                const pts = road.map((p) => {
                    const [px, py] = this.mapPoint(p[0], p[1], s, w, h);
                    return [px, py, p[2] === 1];
                });

                ctx.beginPath();
                ctx.moveTo(pts[0][0], pts[0][1]);
                for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i][0], pts[i][1]);
                ctx.strokeStyle = "rgba(214, 211, 200, 0.65)";
                ctx.lineWidth = Math.max(3.6, 6.8 * sc);
                ctx.stroke();

                ctx.strokeStyle = "#334155";
                ctx.lineWidth = Math.max(2.3, 4.8 * sc);
                ctx.stroke();

                ctx.save();
                ctx.setLineDash([4.2 * sc, 5.2 * sc]);
                ctx.strokeStyle = "rgba(248, 250, 252, 0.72)";
                ctx.lineWidth = Math.max(0.7, 1.0 * sc);
                ctx.stroke();
                ctx.restore();

                // Segments de ponts (tablier bois + rambardes)
                for (let i = 1; i < pts.length; i++) {
                    if (!pts[i][2] && !pts[i - 1][2]) continue;
                    ctx.beginPath();
                    ctx.moveTo(pts[i - 1][0], pts[i - 1][1]);
                    ctx.lineTo(pts[i][0], pts[i][1]);
                    ctx.strokeStyle = "#f5e6c8";
                    ctx.lineWidth = Math.max(5.2, 8.6 * sc);
                    ctx.stroke();
                    ctx.strokeStyle = "#92400e";
                    ctx.lineWidth = Math.max(3.4, 5.8 * sc);
                    ctx.stroke();
                }
            }
            ctx.restore();
        }

        // 2. Forêts diversifiées (feuillus, sapins étoilés, palmiers côtiers)
        if (lw.trees && lw.trees.length > 0) {
            ctx.save();
            for (let idx = 0; idx < lw.trees.length; idx++) {
                const t = lw.trees[idx];
                const [tx, ty] = this.mapPoint(t[0], t[1], s, w, h);
                const r = (3.2 + t[2] * 2.5) * sc;
                const kind = t[3] || 0;

                if (kind === 2) {
                    // Palmier sur plage (6 palmes vert vif)
                    ctx.strokeStyle = "#15803d";
                    ctx.lineWidth = Math.max(1.2, 1.8 * sc);
                    ctx.lineCap = "round";
                    const sway = Math.sin(nowSec * 1.8 + idx) * 0.08;
                    for (let k = 0; k < 6; k++) {
                        const a = (k / 6) * Math.PI * 2 + sway;
                        ctx.beginPath();
                        ctx.moveTo(tx, ty);
                        ctx.lineTo(tx + Math.cos(a) * r * 1.35, ty + Math.sin(a) * r * 1.35);
                        ctx.stroke();
                    }
                    ctx.fillStyle = "#854d0e";
                    ctx.beginPath();
                    ctx.arc(tx, ty, r * 0.28, 0, Math.PI * 2);
                    ctx.fill();
                } else if (kind === 1) {
                    // Sapin de montagne (silhouette étoilée à 6 branches)
                    ctx.fillStyle = "rgba(8, 20, 12, 0.34)";
                    ctx.beginPath();
                    ctx.arc(tx + r * 0.3, ty + r * 0.34, r * 0.92, 0, Math.PI * 2);
                    ctx.fill();

                    ctx.fillStyle = "#14532d";
                    ctx.beginPath();
                    for (let k = 0; k < 12; k++) {
                        const a = (k / 12) * Math.PI * 2 + (idx % 5) * 0.2;
                        const rr = k % 2 === 0 ? r * 1.18 : r * 0.56;
                        const px = tx + Math.cos(a) * rr;
                        const py = ty + Math.sin(a) * rr;
                        if (k === 0) ctx.moveTo(px, py);
                        else ctx.lineTo(px, py);
                    }
                    ctx.closePath();
                    ctx.fill();

                    ctx.fillStyle = "#22c55e";
                    ctx.beginPath();
                    ctx.arc(tx - r * 0.14, ty - r * 0.14, r * 0.35, 0, Math.PI * 2);
                    ctx.fill();
                } else {
                    // Feuillu organique (double houppier aux nuances variées)
                    const shade = idx % 3;
                    const baseCol = shade === 0 ? "#2f855a" : shade === 1 ? "#3f8f4b" : "#4d7c0f";
                    const hiCol = shade === 0 ? "#65a30d" : shade === 1 ? "#84cc16" : "#a3b833";

                    ctx.fillStyle = "rgba(10, 22, 12, 0.30)";
                    ctx.beginPath();
                    ctx.arc(tx + r * 0.3, ty + r * 0.35, r * 0.95, 0, Math.PI * 2);
                    ctx.fill();

                    ctx.fillStyle = baseCol;
                    ctx.beginPath();
                    ctx.arc(tx, ty, r, 0, Math.PI * 2);
                    ctx.arc(tx + r * 0.35, ty - r * 0.2, r * 0.65, 0, Math.PI * 2);
                    ctx.fill();

                    ctx.fillStyle = hiCol;
                    ctx.beginPath();
                    ctx.arc(tx - r * 0.2, ty - r * 0.22, r * 0.58, 0, Math.PI * 2);
                    ctx.fill();
                }
            }
            ctx.restore();
        }

        // 3. Villages (plaine, port côtier avec ponton, ou hameau alpin)
        if (lw.villages && lw.villages.length > 0) {
            const plainRoofs = ["#dc2626", "#c2410c", "#b45309", "#991b1b", "#d97706"];
            const alpineRoofs = ["#475569", "#334155", "#64748b", "#78350f"];
            ctx.save();
            for (let vi = 0; vi < lw.villages.length; vi++) {
                const v = lw.villages[vi];
                const [vx, vy] = this.mapPoint(v[0], v[1], s, w, h);
                const count = v[2] || 5;
                const seed = v[3] || 1;
                const kind = v[4] || 0;
                const dockAng = this.mapAngle(v[5] || 0, s);

                // Ponton en bois si village côtier
                if (kind === 1) {
                    ctx.save();
                    ctx.translate(vx, vy);
                    ctx.rotate(dockAng);
                    ctx.fillStyle = "#92400e";
                    ctx.strokeStyle = "#fde68a";
                    ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                    ctx.fillRect(8 * sc, -2.2 * sc, 17 * sc, 4.4 * sc);
                    ctx.strokeRect(8 * sc, -2.2 * sc, 17 * sc, 4.4 * sc);
                    // Petite barque amarrée au ponton
                    ctx.fillStyle = "#f8fafc";
                    ctx.beginPath();
                    ctx.ellipse(21 * sc, 4.6 * sc, 3.6 * sc, 1.5 * sc, 0.15, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.restore();
                }

                // Place centrale pavée
                ctx.fillStyle = "rgba(226, 222, 210, 0.62)";
                ctx.beginPath();
                ctx.arc(vx, vy, 9.2 * sc, 0, Math.PI * 2);
                ctx.fill();

                const palette = kind === 2 ? alpineRoofs : plainRoofs;
                for (let i = 0; i < count; i++) {
                    const ang = (i / count) * Math.PI * 2 + (seed % 7) * 0.4;
                    const dist = (i === 0 ? 3.5 : 10.2 + ((seed + i * 19) % 5) * 1.4) * sc;
                    const hx = vx + Math.cos(ang) * dist;
                    const hy = vy + Math.sin(ang) * dist;
                    const hw = (5.8 + ((seed + i * 7) % 3) * 1.2) * sc;
                    const hh = (4.4 + ((seed + i * 11) % 3) * 0.9) * sc;
                    const roof = palette[(seed + i) % palette.length];

                    ctx.save();
                    ctx.translate(hx, hy);
                    ctx.rotate(ang + Math.PI * 0.5);

                    ctx.fillStyle = "rgba(15, 23, 42, 0.42)";
                    ctx.fillRect(-hw * 0.5 + 1.4 * sc, -hh * 0.5 + 1.5 * sc, hw, hh);

                    ctx.fillStyle = roof;
                    ctx.fillRect(-hw * 0.5, -hh * 0.5, hw, hh);
                    ctx.strokeStyle = "rgba(255, 248, 235, 0.72)";
                    ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                    ctx.strokeRect(-hw * 0.5, -hh * 0.5, hw, hh);

                    ctx.beginPath();
                    ctx.moveTo(-hw * 0.48, 0);
                    ctx.lineTo(hw * 0.48, 0);
                    ctx.strokeStyle = "rgba(255, 255, 255, 0.55)";
                    ctx.stroke();

                    // Petit clocher sur la maison centrale du plus grand village
                    if (vi === 0 && i === 0) {
                        ctx.fillStyle = "#f8fafc";
                        ctx.beginPath();
                        ctx.arc(0, 0, 2.0 * sc, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.strokeStyle = "#334155";
                        ctx.stroke();
                    }
                    ctx.restore();
                }
            }
            ctx.restore();
        }

        // 4. Éoliennes animées sur les crêtes ventées
        if (lw.windmills && lw.windmills.length > 0) {
            ctx.save();
            for (let i = 0; i < lw.windmills.length; i++) {
                const [wx, wy] = this.mapPoint(lw.windmills[i][0], lw.windmills[i][1], s, w, h);
                const rot = nowSec * 2.4 + i * 1.1;
                const blade = 9.5 * sc;

                // Ombre au sol
                ctx.fillStyle = "rgba(15, 23, 42, 0.28)";
                ctx.beginPath();
                ctx.ellipse(wx + 3.5 * sc, wy + 3.5 * sc, 4.5 * sc, 2.2 * sc, 0.4, 0, Math.PI * 2);
                ctx.fill();

                // 3 pales blanches tournantes
                ctx.strokeStyle = "#ffffff";
                ctx.lineWidth = Math.max(1.3, 1.9 * sc);
                ctx.lineCap = "round";
                for (let b = 0; b < 3; b++) {
                    const a = rot + (b * Math.PI * 2) / 3;
                    ctx.beginPath();
                    ctx.moveTo(wx, wy);
                    ctx.lineTo(wx + Math.cos(a) * blade, wy + Math.sin(a) * blade);
                    ctx.stroke();
                }
                ctx.fillStyle = "#e2e8f0";
                ctx.strokeStyle = "#475569";
                ctx.lineWidth = Math.max(0.8, 1.0 * sc);
                ctx.beginPath();
                ctx.arc(wx, wy, 2.2 * sc, 0, Math.PI * 2);
                ctx.fill();
                ctx.stroke();
            }
            ctx.restore();
        }

        // 5. Trafic routier (voitures & petits camions/bus)
        if (lw.cars && lw.cars.length > 0) {
            const carColors = ["#ef4444", "#facc15", "#38bdf8", "#f8fafc", "#22c55e"];
            ctx.save();
            for (const c of lw.cars) {
                const [cx, cy] = this.mapPoint(c[0], c[1], s, w, h);
                const angle = this.mapAngle(c[2], s);
                const col = carColors[c[3] % carColors.length];
                const isTruck = c[4] === 1;
                const len = (isTruck ? 8.8 : 6.0) * sc;
                const wid = (isTruck ? 3.6 : 3.0) * sc;

                ctx.save();
                ctx.translate(cx, cy);
                ctx.rotate(angle);

                ctx.fillStyle = "rgba(254, 249, 195, 0.30)";
                ctx.beginPath();
                ctx.moveTo(len * 0.5, -wid * 0.35);
                ctx.lineTo(len * 1.35, -wid * 0.72);
                ctx.lineTo(len * 1.35, wid * 0.72);
                ctx.lineTo(len * 0.5, wid * 0.35);
                ctx.closePath();
                ctx.fill();

                ctx.fillStyle = isTruck ? "#f8fafc" : col;
                ctx.strokeStyle = "#0f172a";
                ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                ctx.beginPath();
                ctx.roundRect(-len * 0.5, -wid * 0.5, len, wid, 1.1 * sc);
                ctx.fill();
                ctx.stroke();

                if (isTruck) {
                    // Cabine colorée à l'avant du camion
                    ctx.fillStyle = col;
                    ctx.fillRect(len * 0.14, -wid * 0.45, len * 0.34, wid * 0.9);
                } else {
                    ctx.fillStyle = "#1e293b";
                    ctx.fillRect(0.2 * sc, -wid * 0.36, len * 0.24, wid * 0.72);
                }

                ctx.fillStyle = "#ff2222";
                ctx.fillRect(-len * 0.52, -wid * 0.38, 0.9 * sc, wid * 0.25);
                ctx.fillRect(-len * 0.52, wid * 0.13, 0.9 * sc, wid * 0.25);

                ctx.restore();
            }
            ctx.restore();
        }

        // 6. Voiliers / Bateaux sur la mer et les grands lacs
        if (lw.boats && lw.boats.length > 0) {
            const sailTints = ["#ffffff", "#fef08a", "#bae6fd", "#fecaca"];
            ctx.save();
            for (const b of lw.boats) {
                const [bx, by] = this.mapPoint(b[0], b[1], s, w, h);
                const angle = this.mapAngle(b[2], s);
                const sailCol = sailTints[b[3] % sailTints.length];
                const bl = 8.5 * sc;
                const bw = 3.6 * sc;

                ctx.save();
                ctx.translate(bx, by);
                ctx.rotate(angle);

                ctx.strokeStyle = "rgba(224, 242, 254, 0.55)";
                ctx.lineWidth = Math.max(1, 1.4 * sc);
                ctx.beginPath();
                ctx.moveTo(-bl * 0.5, 0);
                ctx.lineTo(-bl * 1.9, -bw * 1.05);
                ctx.moveTo(-bl * 0.5, 0);
                ctx.lineTo(-bl * 1.9, bw * 1.05);
                ctx.stroke();

                ctx.fillStyle = "#7c2d12";
                ctx.strokeStyle = "#f8fafc";
                ctx.lineWidth = Math.max(0.8, 1.0 * sc);
                ctx.beginPath();
                ctx.moveTo(bl * 0.65, 0);
                ctx.quadraticCurveTo(0, -bw * 0.65, -bl * 0.55, -bw * 0.42);
                ctx.lineTo(-bl * 0.55, bw * 0.42);
                ctx.quadraticCurveTo(0, bw * 0.65, bl * 0.65, 0);
                ctx.closePath();
                ctx.fill();
                ctx.stroke();

                const sway = Math.sin(nowSec * 2.5 + bx * 0.05) * 0.8 * sc;
                ctx.fillStyle = sailCol;
                ctx.beginPath();
                ctx.moveTo(bl * 0.15, -bw * 0.1);
                ctx.quadraticCurveTo(-bl * 0.15, -bw * 1.2 + sway, -bl * 0.35, bw * 0.7);
                ctx.closePath();
                ctx.fill();

                ctx.restore();
            }
            ctx.restore();
        }

        // 7. Oiseaux planant au-dessus du relief
        if (lw.birds && lw.birds.length > 0) {
            ctx.save();
            ctx.lineCap = "round";
            for (let i = 0; i < lw.birds.length; i++) {
                const [bx, by] = this.mapPoint(lw.birds[i][0], lw.birds[i][1], s, w, h);
                const angle = this.mapAngle(lw.birds[i][2], s);
                const flap = Math.sin(nowSec * 7.5 + i * 1.7) * 2.2 * sc;
                const span = 5.2 * sc;

                // Petite ombre au sol
                ctx.strokeStyle = "rgba(15, 23, 42, 0.22)";
                ctx.lineWidth = Math.max(1, 1.3 * sc);
                ctx.save();
                ctx.translate(bx + 7 * sc, by + 9 * sc);
                ctx.rotate(angle);
                ctx.beginPath();
                ctx.moveTo(-2 * sc, -span);
                ctx.quadraticCurveTo(1 * sc, 0, -2 * sc, span);
                ctx.stroke();
                ctx.restore();

                // Oiseau blanc
                ctx.save();
                ctx.translate(bx, by);
                ctx.rotate(angle);
                ctx.strokeStyle = "rgba(255, 255, 255, 0.92)";
                ctx.lineWidth = Math.max(1.2, 1.6 * sc);
                ctx.beginPath();
                ctx.moveTo(-2.2 * sc, -span + flap * 0.35);
                ctx.quadraticCurveTo(1.6 * sc, -span * 0.35, 2.0 * sc, 0);
                ctx.quadraticCurveTo(1.6 * sc, span * 0.35, -2.2 * sc, span - flap * 0.35);
                ctx.stroke();
                ctx.restore();
            }
            ctx.restore();
        }
    }

    // =========================================================================
    // ADDON PLUIE & RIVIÈRES : Nuages météo mobiles, nuages sous la main & sources
    // =========================================================================
    _drawWaterExtras(ctx, w, h, s, water, nowSec) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;

        // 1. Sources de montagne (anneaux d'eau pulsants)
        if (water.springs && water.springs.length > 0) {
            ctx.save();
            for (const sp of water.springs) {
                const [sx, sy] = this.mapPoint(sp[0], sp[1], s, w, h);
                const phase = (nowSec * 1.3) % 1.0;
                ctx.beginPath();
                ctx.arc(sx, sy, (4.5 + phase * 13) * sc, 0, Math.PI * 2);
                ctx.strokeStyle = `rgba(186, 230, 253, ${(1 - phase) * 0.85})`;
                ctx.lineWidth = Math.max(1.4, 2.0 * sc);
                ctx.stroke();

                ctx.beginPath();
                ctx.arc(sx, sy, 4.0 * sc, 0, Math.PI * 2);
                ctx.fillStyle = "#38bdf8";
                ctx.fill();
                ctx.strokeStyle = "#ffffff";
                ctx.lineWidth = Math.max(1.1, 1.5 * sc);
                ctx.stroke();
            }
            ctx.restore();
        }

        // 2. Nuages météo mobiles (se chargent sur mer, pleuvent sur les reliefs)
        if (water.weather_clouds && water.weather_clouds.length > 0) {
            for (let i = 0; i < water.weather_clouds.length; i++) {
                const wc = water.weather_clouds[i];
                const [cx, cy] = this.mapPoint(wc[0], wc[1], s, w, h);
                const r = Math.max(16, wc[2] * rect.w * 0.42);
                const moisture = wc[3];
                const raining = wc[4] === 1;
                this._drawSoftCloud(ctx, cx, cy, r, moisture, raining, nowSec + i * 1.7, sc);
            }
        }

        // 3. Nuages sous la main (Kinect réelle uniquement)
        if (water.clouds && water.clouds.length > 0) {
            for (let i = 0; i < water.clouds.length; i++) {
                const cl = water.clouds[i];
                const [cx, cy] = this.mapPoint(cl[0], cl[1], s, w, h);
                this._drawSoftCloud(ctx, cx, cy, 24 * sc, 0.9, true, nowSec + i * 2.3, sc);
            }
        }
    }

    /** Dessine un nuage moelleux uni (avec ombre douce + pluie animée uniquement s'il pleut). */
    _drawSoftCloud(ctx, cx, cy, r, moisture, raining, t, sc) {
        const bob = Math.sin(t * 2.4) * 2.0 * sc;
        ctx.save();

        // Fines gouttes de pluie animées sous le nuage s'il pleut
        if (raining) {
            ctx.strokeStyle = "rgba(147, 197, 253, 0.85)";
            ctx.lineWidth = Math.max(1.2, 1.7 * sc);
            ctx.lineCap = "round";
            for (let i = 0; i < 7; i++) {
                const phase = (t * 2.8 + i * 0.19) % 1.0;
                const dx = (i - 3) * (r * 0.28);
                const dy = r * 0.25 + phase * r * 1.05;
                ctx.beginPath();
                ctx.moveTo(cx + dx, cy + dy);
                ctx.lineTo(cx + dx - 1.6 * sc, cy + dy + 5.5 * sc);
                ctx.stroke();
            }
        }

        // Ombre douce au sol
        ctx.fillStyle = "rgba(15, 23, 42, 0.18)";
        ctx.beginPath();
        ctx.ellipse(cx + r * 0.18, cy + r * 0.58, r * 1.15, r * 0.42, 0, 0, Math.PI * 2);
        ctx.fill();

        // Couleur du nuage selon son humidité : blanc pur (sec) → gris-bleu doux (chargé de pluie)
        const shade = Math.round(250 - moisture * 52);
        const blue = Math.round(255 - moisture * 28);
        ctx.fillStyle = `rgba(${shade}, ${shade + 3}, ${blue}, 0.86)`;

        // Silhouette moelleuse unie (sans traits intérieurs qui se croisent !)
        ctx.beginPath();
        ctx.arc(cx - r * 0.68, cy + bob + r * 0.08, r * 0.52, 0, Math.PI * 2);
        ctx.arc(cx - r * 0.22, cy + bob - r * 0.18, r * 0.68, 0, Math.PI * 2);
        ctx.arc(cx + r * 0.34, cy + bob - r * 0.10, r * 0.60, 0, Math.PI * 2);
        ctx.arc(cx + r * 0.74, cy + bob + r * 0.12, r * 0.46, 0, Math.PI * 2);
        ctx.fill();

        // Reflet lumineux supérieur
        ctx.fillStyle = "rgba(255, 255, 255, 0.42)";
        ctx.beginPath();
        ctx.arc(cx - r * 0.26, cy + bob - r * 0.32, r * 0.42, 0, Math.PI * 2);
        ctx.arc(cx + r * 0.26, cy + bob - r * 0.24, r * 0.35, 0, Math.PI * 2);
        ctx.fill();

        ctx.restore();
    }

    _pill(ctx, x, y, w, h, fill, stroke) {
        const r = Math.min(10, h * 0.5);
        ctx.beginPath();
        ctx.roundRect(x, y, w, h, r);
        ctx.fillStyle = fill;
        ctx.fill();
        ctx.strokeStyle = stroke;
        ctx.lineWidth = 2;
        ctx.stroke();
    }
}
