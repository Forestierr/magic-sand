import { SandWebGLRenderer } from "/shader_renderer.js";

const glCanvas = document.getElementById("glCanvas");
const rgbCanvas = document.getElementById("rgbCanvas");
const rgbCtx = rgbCanvas.getContext("2d");
const overlayCanvas = document.getElementById("overlayCanvas");
const overlayCtx = overlayCanvas.getContext("2d");

const renderer = new SandWebGLRenderer(glCanvas, { isProjector: false });

let ws = null;
let appState = null;
let currentView = "topo"; // "topo" | "rgb" | "depth"
let drawingRoiMode = false;
let dragStart = null;
let dragCurrent = null;
let isSculpting = false;
let sculptDelta = 0;

// --- Toast notification ---
let toastTimer = null;
function showToast(msg) {
    const el = document.getElementById("toast");
    el.textContent = msg;
    el.classList.add("visible");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("visible"), 3200);
}

// --- WebSocket connection ---
function sendCmd(obj) {
    if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(obj));
    }
}

function updateSettings(patch) {
    sendCmd({ cmd: "update_settings", ...patch });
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
            }
            return;
        }
        const buf = new Uint8Array(ev.data);
        if (buf.length < 5) return;
        const pktType = buf[0];
        const w = buf[1] | (buf[2] << 8);
        const h = buf[3] | (buf[4] << 8);

        if (pktType === 1) {
            // Paquet élévation i16 (dixièmes de mm)
            const aligned = ev.data.slice(5);
            const i16 = new Int16Array(aligned);
            renderer.updateElevationFromI16(w, h, i16);
        } else if (pktType === 2 && currentView === "rgb") {
            // Paquet aperçu RGB 320x240
            drawRgbPreview(w, h, buf.subarray(5));
        }
    };

    ws.onclose = () => {
        document.getElementById("dotKinect").className = "dot err";
        document.getElementById("txtKinect").textContent = "Serveur déconnecté...";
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

// --- Mise à jour de l'interface depuis l'état serveur ---
function handleStateUpdate(state) {
    appState = state;
    const s = state.settings;

    if (state.lut) {
        renderer.updateLut(state.lut);
    }
    if (state.notice) {
        showToast(state.notice);
    }

    // Voyants supérieurs
    const dotK = document.getElementById("dotKinect");
    const txtK = document.getElementById("txtKinect");
    if (state.kinect_connected) {
        dotK.className = "dot ok";
        txtK.textContent = `Kinect 1414 • ${state.kinect_fps.toFixed(0)} FPS`;
    } else {
        dotK.className = "dot warn";
        txtK.textContent = state.kinect_status;
    }

    const dotSrc = document.getElementById("dotSource");
    const txtSrc = document.getElementById("txtSource");
    if (state.using_virtual) {
        dotSrc.className = "dot warn";
        txtSrc.textContent = "Bac virtuel";
        document.getElementById("simTools").classList.remove("hidden");
    } else {
        dotSrc.className = "dot ok";
        txtSrc.textContent = "Kinect en direct";
        document.getElementById("simTools").classList.add("hidden");
    }

    const dotP = document.getElementById("dotPlane");
    const txtP = document.getElementById("txtPlane");
    if (s.plane_calibrated) {
        dotP.className = "dot ok";
        txtP.textContent = "Sol calibré";
    } else {
        dotP.className = "dot warn";
        txtP.textContent = "Sol par défaut";
    }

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

    // Affiche la ROI courante si elle est plus petite que la pleine image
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

    // Rectangle en cours de tracé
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

// --- Interactions souris sur le viewport (ROI + Sculpture virtuelle + Altitude) ---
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
        drawingRoiMode = false;
        dragStart = null;
        dragCurrent = null;
        document.getElementById("btnDrawRoi").classList.remove("primary");
        document.getElementById("txtHint").textContent = "Survolez la carte pour lire l'altitude.";
    }
    isSculpting = false;
});

// --- Liaison des boutons et curseurs ---
document.getElementById("btnOpenProjector").onclick = () => {
    window.open("/projector", "magic_sand_projector", "width=1280,height=720");
};

document.querySelectorAll("#viewTabs .seg-btn").forEach((btn) => {
    btn.onclick = () => {
        currentView = btn.dataset.view;
        document.querySelectorAll("#viewTabs .seg-btn").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
        const isRgb = currentView === "rgb";
        rgbCanvas.classList.toggle("hidden", !isRgb);
        glCanvas.classList.toggle("hidden", isRgb);
        sendCmd({ cmd: "subscribe_rgb", enabled: isRgb });
    };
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

// Raccourcis clavier (compatibles Magic-Sand-old : Espace = Lancer/Pause)
window.addEventListener("keydown", (e) => {
    if (e.target.tagName === "INPUT") return;
    if (e.code === "Space" && appState) {
        e.preventDefault();
        const next = appState.settings.projector_mode === "topo" ? "pause_black" : "topo";
        updateSettings({ projector_mode: next });
    }
});

connectWs();
