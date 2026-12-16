import { SandWebGLRenderer } from "/shader_renderer.js";
import { GameOverlayRenderer } from "/game_overlay.js";

const glCanvas = document.getElementById("glCanvas");
const rgbCanvas = document.getElementById("rgbCanvas");
const rgbCtx = rgbCanvas.getContext("2d");
const overlayCanvas = document.getElementById("overlayCanvas");
const overlayCtx = overlayCanvas.getContext("2d");
const profileCanvas = document.getElementById("profileCanvas");
const profileCtx = profileCanvas ? profileCanvas.getContext("2d") : null;

const renderer = new SandWebGLRenderer(glCanvas, { isProjector: false });
const gameOverlay = new GameOverlayRenderer({ isProjector: false });
let gameUiTab = "none"; // onglet jeu sélectionné dans la sidebar
let islandsPopulated = false;

let ws = null;
let appState = null;
let currentView = "topo"; // "topo" | "rgb" | "depth"
let drawingRoiMode = false;
let currentMarkers = [];
let selectedArucoId = null;
let hoveredArucoId = null;
let hoveredArucoPart = null; // "token" | "rotate" | "delete" | null
let arucoDrag = null; // { mode: "move"|"rotate", id, role, nx, ny, angleRad, offsetX, offsetY, lastSentMs }
let paletteDragRole = null;
let paletteDropPos = null; // { x, y } en pixels canvas lors du glisser-déposer
let profileEnabled = false;
let profileA = { x: 0.16, y: 0.50 }; // coordonnées normalisées ROI [0..1]
let profileB = { x: 0.84, y: 0.50 };
let profileDragTarget = null; // "A" | "B" | null
let profileHoverT = null; // [0..1] lors du survol du graphique 2D
let lastMarkersKey = "";
let dragStart = null;
let dragCurrent = null;
let isSculpting = false;
let sculptDelta = 0;

// État de l'assistant de calibration (0 = fermé, 1..4 = étape active)
let wizardStep = 0;

// --- Toast notification ---
let toastTimer = null;
function showToast(msg) {
    const el = document.getElementById("toast");
    el.textContent = msg;
    el.classList.add("visible");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("visible"), 3800);
}

// --- WebSocket ---
function sendCmd(obj) {
    if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(obj));
    }
}

function updateSettings(patch) {
    sendCmd({ cmd: "update_settings", ...patch });
}

function setViewMode(mode) {
    currentView = mode;
    document.querySelectorAll("#viewTabs .seg-btn").forEach((b) => {
        b.classList.toggle("active", b.dataset.view === mode);
    });
    const isRgb = mode === "rgb";
    rgbCanvas.classList.toggle("hidden", !isRgb);
    glCanvas.classList.toggle("hidden", isRgb);
    sendCmd({ cmd: "subscribe_rgb", enabled: isRgb });
}

function openProjectorWindow() {
    if (window.__MAGIC_SAND_NATIVE__) {
        sendCmd({ cmd: "open_projector" });
    } else {
        window.open("/projector", "magic_sand_projector", "width=1280,height=720");
    }
}

function connectWs() {
    const proto = location.protocol === "https:" ? "wss" : "ws";
    ws = new WebSocket(`${proto}://${location.host}/ws`);
    ws.binaryType = "arraybuffer";

    ws.onopen = () => {
        sendCmd({ cmd: "subscribe_rgb", enabled: currentView === "rgb" });
    };

    ws.onmessage = (ev) => {
        if (typeof ev.data === "string") {
            const msg = JSON.parse(ev.data);
            if (msg.type === "state") {
                handleStateUpdate(msg);
            } else if (msg.type === "game") {
                handleGameUpdate(msg);
            }
            return;
        }
        const buf = new Uint8Array(ev.data);
        if (buf.length < 5) return;
        const pktType = buf[0];
        const w = buf[1] | (buf[2] << 8);
        const h = buf[3] | (buf[4] << 8);

        if (pktType === 1) {
            const i16 = new Int16Array(ev.data.slice(5));
            renderer.updateElevationFromI16(w, h, i16);
        } else if (pktType === 2 && currentView === "rgb") {
            drawRgbPreview(w, h, buf.subarray(5));
        } else if (pktType === 3) {
            renderer.updateWaterRG8(w, h, buf.subarray(5));
        }
    };

    ws.onclose = () => {
        document.getElementById("dotKinect").className = "dot err";
        document.getElementById("txtKinect").textContent = "Application fermée / reconnexion...";
        setTimeout(connectWs, 1500);
    };
}

function drawRgbPreview(w, h, rgbBytes) {
    if (rgbCanvas.width !== w || rgbCanvas.height !== h) {
        rgbCanvas.width = w;
        rgbCanvas.height = h;
    }
    const img = rgbCtx.createImageData(w, h);
    const dst = img.data;
    for (let i = 0, j = 0; i < rgbBytes.length; i += 3, j += 4) {
        dst[j] = rgbBytes[i];
        dst[j + 1] = rgbBytes[i + 1];
        dst[j + 2] = rgbBytes[i + 2];
        dst[j + 3] = 255;
    }
    rgbCtx.putImageData(img, 0, 0);
}

// --- Mise à jour UI depuis l'état serveur ---
function handleStateUpdate(state) {
    appState = state;
    const s = state.settings;

    if (state.lut) {
        renderer.updateLut(state.lut);
    }
    if (state.notice) {
        showToast(state.notice);
    }

    // 1. Voyant Kinect
    const dotK = document.getElementById("dotKinect");
    const txtK = document.getElementById("txtKinect");
    if (state.kinect_connected) {
        dotK.className = "dot ok";
        txtK.textContent = `Kinect 1414 • ${state.kinect_fps.toFixed(0)} FPS`;
    } else if (state.using_virtual) {
        dotK.className = "dot warn";
        txtK.textContent = "Bac virtuel (Kinect absente)";
    } else {
        dotK.className = "dot err";
        txtK.textContent = state.kinect_status;
    }

    // 2. Voyant Projecteur (réel)
    const dotProj = document.getElementById("dotProjector");
    const txtProj = document.getElementById("txtProjector");
    if (state.projector_clients > 0) {
        dotProj.className = "dot ok";
        txtProj.textContent = "Projecteur connecté";
    } else {
        dotProj.className = "dot warn";
        txtProj.textContent = "Projecteur fermé";
    }

    // 3. Voyant Calibration
    const dotP = document.getElementById("dotPlane");
    const txtP = document.getElementById("txtPlane");
    if (s.plane_calibrated) {
        dotP.className = "dot ok";
        txtP.textContent = "Bac calibré";
    } else {
        dotP.className = "dot warn";
        txtP.textContent = "Sol à calibrer";
    }

    document.getElementById("simTools").classList.toggle("hidden", !state.using_virtual);

    // Boutons mode projecteur
    document.querySelectorAll("[data-proj]").forEach((btn) => {
        btn.classList.toggle("mode-active", btn.dataset.proj === s.projector_mode);
    });

    // Boutons source
    document.querySelectorAll("[data-source]").forEach((btn) => {
        btn.classList.toggle("active", btn.dataset.source === s.source_mode);
    });

    // Sliders & toggles
    setInputVal("rngSeaLevel", s.sea_level_mm);
    document.getElementById("valSeaLevel").textContent = `${Math.round(s.sea_level_mm)} mm`;

    document.getElementById("chkContours").checked = s.draw_contours;
    setInputVal("rngContourInterval", s.contour_interval_mm);
    document.getElementById("valContourInterval").textContent = `${Math.round(s.contour_interval_mm)} mm`;

    document.getElementById("chkHillshade").checked = s.hillshade;

    setInputVal("rngAvgSlots", s.num_averaging_slots);
    document.getElementById("valAvgSlots").textContent = `${s.num_averaging_slots}`;

    const tiltDeg = Math.round(typeof s.kinect_tilt_deg === "number" ? s.kinect_tilt_deg : 0);
    setInputVal("rngKinectTilt", tiltDeg);
    document.getElementById("valKinectTilt").textContent = `${tiltDeg > 0 ? "+" : ""}${tiltDeg}°`;
    const motorEl = document.getElementById("txtMotorStatus");
    if (motorEl) {
        motorEl.textContent = state.kinect_motor
            ? "(actif)"
            : state.kinect_connected
            ? "(sans moteur)"
            : "(Kinect non connectée)";
    }

    setInputVal("rngCeiling", s.ceiling_depth_mm);
    document.getElementById("valCeiling").textContent = `${Math.round(s.ceiling_depth_mm)} mm`;

    const rangeAbs = Math.round(Math.max(Math.abs(s.elevation_min_mm), Math.abs(s.elevation_max_mm)));
    setInputVal("rngElevRange", rangeAbs);
    document.getElementById("valElevRange").textContent = `±${rangeAbs} mm`;

    document.getElementById("chkSpatial").checked = s.spatial_filtering;
    document.getElementById("chkBigChange").checked = s.follow_big_changes;
    document.getElementById("chkInpaint").checked = s.inpaint_outliers;
    document.getElementById("chkFullFrame").checked = s.full_frame_filtering;
    document.getElementById("chkFlipX").checked = s.flip_x;
    document.getElementById("chkFlipY").checked = s.flip_y;
    document.getElementById("chkShowRoi").checked = s.show_roi_on_projector;
    document.getElementById("chkArucoEnabled").checked = s.aruco_enabled !== false;
    document.getElementById("chkArucoPad").checked = s.aruco_projector_pad !== false;

    const aOffX = Math.round(typeof s.aruco_rgb_offset_x === "number" ? s.aruco_rgb_offset_x : 0);
    const aOffY = Math.round(typeof s.aruco_rgb_offset_y === "number" ? s.aruco_rgb_offset_y : 0);
    setInputVal("rngArucoOffX", aOffX);
    document.getElementById("valArucoOffX").textContent = `${aOffX > 0 ? "+" : ""}${aOffX} px`;
    setInputVal("rngArucoOffY", aOffY);
    document.getElementById("valArucoOffY").textContent = `${aOffY > 0 ? "+" : ""}${aOffY} px`;

    renderThemeList(state.colormaps, s.colormap_id);

    if (!islandsPopulated && state.islands && state.islands.length > 0) {
        islandsPopulated = true;
        const sel = document.getElementById("selIsland");
        sel.innerHTML = `<option value="random">Île aléatoire</option>`;
        for (const isl of state.islands) {
            const opt = document.createElement("option");
            opt.value = isl.id;
            opt.textContent = isl.name;
            sel.appendChild(opt);
        }
    }

    if (wizardStep > 0) {
        refreshWizardStatus();
    }
}

const ARUCO_ROLE_DEFS = {
    village: { ids: [0, 1, 2, 3, 4, 5], label: "Village", icon: "ic-home", orientable: false, suffix: "(#0–5)" },
    harbor: { ids: [6, 7], label: "Port / Phare", icon: "ic-anchor", orientable: true, suffix: "(#6–7)" },
    water_spring: { ids: [8, 9], label: "Source d'eau", icon: "ic-droplet", orientable: false, suffix: "(#8–9)" },
    rain_cloud: { ids: [10], label: "Nuage", icon: "ic-cloud-rain", orientable: false, suffix: "(#10)" },
    wind_vane: { ids: [11], label: "Girouette", icon: "ic-wind", orientable: true, suffix: "(#11 — orientable)" },
};

function isOrientableRole(role) {
    return role === "harbor" || role === "wind_vane";
}

function getEffectiveMarkerPos(m) {
    if (arucoDrag && arucoDrag.id === m.id) {
        return { nx: arucoDrag.nx, ny: arucoDrag.ny, angle: arucoDrag.angleRad };
    }
    return { nx: m.x, ny: m.y, angle: m.angle || 0 };
}

function renderArucoStatus(markers) {
    const list = markers || [];
    currentMarkers = list;
    if (selectedArucoId !== null && !list.some((m) => m.id === selectedArucoId && m.virtual)) {
        selectedArucoId = null;
    }

    const key =
        list
            .map((m) => `${m.id}:${m.role}:${Math.round(((m.angle || 0) * 180) / Math.PI)}:${m.virtual ? 1 : 0}`)
            .join("|") + `|sel=${selectedArucoId}`;
    if (key === lastMarkersKey) return;
    lastMarkersKey = key;

    const el = document.getElementById("arucoStatusList");
    const badge = document.getElementById("arucoTabCount");
    const btnClear = document.getElementById("btnArucoClear");
    if (badge) {
        badge.textContent = String(list.length);
        badge.classList.toggle("hidden", list.length === 0);
    }
    const hasVirtual = list.some((m) => m.virtual);
    if (btnClear) {
        btnClear.classList.toggle("hidden", !hasVirtual);
    }

    // Met à jour les compteurs sur chaque tuile de la palette
    for (const [role, def] of Object.entries(ARUCO_ROLE_DEFS)) {
        const used = list.filter((m) => def.ids.includes(m.id)).length;
        const sub = document.querySelector(`[data-role-count="${role}"]`);
        if (sub) {
            sub.textContent = `${used} / ${def.ids.length} ${def.suffix}`;
        }
        const tile = document.querySelector(`[data-aruco-role="${role}"]`);
        if (tile) {
            tile.classList.toggle("is-full", used >= def.ids.length);
        }
    }

    if (!el) return;
    if (list.length === 0) {
        el.textContent = "Glissez un pion sur la carte, puis déplacez-le ou pivotez sa poignée directement.";
        return;
    }
    const icons = {
        village: "ic-home",
        harbor: "ic-anchor",
        water_spring: "ic-droplet",
        rain_cloud: "ic-cloud-rain",
        wind_vane: "ic-wind",
        custom: "ic-cube",
    };
    el.innerHTML = list
        .map((m) => {
            const icId = icons[m.role] || "ic-cube";
            const deg = Math.round((((m.angle || 0) * 180) / Math.PI + 360) % 360);
            const extra = isOrientableRole(m.role) ? ` ${deg}°` : "";
            const isSel = m.virtual && m.id === selectedArucoId;
            const delBtn = m.virtual
                ? `<button type="button" class="aruco-chip-del" data-del-aruco="${m.id}" title="Retirer #${m.id}" aria-label="Retirer">×</button>`
                : "";
            return `<span class="aruco-chip${isSel ? " selected" : ""}" data-select-aruco="${m.id}" data-is-virt="${m.virtual ? 1 : 0}"><svg class="ic sm" aria-hidden="true"><use href="#${icId}"/></svg><strong>#${m.id}</strong> ${m.label}${extra}${delBtn}</span>`;
        })
        .join("");

    el.querySelectorAll("[data-select-aruco]").forEach((chip) => {
        chip.onclick = (e) => {
            if (e.target.closest("[data-del-aruco]")) return;
            if (chip.dataset.isVirt !== "1") return;
            const id = parseInt(chip.dataset.selectAruco, 10);
            selectedArucoId = selectedArucoId === id ? null : id;
            lastMarkersKey = "";
            renderArucoStatus(currentMarkers);
        };
    });
    el.querySelectorAll("[data-del-aruco]").forEach((btn) => {
        btn.onclick = (e) => {
            e.stopPropagation();
            const id = parseInt(btn.dataset.delAruco, 10);
            if (selectedArucoId === id) selectedArucoId = null;
            sendCmd({ cmd: "aruco_remove_virtual", id });
        };
    });
}

function handleGameUpdate(msg) {
    gameOverlay.setGameState(msg);
    if (msg.water) {
        document.getElementById("chkWaterEnabled").checked = !!msg.water.enabled;
        document.getElementById("chkWaterRain").checked = !!msg.water.rain;
        document.getElementById("chkWaterHand").checked = !!msg.water.hand_rain;
        document.getElementById("chkWaterSprings").checked = !!msg.water.springs_enabled;
        if (!msg.water.enabled) {
            renderer.clearWater();
        }
    }
    renderArucoStatus(msg.markers);
    if (msg.kind && msg.kind !== "none" && gameUiTab !== msg.kind) {
        selectGameTab(msg.kind);
    }
    document.querySelectorAll("[data-game]").forEach((btn) => {
        btn.classList.toggle("mode-active", btn.dataset.game === msg.kind);
    });
}

function selectGameTab(kind) {
    gameUiTab = kind;
    document.getElementById("panelMothers").classList.toggle("hidden", kind !== "mothers");
    document.getElementById("panel2P").classList.toggle("hidden", kind !== "sandimals_2p");
    document.getElementById("panelIsland").classList.toggle("hidden", kind !== "island");
}

function setInputVal(id, value) {
    const el = document.getElementById(id);
    if (document.activeElement !== el) {
        el.value = value;
    }
}

let lastThemesKey = "";
function renderThemeList(colormaps, activeId) {
    const key = colormaps.map((c) => c.id).join(",") + "|" + activeId;
    if (key === lastThemesKey) return;
    lastThemesKey = key;

    const list = document.getElementById("themeList");
    list.innerHTML = "";
    for (const cm of colormaps) {
        const btn = document.createElement("button");
        btn.className = "theme-item" + (cm.id === activeId ? " active" : "");
        btn.innerHTML = `
            <span class="theme-name">${cm.name}</span>
            <span class="theme-bar" style="background: linear-gradient(90deg, ${cm.preview.join(",")});"></span>
        `;
        btn.onclick = () => updateSettings({ colormap_id: cm.id });
        list.appendChild(btn);
    }
}

// --- Assistant de calibration guidé en 4 étapes ---
function openWizard(step = 1) {
    wizardStep = step;
    document.getElementById("wizardBanner").classList.remove("hidden");
    applyWizardStep(step);
}

function closeWizard() {
    wizardStep = 0;
    drawingRoiMode = false;
    document.getElementById("btnDrawRoi").classList.remove("primary");
    document.getElementById("wizardBanner").classList.add("hidden");
    sendCmd({ cmd: "cancel_auto_calib" });
    setViewMode("topo");
    updateSettings({ projector_mode: "topo" });
    sendCmd({ cmd: "save_settings" });
}

function applyWizardStep(step) {
    wizardStep = step;
    document.querySelectorAll(".wiz-step").forEach((el) => {
        const n = parseInt(el.dataset.wstep, 10);
        el.classList.toggle("active", n === step);
        el.classList.toggle("done", n < step);
    });

    const textEl = document.getElementById("wizardText");
    const actionsEl = document.getElementById("wizardStepActions");
    const btnPrev = document.getElementById("btnWizPrev");
    const btnNext = document.getElementById("btnWizNext");

    btnPrev.classList.toggle("hidden", step <= 1);
    btnNext.textContent = step === 4 ? "Terminer et projeter ✓" : "Suivant →";
    actionsEl.innerHTML = "";

    if (step === 1) {
        drawingRoiMode = false;
        setViewMode("rgb");
        updateSettings({ projector_mode: "setup_white" });
        textEl.innerHTML =
            "<strong>Étape 1/4 — Vérifier le projecteur :</strong> Ouvrez la fenêtre Projecteur, glissez-la sur l'écran du vidéoprojecteur et appuyez sur <strong>F</strong> (plein écran). La lumière blanche doit recouvrir tout le bac à sable.";
        actionsEl.appendChild(makeBtn("Ouvrir la fenêtre Projecteur ↗", "btn small primary", openProjectorWindow));
    } else if (step === 2) {
        setViewMode("rgb");
        updateSettings({ projector_mode: "setup_white" });
        drawingRoiMode = true;
        document.getElementById("btnDrawRoi").classList.add("primary");
        textEl.innerHTML =
            "<strong>Étape 2/4 — Délimiter l'intérieur du bac :</strong> Cliquez et glissez directement sur l'image ci-dessous pour encadrer uniquement le sable (sans les rebords en bois).";
        actionsEl.appendChild(
            makeBtn("Toute l'image", "btn small", () => sendCmd({ cmd: "reset_roi" }))
        );
    } else if (step === 3) {
        drawingRoiMode = false;
        document.getElementById("btnDrawRoi").classList.remove("primary");
        setViewMode("topo");
        updateSettings({ projector_mode: "topo" });
        textEl.innerHTML =
            "<strong>Étape 3/4 — Calibrer le sol plat :</strong> Aplatissez le sable dans le bac, retirez vos mains, puis cliquez sur le bouton ci-dessous. Le logiciel compense l'inclinaison et règle le plafond anti-mains.";
        actionsEl.appendChild(
            makeBtn("Mesurer le sol plat", "btn small success", () => sendCmd({ cmd: "calibrate_base_plane" }))
        );
    } else if (step === 4) {
        drawingRoiMode = false;
        setViewMode("topo");
        updateSettings({ projector_mode: "calibration_grid" });
        textEl.innerHTML =
            "<strong>Étape 4/4 — Aligner l'image sur le bac :</strong> Lancez la détection automatique (4 points lumineux en 3 s) <em>ou</em> glissez directement les 4 poignées jaunes sur la fenêtre Projecteur.";
        actionsEl.appendChild(
            makeBtn("Calibration auto (4 cibles)", "btn small primary", () =>
                sendCmd({ cmd: "run_auto_spot_calibration" })
            )
        );
        actionsEl.appendChild(
            makeBtn("Miroir H", "btn small", () => {
                if (appState) updateSettings({ flip_x: !appState.settings.flip_x });
            })
        );
        actionsEl.appendChild(
            makeBtn("Miroir V", "btn small", () => {
                if (appState) updateSettings({ flip_y: !appState.settings.flip_y });
            })
        );
        actionsEl.appendChild(
            makeBtn("Réinit. coins", "btn small", () => sendCmd({ cmd: "reset_quad" }))
        );
    }

    refreshWizardStatus();
}

function refreshWizardStatus() {
    const statusEl = document.getElementById("wizardStatus");
    if (!appState || wizardStep === 0) {
        statusEl.classList.add("hidden");
        return;
    }

    if (appState.auto_calib_status) {
        statusEl.textContent = appState.auto_calib_status;
        statusEl.classList.remove("hidden");
        return;
    }

    const s = appState.settings;
    if (wizardStep === 1) {
        statusEl.textContent =
            appState.projector_clients > 0
                ? "✓ Fenêtre Projecteur détectée ! Placez-la sur le vidéoprojecteur (touche F) puis cliquez sur Suivant."
                : "En attente : cliquez sur « Ouvrir la fenêtre Projecteur » ci-dessus.";
        statusEl.classList.remove("hidden");
    } else if (wizardStep === 2) {
        statusEl.textContent = `Zone actuelle : ${s.roi_w}×${s.roi_h} px (origine ${s.roi_x}, ${s.roi_y}).`;
        statusEl.classList.remove("hidden");
    } else if (wizardStep === 3) {
        statusEl.textContent = s.plane_calibrated
            ? "✓ Plan de base calibré et sauvegardé ! Vous pouvez passer à l'étape 4."
            : "Cliquez sur « Mesurer le sol plat » une fois le sable bien lissé.";
        statusEl.classList.remove("hidden");
    } else if (wizardStep === 4) {
        statusEl.textContent = `Miroir H : ${s.flip_x ? "oui" : "non"} • Miroir V : ${s.flip_y ? "oui" : "non"} • Les réglages sont sauvegardés automatiquement.`;
        statusEl.classList.remove("hidden");
    }
}

function makeBtn(label, cls, onClick) {
    const b = document.createElement("button");
    b.className = cls;
    b.textContent = label;
    b.onclick = onClick;
    return b;
}

// --- Boucle de rendu 60 FPS (aperçu + overlay ROI) ---
function drawOverlay() {
    const w = overlayCanvas.clientWidth || 640;
    const h = overlayCanvas.clientHeight || 480;
    if (overlayCanvas.width !== w || overlayCanvas.height !== h) {
        overlayCanvas.width = w;
        overlayCanvas.height = h;
    }
    overlayCtx.clearRect(0, 0, w, h);

    if (!appState) return;
    const s = appState.settings;

    if (currentView !== "rgb") {
        gameOverlay.draw(overlayCtx, w, h, s);
    } else if (
        gameOverlay.gameState &&
        gameOverlay.gameState.markers &&
        gameOverlay.gameState.markers.length > 0
    ) {
        gameOverlay._drawArucoMarkers(
            overlayCtx,
            w,
            h,
            s,
            gameOverlay.gameState.markers,
            performance.now() * 0.001
        );
    }

    const isSubRoi = s.roi_x > 0 || s.roi_y > 0 || s.roi_w < 640 || s.roi_h < 480;
    if (isSubRoi || drawingRoiMode) {
        const rx = (s.roi_x / 640) * w;
        const ry = (s.roi_y / 480) * h;
        const rw = (s.roi_w / 640) * w;
        const rh = (s.roi_h / 480) * h;
        overlayCtx.strokeStyle = "#38bdf8";
        overlayCtx.lineWidth = 2;
        overlayCtx.setLineDash([6, 4]);
        overlayCtx.strokeRect(rx, ry, rw, rh);
        overlayCtx.setLineDash([]);
    }

    if (drawingRoiMode && dragStart && dragCurrent) {
        const x0 = Math.min(dragStart.x, dragCurrent.x) * w;
        const y0 = Math.min(dragStart.y, dragCurrent.y) * h;
        const rw = Math.abs(dragCurrent.x - dragStart.x) * w;
        const rh = Math.abs(dragCurrent.y - dragStart.y) * h;
        overlayCtx.fillStyle = "rgba(56, 189, 248, 0.16)";
        overlayCtx.fillRect(x0, y0, rw, rh);
        overlayCtx.strokeStyle = "#facc15";
        overlayCtx.lineWidth = 2.5;
        overlayCtx.strokeRect(x0, y0, rw, rh);
    }

    // Ligne de coupe topographique 2D (A -> B) + poignées déplaçables + point survolé
    if (profileEnabled) {
        const aPx = roiToCanvasPx(profileA.x, profileA.y, s, w, h);
        const bPx = roiToCanvasPx(profileB.x, profileB.y, s, w, h);

        overlayCtx.save();
        overlayCtx.lineCap = "round";
        overlayCtx.strokeStyle = "rgba(15, 23, 42, 0.85)";
        overlayCtx.lineWidth = 5;
        overlayCtx.beginPath();
        overlayCtx.moveTo(aPx.x, aPx.y);
        overlayCtx.lineTo(bPx.x, bPx.y);
        overlayCtx.stroke();

        overlayCtx.strokeStyle = "#fef08a";
        overlayCtx.lineWidth = 2.5;
        overlayCtx.setLineDash([8, 5]);
        overlayCtx.beginPath();
        overlayCtx.moveTo(aPx.x, aPx.y);
        overlayCtx.lineTo(bPx.x, bPx.y);
        overlayCtx.stroke();
        overlayCtx.setLineDash([]);

        if (profileHoverT !== null) {
            const hx = aPx.x + (bPx.x - aPx.x) * profileHoverT;
            const hy = aPx.y + (bPx.y - aPx.y) * profileHoverT;
            overlayCtx.beginPath();
            overlayCtx.arc(hx, hy, 7, 0, Math.PI * 2);
            overlayCtx.fillStyle = "rgba(56, 189, 248, 0.9)";
            overlayCtx.fill();
            overlayCtx.strokeStyle = "#ffffff";
            overlayCtx.lineWidth = 2;
            overlayCtx.stroke();
        }

        for (const [pt, lbl] of [[aPx, "A"], [bPx, "B"]]) {
            overlayCtx.beginPath();
            overlayCtx.arc(pt.x, pt.y, 11, 0, Math.PI * 2);
            overlayCtx.fillStyle = "#0f172a";
            overlayCtx.fill();
            overlayCtx.strokeStyle = "#fef08a";
            overlayCtx.lineWidth = 2.5;
            overlayCtx.stroke();

            overlayCtx.fillStyle = "#fef08a";
            overlayCtx.font = "800 12px system-ui, sans-serif";
            overlayCtx.textAlign = "center";
            overlayCtx.textBaseline = "middle";
            overlayCtx.fillText(lbl, pt.x, pt.y + 0.5);
        }
        overlayCtx.restore();
    }

    drawArucoSelectionOverlay(s, w, h);
}

function getArucoGeometry(m, s, w, h) {
    const eff = getEffectiveMarkerPos(m);
    const center = roiToCanvasPx(eff.nx, eff.ny, s, w, h);
    const ringR = 23;
    const delPos = { x: center.x + 19, y: center.y - 19 };
    const orientable = isOrientableRole(m.role);
    const rotDist = 42;
    const rotPos = orientable
        ? { x: center.x + Math.cos(eff.angle) * rotDist, y: center.y + Math.sin(eff.angle) * rotDist }
        : null;
    return { center, ringR, delPos, rotPos, angle: eff.angle, orientable };
}

function hitTestAruco(px, py, s, w, h) {
    const virtuals = currentMarkers.filter((m) => m.virtual);
    if (virtuals.length === 0) return null;

    // 1. Poignées du pion actuellement sélectionné (prioritaires : supprimer × puis rotation)
    if (selectedArucoId !== null) {
        const sel = virtuals.find((m) => m.id === selectedArucoId);
        if (sel) {
            const g = getArucoGeometry(sel, s, w, h);
            if (Math.hypot(px - g.delPos.x, py - g.delPos.y) <= 13) {
                return { kind: "delete", marker: sel, geom: g };
            }
            if (g.rotPos && Math.hypot(px - g.rotPos.x, py - g.rotPos.y) <= 15) {
                return { kind: "rotate", marker: sel, geom: g };
            }
        }
    }

    // 2. Corps de n'importe quel pion virtuel (du dernier au premier)
    for (let i = virtuals.length - 1; i >= 0; i--) {
        const m = virtuals[i];
        const g = getArucoGeometry(m, s, w, h);
        if (Math.hypot(px - g.center.x, py - g.center.y) <= g.ringR + 4) {
            return { kind: "token", marker: m, geom: g };
        }
    }
    return null;
}

function drawArucoSelectionOverlay(s, w, h) {
    const ctx = overlayCtx;

    // Cible lumineuse lors d'un glisser-déposer depuis la palette ArUco
    if (paletteDropPos && paletteDragRole) {
        ctx.save();
        ctx.strokeStyle = "#38bdf8";
        ctx.fillStyle = "rgba(56, 189, 248, 0.18)";
        ctx.lineWidth = 2.2;
        ctx.setLineDash([6, 4]);
        ctx.beginPath();
        ctx.arc(paletteDropPos.x, paletteDropPos.y, 24, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = "#f8fafc";
        ctx.font = "700 11px system-ui, sans-serif";
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        const def = ARUCO_ROLE_DEFS[paletteDragRole];
        ctx.fillText(def ? def.label : "Pion", paletteDropPos.x, paletteDropPos.y - 34);
        ctx.restore();
    }

    const virtuals = currentMarkers.filter((m) => m.virtual);
    if (virtuals.length === 0) return;

    ctx.save();
    for (const m of virtuals) {
        const isSelected = m.id === selectedArucoId;
        const isHovered = m.id === hoveredArucoId;
        if (!isSelected && !isHovered) continue;

        const g = getArucoGeometry(m, s, w, h);

        if (!isSelected && isHovered) {
            // Halo discret au survol (signale qu'on peut attraper et déplacer le pion)
            ctx.strokeStyle = "rgba(248, 250, 252, 0.72)";
            ctx.lineWidth = 1.8;
            ctx.setLineDash([5, 4]);
            ctx.beginPath();
            ctx.arc(g.center.x, g.center.y, g.ringR, 0, Math.PI * 2);
            ctx.stroke();
            ctx.setLineDash([]);
            continue;
        }

        // Anneau de sélection principal style Apple (cyan net + ombre douce)
        ctx.save();
        ctx.shadowColor = "rgba(14, 165, 233, 0.45)";
        ctx.shadowBlur = 10;
        ctx.strokeStyle = "#38bdf8";
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.arc(g.center.x, g.center.y, g.ringR, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();

        // Si en cours de déplacement, petite croix au centre pour un placement ultra précis
        if (arucoDrag && arucoDrag.id === m.id && arucoDrag.mode === "move") {
            ctx.strokeStyle = "rgba(255, 255, 255, 0.85)";
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            ctx.moveTo(g.center.x - 6, g.center.y);
            ctx.lineTo(g.center.x + 6, g.center.y);
            ctx.moveTo(g.center.x, g.center.y - 6);
            ctx.lineTo(g.center.x, g.center.y + 6);
            ctx.stroke();
        }

        // Poignée de rotation 360° pour Port/Phare & Girouette
        if (g.rotPos) {
            const rotHover =
                (hoveredArucoId === m.id && hoveredArucoPart === "rotate") ||
                (arucoDrag && arucoDrag.id === m.id && arucoDrag.mode === "rotate");
            const startX = g.center.x + Math.cos(g.angle) * g.ringR;
            const startY = g.center.y + Math.sin(g.angle) * g.ringR;

            ctx.strokeStyle = "#38bdf8";
            ctx.lineWidth = 2;
            ctx.beginPath();
            ctx.moveTo(startX, startY);
            ctx.lineTo(g.rotPos.x, g.rotPos.y);
            ctx.stroke();

            ctx.beginPath();
            ctx.arc(g.rotPos.x, g.rotPos.y, rotHover ? 9.5 : 8, 0, Math.PI * 2);
            ctx.fillStyle = rotHover ? "#38bdf8" : "#f8fafc";
            ctx.fill();
            ctx.strokeStyle = "#0369a1";
            ctx.lineWidth = 2;
            ctx.stroke();

            // Petit point central dans la poignée de rotation
            ctx.beginPath();
            ctx.arc(g.rotPos.x, g.rotPos.y, 2.3, 0, Math.PI * 2);
            ctx.fillStyle = rotHover ? "#07131e" : "#0284c7";
            ctx.fill();

            // Bulle d'angle en direct pendant la rotation
            if (arucoDrag && arucoDrag.id === m.id && arucoDrag.mode === "rotate") {
                const deg = Math.round(((g.angle * 180) / Math.PI + 360) % 360);
                const tag = `${deg}°`;
                ctx.font = "700 11px ui-monospace, monospace";
                const tw = ctx.measureText(tag).width + 12;
                const bx = g.rotPos.x - tw * 0.5;
                const by = g.rotPos.y - 26;
                ctx.fillStyle = "rgba(15, 23, 42, 0.92)";
                ctx.strokeStyle = "#38bdf8";
                ctx.lineWidth = 1.2;
                ctx.beginPath();
                ctx.roundRect(bx, by, tw, 18, 6);
                ctx.fill();
                ctx.stroke();
                ctx.fillStyle = "#f8fafc";
                ctx.textAlign = "center";
                ctx.textBaseline = "middle";
                ctx.fillText(tag, g.rotPos.x, by + 9.5);
            }
        }

        // Bouton flottant « × » (en haut à droite du halo) pour supprimer en 1 clic
        const delHover = hoveredArucoId === m.id && hoveredArucoPart === "delete";
        ctx.beginPath();
        ctx.arc(g.delPos.x, g.delPos.y, delHover ? 11 : 9.5, 0, Math.PI * 2);
        ctx.fillStyle = delHover ? "#ef4444" : "rgba(15, 23, 42, 0.92)";
        ctx.fill();
        ctx.strokeStyle = delHover ? "#fecaca" : "#f87171";
        ctx.lineWidth = 1.6;
        ctx.stroke();

        ctx.strokeStyle = "#ffffff";
        ctx.lineWidth = 1.8;
        ctx.lineCap = "round";
        const r = 3.5;
        ctx.beginPath();
        ctx.moveTo(g.delPos.x - r, g.delPos.y - r);
        ctx.lineTo(g.delPos.x + r, g.delPos.y + r);
        ctx.moveTo(g.delPos.x + r, g.delPos.y - r);
        ctx.lineTo(g.delPos.x - r, g.delPos.y + r);
        ctx.stroke();
    }
    ctx.restore();
}

function roiToFrameNorm(nx, ny, s) {
    const rx = (s.roi_x || 0) / 640.0;
    const ry = (s.roi_y || 0) / 480.0;
    const rw = Math.max(0.05, (s.roi_w || 640) / 640.0);
    const rh = Math.max(0.05, (s.roi_h || 480) / 480.0);
    return { x: rx + nx * rw, y: ry + ny * rh };
}

function roiToCanvasPx(nx, ny, s, w, h) {
    const fn = roiToFrameNorm(nx, ny, s);
    return { x: fn.x * w, y: fn.y * h };
}

function frameNormToRoi(fx, fy, s) {
    const rx = (s.roi_x || 0) / 640.0;
    const ry = (s.roi_y || 0) / 480.0;
    const rw = Math.max(0.05, (s.roi_w || 640) / 640.0);
    const rh = Math.max(0.05, (s.roi_h || 480) / 480.0);
    return {
        x: Math.max(0.01, Math.min(0.99, (fx - rx) / rw)),
        y: Math.max(0.01, Math.min(0.99, (fy - ry) / rh)),
    };
}

function lutColorForElev(elevMm, s, lut) {
    if (!lut || lut.length < 1024) return elevMm < 0 ? "#0ea5e9" : "#22c55e";
    const minE = typeof s.elevation_min_mm === "number" ? s.elevation_min_mm : -220;
    const maxE = typeof s.elevation_max_mm === "number" ? s.elevation_max_mm : 220;
    const t = Math.max(0, Math.min(1, (elevMm - minE) / Math.max(1, maxE - minE)));
    const idx = Math.min(255, Math.round(t * 255)) * 4;
    return `rgb(${lut[idx]}, ${lut[idx + 1]}, ${lut[idx + 2]})`;
}

function formatScaledAlt(elevMm, scaleFactor) {
    if (scaleFactor <= 1) {
        return `${elevMm >= 0 ? "+" : ""}${Math.round(elevMm)} mm`;
    }
    const meters = Math.round(elevMm * scaleFactor);
    return `${meters >= 0 ? "+" : ""}${meters} m`;
}

function drawProfile2D() {
    if (!profileEnabled || !profileCtx || !appState) return;
    const s = appState.settings;
    const lut = appState.lut_rgba;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const cssW = profileCanvas.clientWidth || 640;
    const cssH = profileCanvas.clientHeight || 156;
    const pw = Math.round(cssW * dpr);
    const ph = Math.round(cssH * dpr);
    if (profileCanvas.width !== pw || profileCanvas.height !== ph) {
        profileCanvas.width = pw;
        profileCanvas.height = ph;
    }

    const ctx = profileCtx;
    ctx.save();
    ctx.scale(dpr, dpr);
    const W = cssW;
    const H = cssH;
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = "#080c12";
    ctx.fillRect(0, 0, W, H);

    const padL = 54;
    const padR = 16;
    const padT = 14;
    const padB = 22;
    const plotW = Math.max(40, W - padL - padR);
    const plotH = Math.max(30, H - padT - padB);

    const N = 120;
    const samples = new Array(N);
    let minVal = Infinity;
    let maxVal = -Infinity;
    let maxSlope = 0;

    const fa = roiToFrameNorm(profileA.x, profileA.y, s);
    const fb = roiToFrameNorm(profileB.x, profileB.y, s);
    const distMmApprox = Math.max(40, Math.hypot((fb.x - fa.x) * 640, (fb.y - fa.y) * 480) * 1.5);
    const stepMm = distMmApprox / (N - 1);

    for (let i = 0; i < N; i++) {
        const t = i / (N - 1);
        const fx = fa.x + (fb.x - fa.x) * t;
        const fy = fa.y + (fb.y - fa.y) * t;
        const e = renderer.getElevationAt(fx, fy);
        samples[i] = e;
        if (e !== null) {
            if (e < minVal) minVal = e;
            if (e > maxVal) maxVal = e;
            if (i > 0 && samples[i - 1] !== null) {
                const sl = Math.abs(e - samples[i - 1]) / stepMm;
                if (sl > maxSlope) maxSlope = sl;
            }
        }
    }

    const scaleSel = document.getElementById("selProfileScale");
    const scaleFactor = scaleSel ? parseFloat(scaleSel.value) || 1 : 1;

    if (!Number.isFinite(minVal) || !Number.isFinite(maxVal)) {
        ctx.fillStyle = "#94a3b8";
        ctx.font = "600 12px system-ui, sans-serif";
        ctx.textAlign = "center";
        ctx.fillText("En attente des données de relief…", W * 0.5, H * 0.5);
        ctx.restore();
        return;
    }

    // Plage verticale douce incluant toujours le niveau de la mer (0 mm)
    const span = Math.max(60, maxVal - minVal);
    const yMin = Math.min(-25, Math.floor((minVal - span * 0.12) / 20) * 20);
    const yMax = Math.max(40, Math.ceil((maxVal + span * 0.16) / 20) * 20);
    const elevToY = (e) => padT + plotH * (1 - (e - yMin) / Math.max(1, yMax - yMin));

    // Grille horizontale alignée sur l'espacement des courbes de niveau
    const stepC = Math.max(10, Math.round(s.contour_interval_mm || 20));
    const firstTick = Math.ceil(yMin / stepC) * stepC;
    ctx.font = "600 10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    for (let e = firstTick; e <= yMax; e += stepC) {
        const gy = elevToY(e);
        const isZero = Math.abs(e) < 0.5;
        ctx.strokeStyle = isZero ? "rgba(56, 189, 248, 0.65)" : "rgba(148, 163, 184, 0.14)";
        ctx.lineWidth = isZero ? 1.5 : 1;
        if (isZero) ctx.setLineDash([5, 4]);
        ctx.beginPath();
        ctx.moveTo(padL, gy);
        ctx.lineTo(padL + plotW, gy);
        ctx.stroke();
        ctx.setLineDash([]);

        if (isZero || Math.abs(e - firstTick) % (stepC * 2) < 1 || e === yMax) {
            ctx.fillStyle = isZero ? "#38bdf8" : "#64748b";
            ctx.fillText(formatScaledAlt(e, scaleFactor), padL - 6, gy);
        }
    }

    const seaY = elevToY(0);
    const baseY = padT + plotH;

    // Remplissage coloré selon la palette topographique active (colonne par colonne)
    const colW = plotW / (N - 1) + 0.8;
    for (let i = 0; i < N; i++) {
        const e = samples[i];
        if (e === null) continue;
        const x = padL + (i / (N - 1)) * plotW;
        const y = elevToY(e);

        // Eau marine translucide au-dessus du fond si sous le niveau de la mer (0 mm)
        if (e < 0) {
            ctx.fillStyle = "rgba(14, 165, 233, 0.28)";
            ctx.fillRect(x, seaY, colW, Math.max(0, y - seaY));
        }

        ctx.fillStyle = lutColorForElev(e, s, lut);
        ctx.globalAlpha = 0.82;
        ctx.fillRect(x, y, colW, Math.max(0, baseY - y));
        ctx.globalAlpha = 1.0;
    }

    // Ligne de crête nette par-dessus le profil
    ctx.strokeStyle = "#f8fafc";
    ctx.lineWidth = 2;
    ctx.beginPath();
    let started = false;
    for (let i = 0; i < N; i++) {
        const e = samples[i];
        if (e === null) {
            started = false;
            continue;
        }
        const x = padL + (i / (N - 1)) * plotW;
        const y = elevToY(e);
        if (!started) {
            ctx.moveTo(x, y);
            started = true;
        } else {
            ctx.lineTo(x, y);
        }
    }
    ctx.stroke();

    // Repères A et B sur l'axe horizontal
    ctx.fillStyle = "#fef08a";
    ctx.font = "800 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText("A", padL, H - 8);
    ctx.textAlign = "right";
    ctx.fillText("B", padL + plotW, H - 8);
    ctx.fillStyle = "#64748b";
    ctx.font = "600 10px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(
        `Coupe A → B (${Math.round(distMmApprox / 10)} cm de sable • courbes tous les ${formatScaledAlt(stepC, scaleFactor).replace("+", "")})`,
        padL + plotW * 0.5,
        H - 8
    );

    // Curseur interactif au survol de la courbe 2D
    if (profileHoverT !== null) {
        const hi = Math.min(N - 1, Math.max(0, Math.round(profileHoverT * (N - 1))));
        const he = samples[hi];
        const hx = padL + profileHoverT * plotW;
        ctx.strokeStyle = "rgba(56, 189, 248, 0.85)";
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(hx, padT);
        ctx.lineTo(hx, baseY);
        ctx.stroke();

        if (he !== null) {
            const hy = elevToY(he);
            ctx.beginPath();
            ctx.arc(hx, hy, 4.5, 0, Math.PI * 2);
            ctx.fillStyle = "#38bdf8";
            ctx.fill();
            ctx.strokeStyle = "#ffffff";
            ctx.lineWidth = 1.5;
            ctx.stroke();

            const tag = formatScaledAlt(he, scaleFactor);
            ctx.font = "700 11px ui-monospace, monospace";
            const tw = ctx.measureText(tag).width + 10;
            const bx = Math.min(padL + plotW - tw, Math.max(padL, hx - tw * 0.5));
            const by = Math.max(padT, hy - 22);
            ctx.fillStyle = "rgba(15, 23, 42, 0.92)";
            ctx.fillRect(bx, by, tw, 17);
            ctx.strokeStyle = "#38bdf8";
            ctx.lineWidth = 1;
            ctx.strokeRect(bx, by, tw, 17);
            ctx.fillStyle = "#f8fafc";
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText(tag, bx + tw * 0.5, by + 8.5);
        }
    }

    ctx.restore();

    const statsEl = document.getElementById("txtProfileStats");
    if (statsEl) {
        const dh = maxVal - minVal;
        const slopeDeg = Math.round((Math.atan(maxSlope) * 180) / Math.PI);
        statsEl.textContent = `Min ${formatScaledAlt(minVal, scaleFactor)} • Max ${formatScaledAlt(maxVal, scaleFactor)} • Δh ${formatScaledAlt(dh, scaleFactor).replace("+", "")} • Pente max ${slopeDeg}°`;
    }
}

function syncProfileToServer() {
    const projectChk = document.getElementById("chkProfileProject");
    const shouldProject = profileEnabled && (!projectChk || projectChk.checked);
    if (shouldProject) {
        sendCmd({
            cmd: "set_profile_line",
            enabled: true,
            ax: profileA.x,
            ay: profileA.y,
            bx: profileB.x,
            by: profileB.y,
        });
    } else {
        sendCmd({ cmd: "set_profile_line", enabled: false });
    }
}

function renderLoop() {
    if (appState && currentView !== "rgb") {
        renderer.render(appState.settings, {
            viewMode: currentView === "depth" ? 1 : 0,
            useFullFramePreview: true,
        });
    }
    drawOverlay();
    if (profileEnabled) {
        drawProfile2D();
    }
    requestAnimationFrame(renderLoop);
}
requestAnimationFrame(renderLoop);

// --- Interactions souris sur le viewport ---
function getNormCoords(ev) {
    const rect = overlayCanvas.getBoundingClientRect();
    return {
        x: Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width)),
        y: Math.max(0, Math.min(1, (ev.clientY - rect.top) / rect.height)),
    };
}

overlayCanvas.addEventListener("contextmenu", (e) => e.preventDefault());

overlayCanvas.addEventListener("pointerdown", (ev) => {
    const p = getNormCoords(ev);
    const w = overlayCanvas.clientWidth || 640;
    const h = overlayCanvas.clientHeight || 480;
    const px = p.x * w;
    const py = p.y * h;

    if (drawingRoiMode) {
        dragStart = p;
        dragCurrent = p;
        overlayCanvas.setPointerCapture(ev.pointerId);
        return;
    }

    // Manipulation directe des pions ArUco virtuels (sans aucun mode à activer/désactiver !)
    if (appState) {
        const hit = hitTestAruco(px, py, appState.settings, w, h);
        if (hit) {
            if (ev.button === 2 || hit.kind === "delete") {
                const id = hit.marker.id;
                if (selectedArucoId === id) selectedArucoId = null;
                sendCmd({ cmd: "aruco_remove_virtual", id });
                lastMarkersKey = "";
                return;
            }
            if (ev.button === 0) {
                selectedArucoId = hit.marker.id;
                lastMarkersKey = "";
                renderArucoStatus(currentMarkers);
                const rp = frameNormToRoi(p.x, p.y, appState.settings);
                if (hit.kind === "rotate") {
                    arucoDrag = {
                        mode: "rotate",
                        id: hit.marker.id,
                        role: hit.marker.role,
                        nx: hit.marker.x,
                        ny: hit.marker.y,
                        angleRad: hit.marker.angle || 0,
                        offsetX: 0,
                        offsetY: 0,
                        lastSentMs: 0,
                    };
                } else {
                    arucoDrag = {
                        mode: "move",
                        id: hit.marker.id,
                        role: hit.marker.role,
                        nx: hit.marker.x,
                        ny: hit.marker.y,
                        angleRad: hit.marker.angle || 0,
                        offsetX: hit.marker.x - rp.x,
                        offsetY: hit.marker.y - rp.y,
                        lastSentMs: 0,
                    };
                }
                overlayCanvas.style.cursor = "grabbing";
                overlayCanvas.setPointerCapture(ev.pointerId);
                return;
            }
        } else if (selectedArucoId !== null && ev.button === 0) {
            // Clic dans le vide : désélectionne proprement le pion
            selectedArucoId = null;
            lastMarkersKey = "";
            renderArucoStatus(currentMarkers);
        }
    }

    if (profileEnabled && appState && ev.button === 0) {
        const s = appState.settings;
        const aPx = roiToCanvasPx(profileA.x, profileA.y, s, w, h);
        const bPx = roiToCanvasPx(profileB.x, profileB.y, s, w, h);
        const dA = Math.hypot(px - aPx.x, py - aPx.y);
        const dB = Math.hypot(px - bPx.x, py - bPx.y);
        if (dA <= 22 || dB <= 22) {
            profileDragTarget = dA <= dB ? "A" : "B";
            overlayCanvas.setPointerCapture(ev.pointerId);
            return;
        }
        if (appState.using_virtual) {
            isSculpting = true;
            sculptDelta = 14.0;
            sendCmd({ cmd: "sculpt", nx: p.x, ny: p.y, radius: 0.09, delta_mm: sculptDelta });
            overlayCanvas.setPointerCapture(ev.pointerId);
        } else {
            const rp = frameNormToRoi(p.x, p.y, s);
            profileA = rp;
            profileB = { x: rp.x, y: rp.y };
            profileDragTarget = "B";
            overlayCanvas.setPointerCapture(ev.pointerId);
            syncProfileToServer();
        }
    } else if (appState && appState.using_virtual) {
        isSculpting = true;
        sculptDelta = ev.button === 2 ? -14.0 : 14.0;
        sendCmd({ cmd: "sculpt", nx: p.x, ny: p.y, radius: 0.09, delta_mm: sculptDelta });
        overlayCanvas.setPointerCapture(ev.pointerId);
    }
});

function sendArucoDragUpdate(drag, force = false) {
    const now = performance.now();
    if (!force && now - drag.lastSentMs < 32) return;
    drag.lastSentMs = now;
    const angleDeg = ((drag.angleRad * 180) / Math.PI + 360) % 360;
    sendCmd({
        cmd: "aruco_upsert_virtual",
        id: drag.id,
        nx: drag.nx,
        ny: drag.ny,
        angle_deg: angleDeg,
    });
}

overlayCanvas.addEventListener("pointermove", (ev) => {
    const p = getNormCoords(ev);
    const w = overlayCanvas.clientWidth || 640;
    const h = overlayCanvas.clientHeight || 480;
    const px = p.x * w;
    const py = p.y * h;

    const elev = renderer.getElevationAt(p.x, p.y);
    const label = document.getElementById("txtCursorElev");
    if (elev === null) {
        label.textContent = "Altitude : hors portée";
    } else {
        label.textContent = `Altitude : ${elev >= 0 ? "+" : ""}${elev.toFixed(0)} mm (${(elev / 10).toFixed(1)} cm)`;
    }

    if (drawingRoiMode && dragStart) {
        dragCurrent = p;
        return;
    }

    if (arucoDrag && appState) {
        const s = appState.settings;
        if (arucoDrag.mode === "move") {
            const rp = frameNormToRoi(p.x, p.y, s);
            arucoDrag.nx = Math.max(0.03, Math.min(0.97, rp.x + arucoDrag.offsetX));
            arucoDrag.ny = Math.max(0.03, Math.min(0.97, rp.y + arucoDrag.offsetY));
        } else if (arucoDrag.mode === "rotate") {
            const center = roiToCanvasPx(arucoDrag.nx, arucoDrag.ny, s, w, h);
            let ang = Math.atan2(py - center.y, px - center.x);
            // Maintenir Shift magnétise par pas de 15° (comme dans Keynote / Freeform)
            if (ev.shiftKey) {
                const step = Math.PI / 12;
                ang = Math.round(ang / step) * step;
            }
            arucoDrag.angleRad = ang;
        }
        sendArucoDragUpdate(arucoDrag, false);
        overlayCanvas.style.cursor = "grabbing";
        return;
    }

    if (profileDragTarget && appState) {
        const rp = frameNormToRoi(p.x, p.y, appState.settings);
        if (profileDragTarget === "A") profileA = rp;
        else profileB = rp;
        syncProfileToServer();
        return;
    }

    if (isSculpting) {
        sendCmd({ cmd: "sculpt", nx: p.x, ny: p.y, radius: 0.09, delta_mm: sculptDelta * 0.45 });
        return;
    }

    // Retour curseur intelligent au survol
    if (appState) {
        const hit = hitTestAruco(px, py, appState.settings, w, h);
        hoveredArucoId = hit ? hit.marker.id : null;
        hoveredArucoPart = hit ? hit.kind : null;
        if (hit) {
            overlayCanvas.style.cursor = hit.kind === "delete" ? "pointer" : "grab";
        } else {
            overlayCanvas.style.cursor = "crosshair";
        }
    }
});

overlayCanvas.addEventListener("pointerup", () => {
    if (drawingRoiMode && dragStart && dragCurrent) {
        const x0 = Math.round(Math.min(dragStart.x, dragCurrent.x) * 640);
        const y0 = Math.round(Math.min(dragStart.y, dragCurrent.y) * 480);
        const w = Math.round(Math.abs(dragCurrent.x - dragStart.x) * 640);
        const h = Math.round(Math.abs(dragCurrent.y - dragStart.y) * 480);
        if (w >= 24 && h >= 24) {
            updateSettings({ roi_x: x0, roi_y: y0, roi_w: w, roi_h: h });
            showToast(`Zone du bac définie : ${w}×${h} px`);
        }
        dragStart = null;
        dragCurrent = null;
        if (wizardStep !== 2) {
            drawingRoiMode = false;
            document.getElementById("btnDrawRoi").classList.remove("primary");
            document.getElementById("txtHint").textContent = "Survolez la carte pour lire l'altitude.";
        }
    }
    if (arucoDrag) {
        sendArucoDragUpdate(arucoDrag, true);
        arucoDrag = null;
        overlayCanvas.style.cursor = hoveredArucoId !== null ? "grab" : "crosshair";
    }
    profileDragTarget = null;
    isSculpting = false;
});

overlayCanvas.addEventListener("pointerleave", () => {
    if (!arucoDrag) {
        hoveredArucoId = null;
        hoveredArucoPart = null;
    }
});

// Molette au-dessus d'un pion orientable (Port/Phare ou Girouette) = rotation fluide par pas de 15°
overlayCanvas.addEventListener(
    "wheel",
    (ev) => {
        if (!appState) return;
        const p = getNormCoords(ev);
        const w = overlayCanvas.clientWidth || 640;
        const h = overlayCanvas.clientHeight || 480;
        const hit = hitTestAruco(p.x * w, p.y * h, appState.settings, w, h);
        const target =
            hit && isOrientableRole(hit.marker.role)
                ? hit.marker
                : selectedArucoId !== null
                ? currentMarkers.find((m) => m.id === selectedArucoId && m.virtual && isOrientableRole(m.role))
                : null;
        if (!target) return;
        ev.preventDefault();
        selectedArucoId = target.id;
        const deltaDeg = ev.deltaY > 0 ? 15 : -15;
        sendCmd({ cmd: "aruco_rotate_virtual", id: target.id, delta_deg: deltaDeg });
    },
    { passive: false }
);

if (profileCanvas) {
    profileCanvas.addEventListener("pointermove", (ev) => {
        const rect = profileCanvas.getBoundingClientRect();
        const padL = 54;
        const padR = 16;
        const x = ev.clientX - rect.left;
        const t = (x - padL) / Math.max(40, rect.width - padL - padR);
        profileHoverT = t >= 0 && t <= 1 ? t : null;
    });
    profileCanvas.addEventListener("pointerleave", () => {
        profileHoverT = null;
    });
}

// --- Liaison des boutons & raccourcis ---
function setProfileEnabled(enabled) {
    profileEnabled = enabled;
    const panel = document.getElementById("profilePanel");
    const btn = document.getElementById("btnProfileMode");
    if (panel) panel.classList.toggle("hidden", !enabled);
    if (btn) btn.classList.toggle("primary", enabled);
    if (enabled) {
        drawingRoiMode = false;
        document.getElementById("btnDrawRoi").classList.remove("primary");
        document.getElementById("txtHint").textContent =
            "Coupe 2D active : glissez les poignées A ou B sur la carte (survolez la courbe pour repérer l'altitude).";
    } else {
        profileHoverT = null;
        document.getElementById("txtHint").textContent = "Survolez la carte pour lire l'altitude.";
    }
    syncProfileToServer();
}

const btnProfileMode = document.getElementById("btnProfileMode");
if (btnProfileMode) {
    btnProfileMode.onclick = () => setProfileEnabled(!profileEnabled);
}
const btnProfileClose = document.getElementById("btnProfileClose");
if (btnProfileClose) {
    btnProfileClose.onclick = () => setProfileEnabled(false);
}
const chkProfileProject = document.getElementById("chkProfileProject");
if (chkProfileProject) {
    chkProfileProject.onchange = () => syncProfileToServer();
}

document.getElementById("btnOpenProjector").onclick = openProjectorWindow;
document.getElementById("btnStartWizard").onclick = () => openWizard(1);
document.getElementById("btnCloseWizard").onclick = closeWizard;
document.getElementById("btnWizPrev").onclick = () => {
    if (wizardStep > 1) applyWizardStep(wizardStep - 1);
};
document.getElementById("btnWizNext").onclick = () => {
    if (wizardStep < 4) applyWizardStep(wizardStep + 1);
    else closeWizard();
};

document.getElementById("btnHelp").onclick = () => {
    document.getElementById("helpModal").classList.remove("hidden");
};
document.getElementById("btnCloseHelp").onclick = () => {
    document.getElementById("helpModal").classList.add("hidden");
};
document.getElementById("helpModal").onclick = (e) => {
    if (e.target.id === "helpModal") {
        document.getElementById("helpModal").classList.add("hidden");
    }
};

document.getElementById("btnQuit").onclick = () => {
    if (window.__MAGIC_SAND_NATIVE__) {
        sendCmd({ cmd: "shutdown" });
        return;
    }
    if (confirm("Fermer Magic Sand et arrêter la caméra Kinect ?")) {
        sendCmd({ cmd: "shutdown" });
        showToast("Magic Sand arrêté proprement. Vous pouvez fermer cet onglet.");
    }
};

document.querySelectorAll("#viewTabs .seg-btn").forEach((btn) => {
    btn.onclick = () => setViewMode(btn.dataset.view);
});

document.getElementById("btnDrawRoi").onclick = () => {
    drawingRoiMode = !drawingRoiMode;
    document.getElementById("btnDrawRoi").classList.toggle("primary", drawingRoiMode);
    document.getElementById("txtHint").textContent = drawingRoiMode
        ? "Cliquez et glissez sur l'image pour tracer le rectangle du bac à sable."
        : "Survolez la carte pour lire l'altitude.";
};

document.getElementById("btnResetRoi").onclick = () => {
    sendCmd({ cmd: "reset_roi" });
    showToast("Zone du bac réinitialisée (pleine image).");
};

document.querySelectorAll("[data-proj]").forEach((btn) => {
    btn.onclick = () => updateSettings({ projector_mode: btn.dataset.proj });
});

document.querySelectorAll("[data-source]").forEach((btn) => {
    btn.onclick = () => updateSettings({ source_mode: btn.dataset.source });
});

document.getElementById("btnCalibratePlane").onclick = () => {
    sendCmd({ cmd: "calibrate_base_plane" });
};

document.getElementById("rngSeaLevel").oninput = (e) => {
    const v = parseFloat(e.target.value);
    document.getElementById("valSeaLevel").textContent = `${Math.round(v)} mm`;
    updateSettings({ sea_level_mm: v });
};

document.getElementById("chkContours").onchange = (e) => {
    updateSettings({ draw_contours: e.target.checked });
};

document.getElementById("rngContourInterval").oninput = (e) => {
    const v = parseFloat(e.target.value);
    document.getElementById("valContourInterval").textContent = `${Math.round(v)} mm`;
    updateSettings({ contour_interval_mm: v });
};

document.getElementById("chkHillshade").onchange = (e) => {
    updateSettings({ hillshade: e.target.checked });
};

let tiltTimer = null;
function sendKinectTilt(deg, immediate = false) {
    const clamped = Math.max(-27, Math.min(27, Math.round(deg)));
    document.getElementById("rngKinectTilt").value = String(clamped);
    document.getElementById("valKinectTilt").textContent = `${clamped > 0 ? "+" : ""}${clamped}°`;
    clearTimeout(tiltTimer);
    if (immediate) {
        sendCmd({ cmd: "set_kinect_tilt", angle_deg: clamped });
    } else {
        tiltTimer = setTimeout(() => {
            sendCmd({ cmd: "set_kinect_tilt", angle_deg: clamped });
        }, 160);
    }
}

document.getElementById("rngKinectTilt").oninput = (e) => {
    sendKinectTilt(parseFloat(e.target.value), false);
};
document.getElementById("rngKinectTilt").onchange = (e) => {
    sendKinectTilt(parseFloat(e.target.value), true);
};
document.getElementById("btnTiltDown5").onclick = () => {
    sendKinectTilt(parseFloat(document.getElementById("rngKinectTilt").value) - 5, true);
};
document.getElementById("btnTiltDown1").onclick = () => {
    sendKinectTilt(parseFloat(document.getElementById("rngKinectTilt").value) - 1, true);
};
document.getElementById("btnTiltZero").onclick = () => sendKinectTilt(0, true);
document.getElementById("btnTiltUp1").onclick = () => {
    sendKinectTilt(parseFloat(document.getElementById("rngKinectTilt").value) + 1, true);
};
document.getElementById("btnTiltUp5").onclick = () => {
    sendKinectTilt(parseFloat(document.getElementById("rngKinectTilt").value) + 5, true);
};

document.getElementById("rngAvgSlots").oninput = (e) => {
    const v = parseInt(e.target.value, 10);
    document.getElementById("valAvgSlots").textContent = `${v}`;
    updateSettings({ num_averaging_slots: v });
};

document.getElementById("rngCeiling").oninput = (e) => {
    const v = parseFloat(e.target.value);
    document.getElementById("valCeiling").textContent = `${Math.round(v)} mm`;
    updateSettings({ ceiling_depth_mm: v });
};

document.getElementById("rngElevRange").oninput = (e) => {
    const v = parseFloat(e.target.value);
    document.getElementById("valElevRange").textContent = `±${Math.round(v)} mm`;
    updateSettings({ elevation_min_mm: -v, elevation_max_mm: v });
};

document.getElementById("chkSpatial").onchange = (e) => updateSettings({ spatial_filtering: e.target.checked });
document.getElementById("chkBigChange").onchange = (e) => updateSettings({ follow_big_changes: e.target.checked });
document.getElementById("chkInpaint").onchange = (e) => updateSettings({ inpaint_outliers: e.target.checked });
document.getElementById("chkFullFrame").onchange = (e) => updateSettings({ full_frame_filtering: e.target.checked });
document.getElementById("chkFlipX").onchange = (e) => updateSettings({ flip_x: e.target.checked });
document.getElementById("chkFlipY").onchange = (e) => updateSettings({ flip_y: e.target.checked });
document.getElementById("chkShowRoi").onchange = (e) => updateSettings({ show_roi_on_projector: e.target.checked });

document.getElementById("btnResetQuad").onclick = () => sendCmd({ cmd: "reset_quad" });
document.getElementById("btnSaveSettings").onclick = () => sendCmd({ cmd: "save_settings" });
document.getElementById("btnResetAll").onclick = () => sendCmd({ cmd: "reset_settings" });
document.getElementById("btnSimReset").onclick = () => sendCmd({ cmd: "sim_reset" });
document.getElementById("btnSimFlatten").onclick = () => sendCmd({ cmd: "sim_flatten" });

// --- Contrôles des 3 Jeux Magic-Sand ---
document.getElementById("btnGameNone").onclick = () => {
    selectGameTab("none");
    sendCmd({ cmd: "game_stop" });
};

document.getElementById("btnGameMothers").onclick = () => {
    selectGameTab("mothers");
    sendCmd({ cmd: "game_start_mothers" });
};
document.getElementById("btnRelocateMothers").onclick = () => {
    sendCmd({ cmd: "game_relocate_mothers" });
};
document.getElementById("btnRestartMothers").onclick = () => {
    sendCmd({ cmd: "game_start_mothers" });
};

document.getElementById("btnGame2P").onclick = () => {
    selectGameTab("sandimals_2p");
    const diff = parseInt(document.getElementById("sel2PDiff").value, 10);
    const dur = parseInt(document.getElementById("sel2PDur").value, 10);
    sendCmd({ cmd: "game_start_sandimals", difficulty: diff, duration_secs: dur });
};
document.getElementById("btnLaunch2P").onclick = () => {
    const diff = parseInt(document.getElementById("sel2PDiff").value, 10);
    const dur = parseInt(document.getElementById("sel2PDur").value, 10);
    sendCmd({ cmd: "game_start_sandimals", difficulty: diff, duration_secs: dur });
};

document.getElementById("btnGameIsland").onclick = () => {
    selectGameTab("island");
    const id = document.getElementById("selIsland").value || "random";
    const rotation_mode = document.getElementById("selIslandRotMode").value || "auto_45";
    sendCmd({ cmd: "game_start_island", island_id: id, free_practice: true, rotation_mode });
};
document.getElementById("selIsland").onchange = (e) => {
    if (e.target.value !== "random") {
        sendCmd({ cmd: "game_island_select", island_id: e.target.value });
    }
};
document.getElementById("selIslandRotMode").onchange = (e) => {
    sendCmd({ cmd: "game_island_rotation_mode", mode: e.target.value });
};
document.getElementById("btnIslandRot90").onclick = () => {
    sendCmd({ cmd: "game_island_rotate_90" });
};
document.getElementById("btnIslandTimed").onclick = () => {
    const id = document.getElementById("selIsland").value || "random";
    const rotation_mode = document.getElementById("selIslandRotMode").value || "auto_45";
    sendCmd({ cmd: "game_start_island", island_id: id, free_practice: false, rotation_mode });
};
document.getElementById("btnIslandFree").onclick = () => {
    const id = document.getElementById("selIsland").value || "random";
    const rotation_mode = document.getElementById("selIslandRotMode").value || "auto_45";
    sendCmd({ cmd: "game_start_island", island_id: id, free_practice: true, rotation_mode });
};
document.getElementById("btnIslandNext").onclick = () => {
    sendCmd({ cmd: "game_island_next" });
};

// --- Contrôles Addon Pluie & Rivières ---
document.getElementById("chkWaterEnabled").onchange = (e) => {
    sendCmd({ cmd: "water_toggle", enabled: e.target.checked });
};
document.getElementById("chkWaterRain").onchange = (e) => {
    sendCmd({ cmd: "water_toggle", rain: e.target.checked });
};
document.getElementById("chkWaterHand").onchange = (e) => {
    sendCmd({ cmd: "water_toggle", hand_rain: e.target.checked });
};
document.getElementById("chkWaterSprings").onchange = (e) => {
    sendCmd({ cmd: "water_toggle", springs: e.target.checked });
};
document.getElementById("btnRainstorm").onclick = () => {
    sendCmd({ cmd: "water_rainstorm" });
};
document.getElementById("btnFlood").onclick = () => {
    sendCmd({ cmd: "water_flood" });
};
document.getElementById("btnWaterClear").onclick = () => {
    sendCmd({ cmd: "water_clear" });
};

// --- Contrôles Pions ArUco (physiques & simulateur virtuel) ---
document.getElementById("chkArucoEnabled").onchange = (e) => {
    updateSettings({ aruco_enabled: e.target.checked });
};
document.getElementById("chkArucoPad").onchange = (e) => {
    updateSettings({ aruco_projector_pad: e.target.checked });
};
document.getElementById("rngArucoOffX").oninput = (e) => {
    const v = parseInt(e.target.value, 10);
    document.getElementById("valArucoOffX").textContent = `${v > 0 ? "+" : ""}${v} px`;
    updateSettings({ aruco_rgb_offset_x: v });
};
document.getElementById("rngArucoOffY").oninput = (e) => {
    const v = parseInt(e.target.value, 10);
    document.getElementById("valArucoOffY").textContent = `${v > 0 ? "+" : ""}${v} px`;
    updateSettings({ aruco_rgb_offset_y: v });
};
function spawnOrPlaceArucoRole(role, dropRoiPos = null) {
    const def = ARUCO_ROLE_DEFS[role];
    if (!def) return;
    const usedIds = new Set(currentMarkers.map((m) => m.id));
    let id = def.ids.find((cand) => !usedIds.has(cand));

    if (id === undefined) {
        // Si tous les IDs de ce rôle sont déjà posés (ex. Nuage #10 ou Girouette #11)
        const existingVirt = currentMarkers.find((m) => def.ids.includes(m.id) && m.virtual);
        if (existingVirt && dropRoiPos) {
            // Glisser-déposer déplace simplement le pion existant à l'endroit choisi !
            const deg = Math.round((((existingVirt.angle || 0) * 180) / Math.PI + 360) % 360);
            sendCmd({ cmd: "aruco_upsert_virtual", id: existingVirt.id, nx: dropRoiPos.x, ny: dropRoiPos.y, angle_deg: deg });
            selectedArucoId = existingVirt.id;
            lastMarkersKey = "";
            renderArucoStatus(currentMarkers);
            return;
        }
        if (existingVirt) {
            selectedArucoId = existingVirt.id;
            lastMarkersKey = "";
            renderArucoStatus(currentMarkers);
            showToast(`${def.label} #${existingVirt.id} déjà sur la carte — glissez-le directement !`);
            return;
        }
        showToast(`Tous les pions ${def.label} sont déjà utilisés.`);
        return;
    }

    let pos = dropRoiPos;
    if (!pos) {
        // Place près du centre avec léger décalage en spirale pour ne jamais empiler deux pions
        const n = currentMarkers.length;
        const ang = n * 2.1;
        const rad = n === 0 ? 0 : Math.min(0.22, 0.07 + n * 0.025);
        pos = {
            x: Math.max(0.12, Math.min(0.88, 0.5 + Math.cos(ang) * rad)),
            y: Math.max(0.12, Math.min(0.88, 0.5 + Math.sin(ang) * rad)),
        };
    }
    sendCmd({ cmd: "aruco_upsert_virtual", id, nx: pos.x, ny: pos.y, angle_deg: 0 });
    selectedArucoId = id;
    lastMarkersKey = "";
    renderArucoStatus(currentMarkers);
}

document.querySelectorAll("#arucoPalette .aruco-tile").forEach((tile) => {
    const role = tile.dataset.arucoRole;
    tile.onclick = () => spawnOrPlaceArucoRole(role, null);
    tile.addEventListener("dragstart", (ev) => {
        paletteDragRole = role;
        if (ev.dataTransfer) {
            ev.dataTransfer.setData("text/plain", role);
            ev.dataTransfer.effectAllowed = "copy";
        }
    });
    tile.addEventListener("dragend", () => {
        paletteDragRole = null;
        paletteDropPos = null;
        document.getElementById("viewportWrap").classList.remove("drop-active");
    });
});

const viewportWrap = document.getElementById("viewportWrap");
if (viewportWrap) {
    viewportWrap.addEventListener("dragover", (ev) => {
        if (!paletteDragRole) return;
        ev.preventDefault();
        if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
        viewportWrap.classList.add("drop-active");
        const rect = overlayCanvas.getBoundingClientRect();
        paletteDropPos = {
            x: Math.max(0, Math.min(rect.width, ev.clientX - rect.left)),
            y: Math.max(0, Math.min(rect.height, ev.clientY - rect.top)),
        };
    });
    viewportWrap.addEventListener("dragleave", (ev) => {
        if (!viewportWrap.contains(ev.relatedTarget)) {
            viewportWrap.classList.remove("drop-active");
            paletteDropPos = null;
        }
    });
    viewportWrap.addEventListener("drop", (ev) => {
        if (!paletteDragRole || !appState) return;
        ev.preventDefault();
        const role = paletteDragRole;
        paletteDragRole = null;
        paletteDropPos = null;
        viewportWrap.classList.remove("drop-active");
        const rect = overlayCanvas.getBoundingClientRect();
        const fx = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
        const fy = Math.max(0, Math.min(1, (ev.clientY - rect.top) / rect.height));
        const rp = frameNormToRoi(fx, fy, appState.settings);
        spawnOrPlaceArucoRole(role, rp);
    });
}

document.getElementById("btnArucoClear").onclick = () => {
    selectedArucoId = null;
    sendCmd({ cmd: "aruco_clear_virtual" });
    showToast("Pions virtuels retirés.");
};

// --- Navigation par 4 onglets compacts dans la barre latérale ---
function selectSidebarTab(tabName) {
    document.querySelectorAll("#sidebarTabs .sidebar-tab").forEach((btn) => {
        btn.classList.toggle("active", btn.dataset.stab === tabName);
    });
    document.querySelectorAll(".sidebar-pane").forEach((pane) => {
        pane.classList.toggle("hidden", pane.id !== `stab-${tabName}`);
    });
}
document.querySelectorAll("#sidebarTabs .sidebar-tab").forEach((btn) => {
    btn.onclick = () => selectSidebarTab(btn.dataset.stab);
});

// Raccourcis clavier (pions ArUco sélectionnés + jeux + Pause/Run)
window.addEventListener("keydown", (e) => {
    if (e.target.tagName === "INPUT" || e.target.tagName === "SELECT") return;
    if (selectedArucoId !== null) {
        if (e.key === "Backspace" || e.key === "Delete") {
            e.preventDefault();
            const id = selectedArucoId;
            selectedArucoId = null;
            sendCmd({ cmd: "aruco_remove_virtual", id });
            lastMarkersKey = "";
            return;
        } else if (e.key === "Escape") {
            selectedArucoId = null;
            lastMarkersKey = "";
            renderArucoStatus(currentMarkers);
            return;
        } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
            const sel = currentMarkers.find((m) => m.id === selectedArucoId && m.virtual);
            if (sel && isOrientableRole(sel.role)) {
                e.preventDefault();
                sendCmd({
                    cmd: "aruco_rotate_virtual",
                    id: sel.id,
                    delta_deg: e.key === "ArrowRight" ? 15 : -15,
                });
                return;
            }
        }
    }
    if (e.code === "Space" && appState) {
        e.preventDefault();
        const next = appState.settings.projector_mode === "topo" ? "pause_black" : "topo";
        updateSettings({ projector_mode: next });
    } else if (e.key === "m" || e.key === "M") {
        selectSidebarTab("games");
        selectGameTab("mothers");
        sendCmd({ cmd: "game_start_mothers" });
    } else if (["1", "2", "3", "4"].includes(e.key)) {
        const diff = parseInt(e.key, 10) - 1;
        document.getElementById("sel2PDiff").value = String(diff);
        selectSidebarTab("games");
        selectGameTab("sandimals_2p");
        sendCmd({ cmd: "game_start_sandimals", difficulty: diff, duration_secs: 300 });
    }
});

connectWs();
