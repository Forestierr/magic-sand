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

        // 4. Pions tangibles ArUco (villages, ports/phares, sources, nuages, girouette)
        if (this.gameState.markers && this.gameState.markers.length > 0) {
            this._drawArucoMarkers(ctx, w, h, settings, this.gameState.markers, nowSec);
        }

        // 5. Ligne de coupe topographique 2D (A -> B) projetée sur le sable si activée
        if (this.isProjector && this.gameState.profile && this.gameState.profile.length === 4) {
            this._drawProfileLine(ctx, w, h, settings, this.gameState.profile);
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
        const t1 = `Joueur 1 : ${p1Total} pts (${Math.round(boids.p1_food)} pois. • ${Math.round(boids.p1_skins)} lap.)`;
        const w1 = ctx.measureText(t1).width + 22;
        const yTop = rect.y + 12 * sc;
        this._pill(ctx, rect.x + 12 * sc, yTop, w1, fontSize + 14, "rgba(10,16,24,0.8)", "#38bdf8");
        ctx.fillStyle = "#fff";
        ctx.textAlign = "left";
        ctx.fillText(t1, rect.x + 23 * sc, yTop + (fontSize + 14) * 0.5);

        // Score Joueur 2 (droite)
        const t2 = `Joueur 2 : ${p2Total} pts (${Math.round(boids.p2_food)} pois. • ${Math.round(boids.p2_skins)} lap.)`;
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
                    ? "Victoire Joueur 1"
                    : p2Total > p1Total
                    ? "Victoire Joueur 2"
                    : "Égalité parfaite";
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
    // THÈME « MONDE VIVANT » : écume côtière, champs & troupeaux, voie ferrée &
    // petit train articulé, routes/ponts/crues, villages organiques évolutifs,
    // ferries maritimes, éoliennes, trafic intelligent & secours, voiliers, oiseaux
    // =========================================================================
    _drawLivingWorld(ctx, w, h, s, lw, nowSec) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;
        const windAng = this.mapAngle(
            typeof this.gameState?.water?.wind_angle === "number" ? this.gameState.water.wind_angle : 0.25,
            s
        );

        // 0a. Écume côtière animée le long du rivage
        if (lw.foam && lw.foam.length > 0) {
            ctx.save();
            ctx.lineCap = "round";
            for (let i = 0; i < lw.foam.length; i++) {
                const [fx, fy] = this.mapPoint(lw.foam[i][0], lw.foam[i][1], s, w, h);
                const tang = this.mapAngle(lw.foam[i][2], s);
                const wave = Math.sin(nowSec * 2.3 + i * 0.9);
                const nx = -Math.sin(tang);
                const ny = Math.cos(tang);
                const shift = wave * 1.8 * sc;
                const half = (5.2 + wave * 1.0) * sc;
                const alpha = 0.24 + (wave * 0.5 + 0.5) * 0.30;

                ctx.strokeStyle = `rgba(240, 249, 255, ${alpha.toFixed(2)})`;
                ctx.lineWidth = Math.max(1.0, 1.8 * sc);
                ctx.beginPath();
                ctx.moveTo(fx + nx * shift - Math.cos(tang) * half, fy + ny * shift - Math.sin(tang) * half);
                ctx.lineTo(fx + nx * shift + Math.cos(tang) * half, fy + ny * shift + Math.sin(tang) * half);
                ctx.stroke();
            }
            ctx.restore();
        }

        // 0b. Couloirs maritimes en pointillés des ferries
        if (lw.ferries && lw.ferries.length > 0) {
            ctx.save();
            ctx.setLineDash([4.5 * sc, 5.5 * sc]);
            ctx.strokeStyle = "rgba(186, 230, 253, 0.55)";
            ctx.lineWidth = Math.max(1.0, 1.5 * sc);
            for (const f of lw.ferries) {
                if (!f.p || f.p.length < 2) continue;
                ctx.beginPath();
                const [x0, y0] = this.mapPoint(f.p[0][0], f.p[0][1], s, w, h);
                ctx.moveTo(x0, y0);
                for (let i = 1; i < f.p.length; i++) {
                    const [px, py] = this.mapPoint(f.p[i][0], f.p[i][1], s, w, h);
                    ctx.lineTo(px, py);
                }
                ctx.stroke();
            }
            ctx.restore();
        }

        // 0c. Champs agricoles autour des villages de plaine (avec bordure de haie)
        if (lw.fields && lw.fields.length > 0) {
            const fills = ["rgba(217, 179, 72, 0.58)", "rgba(125, 182, 72, 0.54)", "rgba(161, 118, 68, 0.48)"];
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
                ctx.strokeStyle = "rgba(54, 83, 20, 0.48)";
                ctx.lineWidth = Math.max(0.8, 1.1 * sc);
                ctx.beginPath();
                ctx.roundRect(-fw * 0.5, -fh * 0.5, fw, fh, 2.5 * sc);
                ctx.fill();
                ctx.stroke();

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

        // 0d. Troupeaux (moutons blancs / vaches brunes) dans les prairies
        if (lw.herds && lw.herds.length > 0) {
            ctx.save();
            for (let hi = 0; hi < lw.herds.length; hi++) {
                const hd = lw.herds[hi];
                const [hx, hy] = this.mapPoint(hd[0], hd[1], s, w, h);
                const isCow = hd[2] === 1;
                const seed = hd[3] || 1;
                const count = isCow ? 4 : 6;
                for (let k = 0; k < count; k++) {
                    const phase = nowSec * (isCow ? 0.45 : 0.72) + seed * 0.1 + k * 1.9;
                    const ox = Math.cos(phase) * (4.2 + (k % 3) * 1.8) * sc;
                    const oy = Math.sin(phase * 0.8 + k) * (3.2 + (k % 2) * 1.6) * sc;
                    const ax = hx + ox;
                    const ay = hy + oy;
                    if (isCow) {
                        ctx.fillStyle = k % 2 === 0 ? "#78350f" : "#f8fafc";
                        ctx.strokeStyle = "#292524";
                        ctx.lineWidth = Math.max(0.5, 0.7 * sc);
                        ctx.beginPath();
                        ctx.ellipse(ax, ay, 1.9 * sc, 1.25 * sc, phase, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.stroke();
                    } else {
                        ctx.fillStyle = "#f8fafc";
                        ctx.strokeStyle = "rgba(100, 116, 139, 0.55)";
                        ctx.lineWidth = Math.max(0.4, 0.6 * sc);
                        ctx.beginPath();
                        ctx.arc(ax, ay, 1.35 * sc, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.stroke();
                    }
                }
            }
            ctx.restore();
        }

        // 1a. Voie ferrée de vallée (ballast, traverses bois, double rail, viaducs en pierre)
        if (lw.rail && lw.rail.length >= 2) {
            ctx.save();
            ctx.lineCap = "round";
            ctx.lineJoin = "round";
            const rpts = lw.rail.map((p) => {
                const [px, py] = this.mapPoint(p[0], p[1], s, w, h);
                return [px, py, p[2] === 1];
            });

            // Ballast gris-brun
            ctx.beginPath();
            ctx.moveTo(rpts[0][0], rpts[0][1]);
            for (let i = 1; i < rpts.length; i++) ctx.lineTo(rpts[i][0], rpts[i][1]);
            ctx.strokeStyle = "rgba(120, 113, 108, 0.68)";
            ctx.lineWidth = Math.max(3.2, 5.6 * sc);
            ctx.stroke();

            // Viaducs en pierre claire au-dessus de l'eau
            for (let i = 1; i < rpts.length; i++) {
                if (!rpts[i][2] && !rpts[i - 1][2]) continue;
                ctx.beginPath();
                ctx.moveTo(rpts[i - 1][0], rpts[i - 1][1]);
                ctx.lineTo(rpts[i][0], rpts[i][1]);
                ctx.strokeStyle = "#e7e5e4";
                ctx.lineWidth = Math.max(5.0, 8.0 * sc);
                ctx.stroke();
                ctx.strokeStyle = "#57534e";
                ctx.lineWidth = Math.max(3.2, 5.4 * sc);
                ctx.stroke();
            }

            // Traverses perpendiculaires + rails métalliques
            const sleeperStep = Math.max(3.5, 4.6 * sc);
            const halfSleeper = Math.max(1.9, 2.7 * sc);
            const railOff = Math.max(0.9, 1.35 * sc);
            ctx.strokeStyle = "#44403c";
            ctx.lineWidth = Math.max(0.8, 1.15 * sc);
            let carry = 0;
            for (let i = 1; i < rpts.length; i++) {
                const x0 = rpts[i - 1][0];
                const y0 = rpts[i - 1][1];
                const x1 = rpts[i][0];
                const y1 = rpts[i][1];
                const dx = x1 - x0;
                const dy = y1 - y0;
                const len = Math.hypot(dx, dy);
                if (len < 0.5) continue;
                const nx = -dy / len;
                const ny = dx / len;
                for (let d = carry; d < len; d += sleeperStep) {
                    const t = d / len;
                    const sx = x0 + dx * t;
                    const sy = y0 + dy * t;
                    ctx.beginPath();
                    ctx.moveTo(sx - nx * halfSleeper, sy - ny * halfSleeper);
                    ctx.lineTo(sx + nx * halfSleeper, sy + ny * halfSleeper);
                    ctx.stroke();
                }
                carry = (sleeperStep - ((len - carry) % sleeperStep)) % sleeperStep;
            }

            // Deux rails parallèles
            ctx.strokeStyle = "#e2e8f0";
            ctx.lineWidth = Math.max(0.7, 1.0 * sc);
            for (const side of [-1, 1]) {
                ctx.beginPath();
                for (let i = 0; i < rpts.length; i++) {
                    const pPrev = rpts[Math.max(0, i - 1)];
                    const pNext = rpts[Math.min(rpts.length - 1, i + 1)];
                    const dx = pNext[0] - pPrev[0];
                    const dy = pNext[1] - pPrev[1];
                    const len = Math.hypot(dx, dy) || 1;
                    const rx = rpts[i][0] + (-dy / len) * railOff * side;
                    const ry = rpts[i][1] + (dx / len) * railOff * side;
                    if (i === 0) ctx.moveTo(rx, ry);
                    else ctx.lineTo(rx, ry);
                }
                ctx.stroke();
            }
            ctx.restore();
        }

        // 1b. Routes courbes, Cols de montagne (lacets), Ponts courts & Tronçons inondés
        if (lw.roads && lw.roads.length > 0) {
            ctx.save();
            ctx.lineCap = "round";
            ctx.lineJoin = "round";
            for (const road of lw.roads) {
                if (road.length < 2) continue;
                const pts = road.map((p) => {
                    const [px, py] = this.mapPoint(p[0], p[1], s, w, h);
                    return [px, py, p[2] === 1, p[3] === 1, p[4] || 0];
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

                // Cols de montagne (muret pierre en bord de lacets), ponts et tronçons inondés
                for (let i = 1; i < pts.length; i++) {
                    if ((pts[i][4] > 0 || pts[i - 1][4] > 0) && !pts[i][2] && !pts[i - 1][2]) {
                        ctx.beginPath();
                        ctx.moveTo(pts[i - 1][0], pts[i - 1][1]);
                        ctx.lineTo(pts[i][0], pts[i][1]);
                        ctx.strokeStyle = "rgba(231, 229, 228, 0.85)";
                        ctx.lineWidth = Math.max(4.4, 7.6 * sc);
                        ctx.stroke();
                        ctx.strokeStyle = "#475569";
                        ctx.lineWidth = Math.max(2.6, 5.0 * sc);
                        ctx.stroke();
                        ctx.save();
                        ctx.setLineDash([3.0 * sc, 3.6 * sc]);
                        ctx.strokeStyle = "#fde68a";
                        ctx.lineWidth = Math.max(0.7, 1.0 * sc);
                        ctx.stroke();
                        ctx.restore();
                    }
                    if (pts[i][2] || pts[i - 1][2]) {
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
                    if (pts[i][3] || pts[i - 1][3]) {
                        const pulse = 0.55 + 0.35 * Math.sin(nowSec * 5.0 + i);
                        ctx.beginPath();
                        ctx.moveTo(pts[i - 1][0], pts[i - 1][1]);
                        ctx.lineTo(pts[i][0], pts[i][1]);
                        ctx.strokeStyle = `rgba(56, 189, 248, ${pulse.toFixed(2)})`;
                        ctx.lineWidth = Math.max(4.0, 7.2 * sc);
                        ctx.stroke();
                    }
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

        // 3. Villages organiques alignés sur les routes : vrai contraste Hameau / Bourg / Grande Ville
        if (lw.villages && lw.villages.length > 0) {
            const plainRoofs = ["#dc2626", "#c2410c", "#b45309", "#991b1b", "#d97706"];
            const cityRoofs = ["#b91c1c", "#c2410c", "#475569", "#334155", "#9a3412", "#64748b"];
            const alpineRoofs = ["#475569", "#334155", "#64748b", "#78350f"];
            ctx.save();
            for (let vi = 0; vi < lw.villages.length; vi++) {
                const v = lw.villages[vi];
                const [vx, vy] = this.mapPoint(v[0], v[1], s, w, h);
                const count = v[2] || 5;
                const seed = v[3] || 1;
                const kind = v[4] || 0;
                const dockAng = this.mapAngle(v[5] || 0, s);
                const flooded = v[6] === 1;
                const tier = v[7] || 0; // 0=Hameau, 1=Bourg, 2=Grande Ville
                const roadAng = this.mapAngle(typeof v[8] === "number" ? v[8] : 0, s);

                // Infrastructures portuaires proportionnelles au rang (simple jetée -> quai -> grand port)
                if (kind === 1 || kind === 3) {
                    ctx.save();
                    ctx.translate(vx, vy);
                    ctx.rotate(dockAng);
                    if (tier >= 2 || kind === 3) {
                        // Grand quai en pierre + double ponton + entrepôt portuaire
                        ctx.fillStyle = "#cbd5e1";
                        ctx.strokeStyle = "#475569";
                        ctx.lineWidth = Math.max(0.8, 1.0 * sc);
                        ctx.fillRect(6 * sc, -14 * sc, 6.5 * sc, 28 * sc);
                        ctx.strokeRect(6 * sc, -14 * sc, 6.5 * sc, 28 * sc);
                        ctx.fillStyle = "#92400e";
                        ctx.strokeStyle = "#fde68a";
                        ctx.fillRect(11 * sc, -8.5 * sc, 22 * sc, 4.2 * sc);
                        ctx.strokeRect(11 * sc, -8.5 * sc, 22 * sc, 4.2 * sc);
                        ctx.fillRect(11 * sc, 4.3 * sc, 22 * sc, 4.2 * sc);
                        ctx.strokeRect(11 * sc, 4.3 * sc, 22 * sc, 4.2 * sc);
                        ctx.fillStyle = "#f8fafc";
                        ctx.beginPath();
                        ctx.ellipse(27 * sc, -2.0 * sc, 4.2 * sc, 1.8 * sc, 0.08, 0, Math.PI * 2);
                        ctx.ellipse(24 * sc, 11.2 * sc, 3.8 * sc, 1.6 * sc, -0.1, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.fillStyle = "#334155";
                        ctx.strokeStyle = "#e2e8f0";
                        ctx.fillRect(2 * sc, -14 * sc, 8.2 * sc, 5.2 * sc);
                        ctx.strokeRect(2 * sc, -14 * sc, 8.2 * sc, 5.2 * sc);
                    } else if (tier === 1) {
                        // Bourg côtier : petit quai + 1 ponton
                        ctx.fillStyle = "#cbd5e1";
                        ctx.strokeStyle = "#475569";
                        ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                        ctx.fillRect(5 * sc, -7.5 * sc, 4.2 * sc, 15 * sc);
                        ctx.strokeRect(5 * sc, -7.5 * sc, 4.2 * sc, 15 * sc);
                        ctx.fillStyle = "#92400e";
                        ctx.strokeStyle = "#fde68a";
                        ctx.fillRect(8 * sc, -2.2 * sc, 17 * sc, 4.4 * sc);
                        ctx.strokeRect(8 * sc, -2.2 * sc, 17 * sc, 4.4 * sc);
                        ctx.fillStyle = "#f8fafc";
                        ctx.beginPath();
                        ctx.ellipse(20 * sc, 4.8 * sc, 3.4 * sc, 1.4 * sc, 0.15, 0, Math.PI * 2);
                        ctx.fill();
                    } else {
                        // Hameau côtier : minuscule ponton de pêche
                        ctx.fillStyle = "#92400e";
                        ctx.strokeStyle = "#fde68a";
                        ctx.lineWidth = Math.max(0.6, 0.8 * sc);
                        ctx.fillRect(5 * sc, -1.6 * sc, 11 * sc, 3.2 * sc);
                        ctx.strokeRect(5 * sc, -1.6 * sc, 11 * sc, 3.2 * sc);
                    }
                    ctx.restore();
                }

                // Trame urbaine alignée sur la route principale (roadAng)
                ctx.save();
                ctx.translate(vx, vy);
                ctx.rotate(roadAng);

                if (tier === 0) {
                    // --- HAMEAU (petit, 2-3 chaumières + cour en terre) ---
                    ctx.fillStyle = flooded ? "rgba(56, 189, 248, 0.55)" : "rgba(214, 198, 168, 0.50)";
                    ctx.beginPath();
                    ctx.ellipse(0, 0, 7.0 * sc, 5.2 * sc, 0, 0, Math.PI * 2);
                    ctx.fill();

                    const palette = kind === 2 ? alpineRoofs : plainRoofs;
                    const nH = Math.min(3, Math.max(2, count));
                    const slots = [
                        [-3.6, -5.4, 0.05],
                        [4.0, 5.2, -0.06],
                        [-4.2, 5.6, 0.12],
                    ];
                    for (let i = 0; i < nH; i++) {
                        const [sx, sy, srot] = slots[i];
                        const hw = (4.4 + ((seed + i * 7) % 2) * 0.9) * sc;
                        const hh = (3.4 + ((seed + i * 5) % 2) * 0.7) * sc;
                        ctx.save();
                        ctx.translate(sx * sc, sy * sc);
                        ctx.rotate(srot);
                        if (kind === 0 && !flooded) {
                            ctx.fillStyle = "rgba(101, 163, 13, 0.36)";
                            ctx.fillRect(-hw * 0.65, -hh * 0.7, hw * 1.3, hh * 1.4);
                        }
                        ctx.fillStyle = "rgba(15, 23, 42, 0.38)";
                        ctx.fillRect(-hw * 0.5 + 1.1 * sc, -hh * 0.5 + 1.1 * sc, hw, hh);
                        ctx.fillStyle = palette[(seed + i) % palette.length];
                        ctx.fillRect(-hw * 0.5, -hh * 0.5, hw, hh);
                        ctx.strokeStyle = "rgba(255, 248, 235, 0.72)";
                        ctx.lineWidth = Math.max(0.6, 0.8 * sc);
                        ctx.strokeRect(-hw * 0.5, -hh * 0.5, hw, hh);
                        ctx.restore();
                    }
                } else if (tier === 1) {
                    // --- BOURG (taille moyenne, place pavée + 5-7 maisons alignées + clocher) ---
                    ctx.fillStyle = flooded ? "rgba(56, 189, 248, 0.55)" : "rgba(226, 222, 210, 0.66)";
                    ctx.beginPath();
                    ctx.arc(0, 0, 10.0 * sc, 0, Math.PI * 2);
                    ctx.fill();

                    const palette = kind === 2 ? alpineRoofs : plainRoofs;
                    const nH = Math.min(7, Math.max(5, count));
                    for (let i = 0; i < nH; i++) {
                        const side = i % 2 === 0 ? -1 : 1;
                        const rank = Math.floor(i / 2) - 1.2;
                        const hx = (rank * 8.6 + (((seed + i * 13) % 3) - 1) * 0.8) * sc;
                        const hy = side * (8.4 + (i >= 6 ? 4.5 : 0)) * sc;
                        const isCivic = i === 0;
                        const hw = (isCivic ? 7.8 : 5.4 + ((seed + i * 7) % 3) * 0.9) * sc;
                        const hh = (isCivic ? 5.2 : 4.1 + ((seed + i * 11) % 2) * 0.8) * sc;
                        ctx.save();
                        ctx.translate(hx, hy);
                        ctx.rotate((((seed + i * 9) % 5) - 2) * 0.04);
                        if (kind === 0 && !flooded) {
                            ctx.fillStyle = "rgba(101, 163, 13, 0.40)";
                            ctx.fillRect(-hw * 0.6, -hh * 0.7, hw * 1.2, hh * 1.4);
                        }
                        ctx.fillStyle = "rgba(15, 23, 42, 0.40)";
                        ctx.fillRect(-hw * 0.5 + 1.3 * sc, -hh * 0.5 + 1.4 * sc, hw, hh);
                        ctx.fillStyle = palette[(seed + i) % palette.length];
                        ctx.fillRect(-hw * 0.5, -hh * 0.5, hw, hh);
                        ctx.strokeStyle = "rgba(255, 248, 235, 0.75)";
                        ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                        ctx.strokeRect(-hw * 0.5, -hh * 0.5, hw, hh);
                        ctx.beginPath();
                        ctx.moveTo(-hw * 0.46, 0);
                        ctx.lineTo(hw * 0.46, 0);
                        ctx.strokeStyle = "rgba(255, 255, 255, 0.50)";
                        ctx.stroke();
                        if (isCivic) {
                            ctx.fillStyle = "#f8fafc";
                            ctx.beginPath();
                            ctx.arc(-hw * 0.14, 0, 1.9 * sc, 0, Math.PI * 2);
                            ctx.fill();
                            ctx.strokeStyle = "#334155";
                            ctx.stroke();
                        }
                        ctx.restore();
                    }
                } else {
                    // --- GRANDE VILLE (vaste emprise urbaine, avenue transversale, rond-point, 11-14 bâtiments & Hôtel de Ville) ---
                    // Emprise urbaine pavée + boulevard transversal
                    ctx.fillStyle = flooded ? "rgba(56, 189, 248, 0.52)" : "rgba(218, 222, 226, 0.68)";
                    ctx.beginPath();
                    ctx.roundRect(-24 * sc, -19 * sc, 48 * sc, 38 * sc, 10 * sc);
                    ctx.fill();

                    // Avenue transversale asphaltée + boulevard principal
                    ctx.strokeStyle = "#475569";
                    ctx.lineWidth = Math.max(2.4, 4.2 * sc);
                    ctx.beginPath();
                    ctx.moveTo(-24 * sc, 0);
                    ctx.lineTo(24 * sc, 0);
                    ctx.moveTo(0, -19 * sc);
                    ctx.lineTo(0, 19 * sc);
                    ctx.stroke();

                    // Rond-point central arboré
                    ctx.fillStyle = "#e2e8f0";
                    ctx.strokeStyle = "#334155";
                    ctx.lineWidth = Math.max(1.0, 1.5 * sc);
                    ctx.beginPath();
                    ctx.arc(0, 0, 5.8 * sc, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.stroke();
                    ctx.fillStyle = "#4d7c0f";
                    ctx.beginPath();
                    ctx.arc(0, 0, 3.2 * sc, 0, Math.PI * 2);
                    ctx.fill();

                    const palette = kind === 2 ? alpineRoofs : cityRoofs;
                    // 14 emplacements urbains organisés en 4 îlots autour du carrefour
                    const cityBlocks = [
                        [-10.5, -8.5, 10.6, 6.8, 0, true],   // Hôtel de Ville / Cathédrale
                        [10.5, -8.5, 9.6, 5.8, 0, false],    // Grand immeuble NE
                        [-10.5, 8.8, 9.4, 5.8, 0, false],    // Grand immeuble SO
                        [10.8, 8.8, 9.8, 6.0, 0, false],     // Grand immeuble SE
                        [-19.5, -8.2, 6.4, 5.2, 0.05, false],
                        [19.5, -8.2, 6.6, 5.0, -0.04, false],
                        [-19.5, 8.4, 6.4, 5.0, -0.05, false],
                        [19.5, 8.4, 6.6, 5.2, 0.04, false],
                        [-9.2, -16.2, 7.6, 4.8, 0.02, false],
                        [9.4, -16.2, 7.8, 4.8, -0.02, false],
                        [-9.2, 16.4, 7.6, 4.8, -0.02, false],
                        [9.4, 16.4, 7.4, 4.8, 0.03, false],
                        [-18.8, -15.6, 5.8, 4.4, 0.06, false],
                        [18.8, 15.6, 5.8, 4.4, -0.05, false],
                    ];
                    const nH = Math.min(cityBlocks.length, Math.max(11, count));
                    for (let i = 0; i < nH; i++) {
                        const [bx, by, bw, bh, brot, isCivic] = cityBlocks[i];
                        const hw = bw * sc;
                        const hh = bh * sc;
                        const roof = isCivic ? "#1e3a5f" : palette[(seed + i) % palette.length];
                        ctx.save();
                        ctx.translate(bx * sc, by * sc);
                        ctx.rotate(brot);

                        // Ombre marquée (bâtiments plus hauts)
                        ctx.fillStyle = "rgba(15, 23, 42, 0.46)";
                        ctx.fillRect(-hw * 0.5 + 1.8 * sc, -hh * 0.5 + 1.9 * sc, hw, hh);

                        ctx.fillStyle = roof;
                        ctx.fillRect(-hw * 0.5, -hh * 0.5, hw, hh);
                        ctx.strokeStyle = "rgba(255, 248, 235, 0.78)";
                        ctx.lineWidth = Math.max(0.7, 0.95 * sc);
                        ctx.strokeRect(-hw * 0.5, -hh * 0.5, hw, hh);

                        // Faîtage / cour intérieure
                        if (isCivic) {
                            // Tour / beffroi de l'Hôtel de Ville
                            ctx.fillStyle = "#f8fafc";
                            ctx.strokeStyle = "#1e293b";
                            ctx.beginPath();
                            ctx.arc(-hw * 0.22, 0, 2.5 * sc, 0, Math.PI * 2);
                            ctx.fill();
                            ctx.stroke();
                            ctx.fillStyle = "#facc15";
                            ctx.beginPath();
                            ctx.arc(-hw * 0.22, 0, 1.0 * sc, 0, Math.PI * 2);
                            ctx.fill();
                        } else if (i < 4) {
                            // Cour intérieure claire sur les grands immeubles du centre
                            ctx.fillStyle = "rgba(226, 232, 240, 0.55)";
                            ctx.fillRect(-hw * 0.18, -hh * 0.22, hw * 0.36, hh * 0.44);
                        } else {
                            ctx.beginPath();
                            ctx.moveTo(-hw * 0.46, 0);
                            ctx.lineTo(hw * 0.46, 0);
                            ctx.strokeStyle = "rgba(255, 255, 255, 0.52)";
                            ctx.stroke();
                        }
                        ctx.restore();
                    }
                }
                ctx.restore();

                // Fumées douces des cheminées dans les chalets alpins (dérivant avec le vent)
                if (kind === 2 && !flooded) {
                    ctx.save();
                    const wx = Math.cos(windAng);
                    const wy = Math.sin(windAng);
                    for (let p = 0; p < 3; p++) {
                        const phase = (nowSec * 0.55 + vi * 0.4 + p * 0.33) % 1.0;
                        const sx = vx + wx * phase * 14 * sc;
                        const sy = vy - phase * 7 * sc + wy * phase * 10 * sc;
                        const sr = (1.6 + phase * 3.4) * sc;
                        ctx.fillStyle = `rgba(241, 245, 249, ${((1.0 - phase) * 0.42).toFixed(2)})`;
                        ctx.beginPath();
                        ctx.arc(sx, sy, sr, 0, Math.PI * 2);
                        ctx.fill();
                    }
                    ctx.restore();
                }

                // Alerte pédagogique « INONDÉ » (triangle vectoriel, sans déplacer le village !)
                if (flooded) {
                    const pulse = 0.5 + 0.5 * Math.sin(nowSec * 6.0 + vi);
                    ctx.save();
                    ctx.strokeStyle = `rgba(239, 68, 68, ${0.55 + pulse * 0.45})`;
                    ctx.lineWidth = Math.max(2.0, 2.8 * sc);
                    ctx.beginPath();
                    ctx.arc(vx, vy, (18 + pulse * 4.5) * sc, 0, Math.PI * 2);
                    ctx.stroke();

                    const label = "INONDÉ";
                    ctx.font = `800 ${Math.max(10, Math.round(11 * sc))}px system-ui, sans-serif`;
                    const iconW = 14;
                    const tw = ctx.measureText(label).width + iconW + 14;
                    const th = 19;
                    const bx = vx - tw * 0.5;
                    const by = vy - 33 * sc;
                    this._pill(ctx, bx, by, tw, th, "rgba(185, 28, 28, 0.94)", "#fecaca");

                    const tx = bx + 11;
                    const ty = by + th * 0.5;
                    ctx.fillStyle = "#fde047";
                    ctx.beginPath();
                    ctx.moveTo(tx, ty - 5.2);
                    ctx.lineTo(tx + 5.5, ty + 4.5);
                    ctx.lineTo(tx - 5.5, ty + 4.5);
                    ctx.closePath();
                    ctx.fill();
                    ctx.fillStyle = "#7f1d1d";
                    ctx.fillRect(tx - 0.8, ty - 2.3, 1.6, 3.6);
                    ctx.fillRect(tx - 0.8, ty + 2.1, 1.6, 1.4);

                    ctx.fillStyle = "#ffffff";
                    ctx.textAlign = "left";
                    ctx.textBaseline = "middle";
                    ctx.fillText(label, bx + iconW + 7, by + th * 0.5 + 0.5);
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
                const rot = nowSec * 2.5 + i * 1.1;
                const blade = 9.5 * sc;

                ctx.fillStyle = "rgba(15, 23, 42, 0.28)";
                ctx.beginPath();
                ctx.ellipse(wx + 3.5 * sc, wy + 3.5 * sc, 4.5 * sc, 2.2 * sc, 0.4, 0, Math.PI * 2);
                ctx.fill();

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

        // 5. Petit train de vallée articulé (locomotive + 3 wagons + panache de vapeur)
        if (lw.train && lw.train.cars && lw.train.cars.length > 0) {
            const cars = lw.train.cars;
            const moving = lw.train.moving === 1;
            ctx.save();
            // Attelages entre wagons
            ctx.strokeStyle = "#0f172a";
            ctx.lineWidth = Math.max(1.1, 1.5 * sc);
            for (let i = 1; i < cars.length; i++) {
                const [x0, y0] = this.mapPoint(cars[i - 1][0], cars[i - 1][1], s, w, h);
                const [x1, y1] = this.mapPoint(cars[i][0], cars[i][1], s, w, h);
                ctx.beginPath();
                ctx.moveTo(x0, y0);
                ctx.lineTo(x1, y1);
                ctx.stroke();
            }
            // Dessine des wagons arrière vers la locomotive
            for (let i = cars.length - 1; i >= 0; i--) {
                const [tx, ty] = this.mapPoint(cars[i][0], cars[i][1], s, w, h);
                const ang = this.mapAngle(cars[i][2], s);
                const isLoco = i === 0;
                const len = (isLoco ? 10.2 : 8.6) * sc;
                const wid = (isLoco ? 4.2 : 3.8) * sc;

                ctx.save();
                ctx.translate(tx, ty);
                ctx.rotate(ang);

                // Phare avant sur la locomotive
                if (isLoco) {
                    ctx.fillStyle = "rgba(254, 240, 138, 0.34)";
                    ctx.beginPath();
                    ctx.moveTo(len * 0.5, -wid * 0.3);
                    ctx.lineTo(len * 1.45, -wid * 0.8);
                    ctx.lineTo(len * 1.45, wid * 0.8);
                    ctx.lineTo(len * 0.5, wid * 0.3);
                    ctx.closePath();
                    ctx.fill();
                }

                // Ombre
                ctx.fillStyle = "rgba(15, 23, 42, 0.38)";
                ctx.fillRect(-len * 0.5 + 1.2 * sc, -wid * 0.5 + 1.2 * sc, len, wid);

                // Carrosserie (loco rouge/charbon ou wagons bleu/crème)
                ctx.fillStyle = isLoco ? "#b91c1c" : i % 2 === 1 ? "#1d4ed8" : "#0369a1";
                ctx.strokeStyle = "#f8fafc";
                ctx.lineWidth = Math.max(0.7, 0.9 * sc);
                ctx.beginPath();
                ctx.roundRect(-len * 0.5, -wid * 0.5, len, wid, 1.2 * sc);
                ctx.fill();
                ctx.stroke();

                if (isLoco) {
                    // Chaudière noire + dôme laiton
                    ctx.fillStyle = "#1e293b";
                    ctx.fillRect(-len * 0.05, -wid * 0.36, len * 0.48, wid * 0.72);
                    ctx.fillStyle = "#facc15";
                    ctx.beginPath();
                    ctx.arc(len * 0.16, 0, 1.15 * sc, 0, Math.PI * 2);
                    ctx.fill();
                } else {
                    // Toit clair du wagon passagers
                    ctx.fillStyle = "#e2e8f0";
                    ctx.fillRect(-len * 0.38, -wid * 0.24, len * 0.76, wid * 0.48);
                }
                ctx.restore();

                // Panache de vapeur blanche au-dessus de la cheminée de la locomotive
                if (isLoco && moving) {
                    const bdx = -Math.cos(ang);
                    const bdy = -Math.sin(ang);
                    for (let p = 0; p < 4; p++) {
                        const ph = (nowSec * 1.35 + p * 0.25) % 1.0;
                        const px = tx + bdx * ph * 14 * sc + Math.cos(windAng) * ph * 4 * sc;
                        const py = ty + bdy * ph * 14 * sc + Math.sin(windAng) * ph * 4 * sc;
                        ctx.fillStyle = `rgba(248, 250, 252, ${((1.0 - ph) * 0.65).toFixed(2)})`;
                        ctx.beginPath();
                        ctx.arc(px, py, (1.5 + ph * 3.2) * sc, 0, Math.PI * 2);
                        ctx.fill();
                    }
                }
            }
            ctx.restore();
        }

        // 6. Trafic routier intelligent (voitures, camions & véhicules de secours gyrophare)
        if (lw.cars && lw.cars.length > 0) {
            const carColors = ["#ef4444", "#facc15", "#38bdf8", "#f8fafc", "#22c55e"];
            ctx.save();
            for (let ci = 0; ci < lw.cars.length; ci++) {
                const c = lw.cars[ci];
                const [cx, cy] = this.mapPoint(c[0], c[1], s, w, h);
                const angle = this.mapAngle(c[2], s);
                const col = carColors[c[3] % carColors.length];
                const kind = c[4] || 0; // 0=voiture, 1=camion, 2=secours
                const stopped = c[5] === 1;
                const isTruck = kind === 1;
                const isRescue = kind === 2;
                const len = (isTruck ? 8.8 : isRescue ? 7.6 : 6.0) * sc;
                const wid = (isTruck ? 3.6 : isRescue ? 3.4 : 3.0) * sc;

                ctx.save();
                ctx.translate(cx, cy);
                ctx.rotate(angle);

                // Faisceau phares avant
                ctx.fillStyle = "rgba(254, 249, 195, 0.30)";
                ctx.beginPath();
                ctx.moveTo(len * 0.5, -wid * 0.35);
                ctx.lineTo(len * 1.35, -wid * 0.72);
                ctx.lineTo(len * 1.35, wid * 0.72);
                ctx.lineTo(len * 0.5, wid * 0.35);
                ctx.closePath();
                ctx.fill();

                ctx.fillStyle = isRescue ? "#ffffff" : isTruck ? "#f8fafc" : col;
                ctx.strokeStyle = isRescue ? "#dc2626" : "#0f172a";
                ctx.lineWidth = Math.max(0.7, 0.95 * sc);
                ctx.beginPath();
                ctx.roundRect(-len * 0.5, -wid * 0.5, len, wid, 1.1 * sc);
                ctx.fill();
                ctx.stroke();

                if (isRescue) {
                    // Bande rouge secours + gyrophare bleu/rouge clignotant
                    ctx.fillStyle = "#ef4444";
                    ctx.fillRect(-len * 0.42, -wid * 0.16, len * 0.84, wid * 0.32);
                    const flashBlue = Math.sin(nowSec * 16.0 + ci) > 0;
                    const strobeCol = flashBlue ? "#38bdf8" : "#ef4444";
                    const haloCol = flashBlue ? "rgba(56, 189, 248, 0.42)" : "rgba(239, 68, 68, 0.42)";
                    ctx.fillStyle = haloCol;
                    ctx.beginPath();
                    ctx.arc(0, 0, 7.2 * sc, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.fillStyle = strobeCol;
                    ctx.beginPath();
                    ctx.arc(0, 0, 1.8 * sc, 0, Math.PI * 2);
                    ctx.fill();
                } else if (isTruck) {
                    ctx.fillStyle = col;
                    ctx.fillRect(len * 0.14, -wid * 0.45, len * 0.34, wid * 0.9);
                } else {
                    ctx.fillStyle = "#1e293b";
                    ctx.fillRect(0.2 * sc, -wid * 0.36, len * 0.24, wid * 0.72);
                }

                // Feux arrière (plus vifs si le véhicule freine devant une route inondée)
                ctx.fillStyle = stopped ? "#ff1111" : "#cc2222";
                const blen = (stopped ? 1.5 : 0.9) * sc;
                ctx.fillRect(-len * 0.52 - (stopped ? 0.5 * sc : 0), -wid * 0.42, blen, wid * 0.32);
                ctx.fillRect(-len * 0.52 - (stopped ? 0.5 * sc : 0), wid * 0.10, blen, wid * 0.32);

                ctx.restore();
            }
            ctx.restore();
        }

        // 7. Ferries / Bacs maritimes (navette avec voitures sur le pont + double sillage)
        if (lw.ferries && lw.ferries.length > 0) {
            ctx.save();
            for (const f of lw.ferries) {
                const [fx, fy] = this.mapPoint(f.x, f.y, s, w, h);
                const ang = this.mapAngle(f.a || 0, s);
                const moving = f.m === 1;
                const fl = 13.5 * sc;
                const fw = 6.2 * sc;

                ctx.save();
                ctx.translate(fx, fy);
                ctx.rotate(ang);

                if (moving) {
                    ctx.strokeStyle = "rgba(224, 242, 254, 0.65)";
                    ctx.lineWidth = Math.max(1.2, 1.7 * sc);
                    ctx.beginPath();
                    ctx.moveTo(-fl * 0.5, -fw * 0.28);
                    ctx.lineTo(-fl * 1.65, -fw * 0.95);
                    ctx.moveTo(-fl * 0.5, fw * 0.28);
                    ctx.lineTo(-fl * 1.65, fw * 0.95);
                    ctx.stroke();
                }

                // Coque blanche + pont bleu-gris
                ctx.fillStyle = "#f8fafc";
                ctx.strokeStyle = "#0369a1";
                ctx.lineWidth = Math.max(0.9, 1.2 * sc);
                ctx.beginPath();
                ctx.roundRect(-fl * 0.5, -fw * 0.5, fl, fw, 2.2 * sc);
                ctx.fill();
                ctx.stroke();

                // Rampes jaunes avant/arrière
                ctx.fillStyle = "#facc15";
                ctx.fillRect(fl * 0.38, -fw * 0.34, fl * 0.12, fw * 0.68);
                ctx.fillRect(-fl * 0.50, -fw * 0.34, fl * 0.10, fw * 0.68);

                // Passerelle + 2 petites voitures sur le pont
                ctx.fillStyle = "#0284c7";
                ctx.fillRect(-fl * 0.12, -fw * 0.42, fl * 0.24, fw * 0.84);
                ctx.fillStyle = "#ef4444";
                ctx.fillRect(-fl * 0.34, -fw * 0.26, 2.6 * sc, 1.4 * sc);
                ctx.fillStyle = "#22c55e";
                ctx.fillRect(fl * 0.14, fw * 0.06, 2.6 * sc, 1.4 * sc);

                ctx.restore();
            }
            ctx.restore();
        }

        // 8. Voiliers / Bateaux sur la mer et les grands lacs (sillage double réaliste)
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

                // Double sillage en V animé
                const wakeWave = Math.sin(nowSec * 4.0 + bx * 0.08) * 0.35 * sc;
                ctx.strokeStyle = "rgba(224, 242, 254, 0.58)";
                ctx.lineWidth = Math.max(1, 1.4 * sc);
                ctx.beginPath();
                ctx.moveTo(-bl * 0.5, 0);
                ctx.lineTo(-bl * 2.0, -bw * 1.15 + wakeWave);
                ctx.moveTo(-bl * 0.5, 0);
                ctx.lineTo(-bl * 2.0, bw * 1.15 - wakeWave);
                ctx.stroke();

                ctx.strokeStyle = "rgba(240, 249, 255, 0.30)";
                ctx.lineWidth = Math.max(0.8, 1.0 * sc);
                ctx.beginPath();
                ctx.moveTo(-bl * 0.7, 0);
                ctx.lineTo(-bl * 1.45, 0);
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

        // 9. Oiseaux planant au-dessus du relief
        if (lw.birds && lw.birds.length > 0) {
            ctx.save();
            ctx.lineCap = "round";
            for (let i = 0; i < lw.birds.length; i++) {
                const [bx, by] = this.mapPoint(lw.birds[i][0], lw.birds[i][1], s, w, h);
                const angle = this.mapAngle(lw.birds[i][2], s);
                const flap = Math.sin(nowSec * 7.5 + i * 1.7) * 2.2 * sc;
                const span = 5.2 * sc;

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

    // =========================================================================
    // PIONS TANGIBLES ARUCO (architecture générique par rôle)
    // =========================================================================
    _drawArucoMarkers(ctx, w, h, s, markers, nowSec) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;

        for (let i = 0; i < markers.length; i++) {
            const m = markers[i];
            const [mx, my] = this.mapPoint(m.x, m.y, s, w, h);
            const ang = this.mapAngle(m.angle || 0, s);
            const padR = Math.max(14 * sc, (m.size || 0.06) * rect.w * 0.56);

            ctx.save();

            // Halo neutre optionnel sur les pions physiques (projecteur) pour préserver le contraste ArUco
            if (this.isProjector && !m.virtual && s.aruco_projector_pad) {
                ctx.fillStyle = "rgba(255, 255, 255, 0.42)";
                ctx.beginPath();
                ctx.arc(mx, my, padR * 0.92, 0, Math.PI * 2);
                ctx.fill();
            }

            switch (m.role) {
                case "village": {
                    // Anneau doré discret autour du village ancré
                    ctx.strokeStyle = "rgba(251, 191, 36, 0.85)";
                    ctx.lineWidth = Math.max(1.5, 2.2 * sc);
                    ctx.setLineDash([5 * sc, 4 * sc]);
                    ctx.beginPath();
                    ctx.arc(mx, my, 17 * sc, 0, Math.PI * 2);
                    ctx.stroke();
                    ctx.setLineDash([]);
                    break;
                }
                case "harbor": {
                    // Faisceau lumineux orientable du phare (suit l'angle du cube !)
                    ctx.save();
                    ctx.translate(mx, my);
                    ctx.rotate(ang);
                    const beamLen = 58 * sc;
                    const grad = ctx.createRadialGradient(0, 0, 3 * sc, 0, 0, beamLen);
                    grad.addColorStop(0, "rgba(254, 240, 138, 0.72)");
                    grad.addColorStop(1, "rgba(254, 240, 138, 0.0)");
                    ctx.fillStyle = grad;
                    ctx.beginPath();
                    ctx.moveTo(0, 0);
                    ctx.arc(0, 0, beamLen, -0.26, 0.26);
                    ctx.closePath();
                    ctx.fill();
                    ctx.restore();

                    // Tour de phare rouge et blanche vue de dessus
                    ctx.fillStyle = "#ffffff";
                    ctx.beginPath();
                    ctx.arc(mx, my, 7.5 * sc, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.strokeStyle = "#dc2626";
                    ctx.lineWidth = Math.max(2, 2.8 * sc);
                    ctx.stroke();

                    ctx.fillStyle = "#fef08a";
                    ctx.beginPath();
                    ctx.arc(mx, my, 3.0 * sc, 0, Math.PI * 2);
                    ctx.fill();
                    break;
                }
                case "water_spring": {
                    // Ondes concentriques cyan pulsantes autour de la source
                    for (let k = 0; k < 2; k++) {
                        const ph = (nowSec * 1.15 + k * 0.5) % 1.0;
                        ctx.strokeStyle = `rgba(56, 189, 248, ${(1 - ph) * 0.9})`;
                        ctx.lineWidth = Math.max(1.6, 2.4 * sc);
                        ctx.beginPath();
                        ctx.arc(mx, my, (8 + ph * 20) * sc, 0, Math.PI * 2);
                        ctx.stroke();
                    }
                    ctx.fillStyle = "rgba(14, 165, 233, 0.75)";
                    ctx.beginPath();
                    ctx.arc(mx, my, 6.2 * sc, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.strokeStyle = "#ffffff";
                    ctx.lineWidth = Math.max(1.2, 1.6 * sc);
                    ctx.stroke();
                    break;
                }
                case "rain_cloud": {
                    // Nuage pluvieux ancré au-dessus du cube
                    this._drawSoftCloud(ctx, mx, my - 4 * sc, 25 * sc, 0.92, true, nowSec + i * 1.5, sc);
                    break;
                }
                case "wind_vane": {
                    // Rose des vents + flèche directionnelle animée
                    const r = 20 * sc;
                    ctx.strokeStyle = "rgba(224, 242, 254, 0.85)";
                    ctx.fillStyle = "rgba(15, 23, 42, 0.45)";
                    ctx.lineWidth = Math.max(1.5, 2.0 * sc);
                    ctx.beginPath();
                    ctx.arc(mx, my, r, 0, Math.PI * 2);
                    ctx.fill();
                    ctx.stroke();

                    ctx.save();
                    ctx.translate(mx, my);
                    ctx.rotate(ang);

                    // Flèche principale indiquant le sens du vent
                    ctx.strokeStyle = "#38bdf8";
                    ctx.fillStyle = "#38bdf8";
                    ctx.lineWidth = Math.max(2.2, 3.0 * sc);
                    ctx.lineCap = "round";
                    ctx.beginPath();
                    ctx.moveTo(-r * 0.72, 0);
                    ctx.lineTo(r * 0.72, 0);
                    ctx.stroke();

                    ctx.beginPath();
                    ctx.moveTo(r * 0.92, 0);
                    ctx.lineTo(r * 0.35, -r * 0.36);
                    ctx.lineTo(r * 0.35, r * 0.36);
                    ctx.closePath();
                    ctx.fill();

                    // Lignes de courant animées dans la direction du vent
                    ctx.strokeStyle = "rgba(186, 230, 253, 0.78)";
                    ctx.lineWidth = Math.max(1.2, 1.6 * sc);
                    for (let j = -1; j <= 1; j++) {
                        const ph = (nowSec * 1.6 + (j + 1) * 0.33) % 1.0;
                        const sx = r * 1.15 + ph * 26 * sc;
                        const sy = j * 7.5 * sc;
                        ctx.beginPath();
                        ctx.moveTo(sx, sy);
                        ctx.lineTo(sx + 10 * sc, sy);
                        ctx.stroke();
                    }
                    ctx.restore();
                    break;
                }
                default: {
                    // Marqueur générique (IDs 12..49)
                    ctx.strokeStyle = "rgba(167, 139, 250, 0.9)";
                    ctx.lineWidth = Math.max(1.6, 2.2 * sc);
                    ctx.strokeRect(mx - 12 * sc, my - 12 * sc, 24 * sc, 24 * sc);
                    break;
                }
            }

            // Étiquette discrète uniquement sur le Tableau de bord enseignant (jamais sur le projecteur)
            if (!this.isProjector) {
                const tag = `#${m.id} ${m.label}${m.virtual ? " (V)" : ""}`;
                ctx.font = `700 ${Math.max(10, Math.round(11 * sc))}px system-ui, sans-serif`;
                const tw = ctx.measureText(tag).width + 10;
                const th = 18;
                const bx = mx - tw * 0.5;
                const by = my + 16 * sc;
                this._pill(ctx, bx, by, tw, th, "rgba(15, 23, 42, 0.82)", "rgba(56, 189, 248, 0.75)");
                ctx.fillStyle = "#f8fafc";
                ctx.textAlign = "center";
                ctx.textBaseline = "middle";
                ctx.fillText(tag, mx, by + th * 0.5);
            }

            ctx.restore();
        }
    }

    _drawProfileLine(ctx, w, h, s, prof) {
        const rect = this.activeRect(s, w, h);
        const sc = Math.min(rect.w, rect.h) / 480.0;
        const [ax, ay] = this.mapPoint(prof[0], prof[1], s, w, h);
        const [bx, by] = this.mapPoint(prof[2], prof[3], s, w, h);

        ctx.save();
        // Trait d'ombre foncé + ligne lumineuse cyan/blanc en pointillés
        ctx.lineCap = "round";
        ctx.strokeStyle = "rgba(15, 23, 42, 0.75)";
        ctx.lineWidth = Math.max(4.5, 6.0 * sc);
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(bx, by);
        ctx.stroke();

        ctx.strokeStyle = "#fef08a";
        ctx.lineWidth = Math.max(2.4, 3.2 * sc);
        ctx.setLineDash([10 * sc, 7 * sc]);
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(bx, by);
        ctx.stroke();
        ctx.setLineDash([]);

        // Badges A et B aux extrémités
        for (const [px, py, lbl] of [[ax, ay, "A"], [bx, by, "B"]]) {
            ctx.beginPath();
            ctx.arc(px, py, 11 * sc, 0, Math.PI * 2);
            ctx.fillStyle = "#0f172a";
            ctx.fill();
            ctx.strokeStyle = "#fef08a";
            ctx.lineWidth = Math.max(2.0, 2.6 * sc);
            ctx.stroke();

            ctx.fillStyle = "#fef08a";
            ctx.font = `800 ${Math.max(11, Math.round(13 * sc))}px system-ui, sans-serif`;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText(lbl, px, py + 0.5);
        }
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
