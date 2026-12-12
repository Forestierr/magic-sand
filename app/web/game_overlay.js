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

        // Offscreen canvas pour la grille d'eau (120x90)
        this.waterCanvas = document.createElement("canvas");
        this.waterCanvas.width = 120;
        this.waterCanvas.height = 90;
        this.waterCtx = this.waterCanvas.getContext("2d");
        this.hasWater = false;

        // Offscreen canvas pour la carte d'écart d'île (96x72)
        this.diffCanvas = document.createElement("canvas");
        this.diffCanvas.width = 96;
        this.diffCanvas.height = 72;
        this.diffCtx = this.diffCanvas.getContext("2d");
    }

    setGameState(msg) {
        this.gameState = msg;
        if (msg && msg.water && !msg.water.enabled) {
            this.hasWater = false;
        }
    }

    updateWaterBytes(w, h, bytes) {
        if (this.waterCanvas.width !== w || this.waterCanvas.height !== h) {
            this.waterCanvas.width = w;
            this.waterCanvas.height = h;
        }
        const img = this.waterCtx.createImageData(w, h);
        const dst = img.data;
        let any = false;
        const t = performance.now() * 0.004;

        for (let i = 0; i < bytes.length; i++) {
            const v = bytes[i];
            const j = i * 4;
            if (v < 4) {
                dst[j + 3] = 0;
                continue;
            }
            any = true;
            const norm = v / 255.0;
            const shimmer = Math.sin(t + (i % w) * 0.25 + Math.floor(i / w) * 0.2) * 14;
            // Eau peu profonde = cyan lumineux / écume, eau profonde = bleu vif
            dst[j] = Math.max(0, Math.min(255, Math.round(28 + (1 - norm) * 110 + shimmer)));
            dst[j + 1] = Math.max(0, Math.min(255, Math.round(145 + (1 - norm) * 85 + shimmer)));
            dst[j + 2] = 255;
            dst[j + 3] = Math.round(90 + norm * 145);
        }
        this.waterCtx.putImageData(img, 0, 0);
        this.hasWater = any;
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

    /** Ajuste l'orientation d'un animal si flip_x / flip_y est activé sur le projecteur. */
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
        // Ne dessine pas les jeux sur l'écran noir (pause) ou blanc (setup) ou cibles auto
        if (this.isProjector && settings.projector_mode !== "topo") return;

        const nowSec = performance.now() * 0.001;

        // 1. Addon Pluie & Eau dynamique
        if (this.hasWater && this.gameState.water && this.gameState.water.enabled) {
            this._drawMappedCanvas(ctx, this.waterCanvas, settings, w, h, 0.88);
        }

        // 2. Jeu actif
        const kind = this.gameState.kind;
        if ((kind === "mothers" || kind === "sandimals_2p") && this.gameState.boids) {
            this._drawBoidsGame(ctx, w, h, settings, this.gameState.boids, nowSec);
        } else if (kind === "island" && this.gameState.island) {
            this._drawIslandGame(ctx, w, h, settings, this.gameState.island);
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

        // Barre de score en bas
        const scoreText = `Score : ${isl.score.toFixed(0)} %   •   Record (${isl.island_name}) : ${isl.high_score.toFixed(0)} %`;
        const sw = ctx.measureText(scoreText).width + 32;
        const sbx = rect.x + (rect.w - sw) * 0.5;
        const sby = rect.y + rect.h - (fontSize + 28);
        this._pill(ctx, sbx, sby, sw, fontSize + 16, "rgba(10,16,24,0.85)", "#22c55e");
        ctx.fillStyle = "#86efac";
        ctx.fillText(scoreText, rect.x + rect.w * 0.5, sby + (fontSize + 16) * 0.5);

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
