import { SandWebGLRenderer } from "/shader_renderer.js";
import { GameOverlayRenderer } from "/game_overlay.js";

const glCanvas = document.getElementById("glCanvas");
const rgbCanvas = document.getElementById("rgbCanvas");
const rgbCtx = rgbCanvas.getContext("2d");
const overlayCanvas = document.getElementById("overlayCanvas");
const overlayCtx = overlayCanvas.getContext("2d");

const renderer = new SandWebGLRenderer(glCanvas, { isProjector: false });
const gameOverlay = new GameOverlayRenderer({ isProjector: false });
let gameUiTab = "none"; // onglet jeu sélectionné dans la sidebar
let islandsPopulated = false;

let ws = null;
let appState = null;
let currentView = "topo"; // "topo" | "rgb" | "depth"
let drawingRoiMode = false;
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

    renderThemeList(state.colormaps, s.colormap_id);

    if (!islandsPopulated && state.islands && state.islands.length > 0) {
        islandsPopulated = true;
        const sel = document.getElementById("selIsland");
        sel.innerHTML = `<option value="random">🎲 Île aléatoire</option>`;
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
}

function renderLoop() {
    if (appState && currentView !== "rgb") {
        renderer.render(appState.settings, {
            viewMode: currentView === "depth" ? 1 : 0,
            useFullFramePreview: true,
        });
    }
    drawOverlay();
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
    if (drawingRoiMode) {
        dragStart = p;
        dragCurrent = p;
        overlayCanvas.setPointerCapture(ev.pointerId);
    } else if (appState && appState.using_virtual) {
        isSculpting = true;
        sculptDelta = ev.button === 2 ? -14.0 : 14.0;
        sendCmd({ cmd: "sculpt", nx: p.x, ny: p.y, radius: 0.09, delta_mm: sculptDelta });
        overlayCanvas.setPointerCapture(ev.pointerId);
    }
});

overlayCanvas.addEventListener("pointermove", (ev) => {
    const p = getNormCoords(ev);
    const elev = renderer.getElevationAt(p.x, p.y);
    const label = document.getElementById("txtCursorElev");
    if (elev === null) {
        label.textContent = "Altitude : hors portée";
    } else {
        label.textContent = `Altitude : ${elev >= 0 ? "+" : ""}${elev.toFixed(0)} mm (${(elev / 10).toFixed(1)} cm)`;
    }

    if (drawingRoiMode && dragStart) {
        dragCurrent = p;
    } else if (isSculpting) {
        sendCmd({ cmd: "sculpt", nx: p.x, ny: p.y, radius: 0.09, delta_mm: sculptDelta * 0.45 });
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
    isSculpting = false;
});

// --- Liaison des boutons & raccourcis ---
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

// Raccourcis clavier (compatibles Magic-Sand-old : 1-4 = Sandimals 2P, M = Mamans, Espace = Pause/Run)
window.addEventListener("keydown", (e) => {
    if (e.target.tagName === "INPUT" || e.target.tagName === "SELECT") return;
    if (e.code === "Space" && appState) {
        e.preventDefault();
        const next = appState.settings.projector_mode === "topo" ? "pause_black" : "topo";
        updateSettings({ projector_mode: next });
    } else if (e.key === "m" || e.key === "M") {
        selectGameTab("mothers");
        sendCmd({ cmd: "game_start_mothers" });
    } else if (["1", "2", "3", "4"].includes(e.key)) {
        const diff = parseInt(e.key, 10) - 1;
        document.getElementById("sel2PDiff").value = String(diff);
        selectGameTab("sandimals_2p");
        sendCmd({ cmd: "game_start_sandimals", difficulty: diff, duration_secs: 300 });
    }
});

connectWs();
