import { SandWebGLRenderer } from "/shader_renderer.js";
import { GameOverlayRenderer } from "/game_overlay.js";

const glCanvas = document.getElementById("projGlCanvas");
const overlay = document.getElementById("projOverlay");
const octx = overlay.getContext("2d");
const calibHelp = document.getElementById("calibHelp");

const renderer = new SandWebGLRenderer(glCanvas, { isProjector: true });
const gameOverlay = new GameOverlayRenderer({ isProjector: true });

let ws = null;
let appState = null;
let activeHandle = null; // "tl" | "tr" | "br" | "bl" | null

function sendCmd(obj) {
    if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(obj));
    }
}

function connectWs() {
    const proto = location.protocol === "https:" ? "wss" : "ws";
    ws = new WebSocket(`${proto}://${location.host}/ws?role=projector`);
    ws.binaryType = "arraybuffer";

    ws.onmessage = (ev) => {
        if (typeof ev.data === "string") {
            const msg = JSON.parse(ev.data);
            if (msg.type === "state") {
                appState = msg;
                if (msg.lut) renderer.updateLut(msg.lut);
                const isGrid = msg.settings.projector_mode === "calibration_grid";
                calibHelp.style.display = isGrid ? "block" : "none";
            } else if (msg.type === "game") {
                gameOverlay.setGameState(msg);
                if (!msg.water || !msg.water.enabled) {
                    renderer.clearWater();
                }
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
        } else if (pktType === 3) {
            renderer.updateWaterRG8(w, h, buf.subarray(5));
        }
    };

    ws.onclose = () => setTimeout(connectWs, 1200);
}

// --- Poignées de cadrage 4 coins en mode calibration_grid ---
function getCornerList(s) {
    return [
        { id: "tl", label: "HG", x: s.quad_tl_x, y: s.quad_tl_y },
        { id: "tr", label: "HD", x: s.quad_tr_x, y: s.quad_tr_y },
        { id: "br", label: "BD", x: s.quad_br_x, y: s.quad_br_y },
        { id: "bl", label: "BG", x: s.quad_bl_x, y: s.quad_bl_y },
    ];
}

function drawOverlay() {
    const w = window.innerWidth;
    const h = window.innerHeight;
    if (overlay.width !== w || overlay.height !== h) {
        overlay.width = w;
        overlay.height = h;
    }
    octx.clearRect(0, 0, w, h);

    if (!appState) return;

    // 1. Dessine les jeux & l'eau dynamique (quand en mode topographie)
    gameOverlay.draw(octx, w, h, appState.settings);

    // 2. Poignées de cadrage en mode calibration_grid
    if (appState.settings.projector_mode !== "calibration_grid") return;

    const corners = getCornerList(appState.settings);
    octx.strokeStyle = "#facc15";
    octx.lineWidth = 3;
    octx.beginPath();
    corners.forEach((c, idx) => {
        const px = c.x * w;
        const py = c.y * h;
        if (idx === 0) octx.moveTo(px, py);
        else octx.lineTo(px, py);
    });
    octx.closePath();
    octx.stroke();

    for (const c of corners) {
        const px = c.x * w;
        const py = c.y * h;
        octx.fillStyle = activeHandle === c.id ? "#38bdf8" : "#facc15";
        octx.beginPath();
        octx.arc(px, py, 16, 0, Math.PI * 2);
        octx.fill();
        octx.strokeStyle = "#081018";
        octx.lineWidth = 3;
        octx.stroke();

        octx.fillStyle = "#081018";
        octx.font = "bold 11px system-ui";
        octx.textAlign = "center";
        octx.textBaseline = "middle";
        octx.fillText(c.label, px, py);
    }
}

overlay.addEventListener("pointerdown", (ev) => {
    if (!appState || appState.settings.projector_mode !== "calibration_grid") return;
    const w = window.innerWidth;
    const h = window.innerHeight;
    const corners = getCornerList(appState.settings);
    for (const c of corners) {
        const dx = ev.clientX - c.x * w;
        const dy = ev.clientY - c.y * h;
        if (Math.hypot(dx, dy) <= 28) {
            activeHandle = c.id;
            overlay.setPointerCapture(ev.pointerId);
            return;
        }
    }
});

overlay.addEventListener("pointermove", (ev) => {
    resetCursorTimer();
    if (!activeHandle || !appState) return;
    const nx = Math.max(0.0, Math.min(1.0, ev.clientX / window.innerWidth));
    const ny = Math.max(0.0, Math.min(1.0, ev.clientY / window.innerHeight));
    const patch = {
        cmd: "update_settings",
        [`quad_${activeHandle}_x`]: nx,
        [`quad_${activeHandle}_y`]: ny,
    };
    appState.settings[`quad_${activeHandle}_x`] = nx;
    appState.settings[`quad_${activeHandle}_y`] = ny;
    sendCmd(patch);
});

overlay.addEventListener("pointerup", () => {
    if (activeHandle) {
        activeHandle = null;
        sendCmd({ cmd: "save_settings" });
    }
});

function toggleFullscreen() {
    if (window.__MAGIC_SAND_NATIVE__) {
        sendCmd({ cmd: "toggle_projector_fullscreen" });
        return;
    }
    if (!document.fullscreenElement) {
        document.documentElement.requestFullscreen().catch(() => {});
    } else {
        document.exitFullscreen().catch(() => {});
    }
}

document.getElementById("btnFullscreen").onclick = toggleFullscreen;
overlay.addEventListener("dblclick", () => {
    if (!appState || appState.settings.projector_mode !== "calibration_grid") {
        toggleFullscreen();
    }
});

let cursorTimer = null;
function resetCursorTimer() {
    document.body.classList.remove("hide-cursor");
    clearTimeout(cursorTimer);
    if (appState && appState.settings.projector_mode === "calibration_grid") return;
    cursorTimer = setTimeout(() => {
        document.body.classList.add("hide-cursor");
    }, 2000);
}
window.addEventListener("mousemove", resetCursorTimer);
resetCursorTimer();

// Raccourcis clavier (compatibles Magic-Sand-old : 1-4 = Sandimals 2P, M = Mamans, F = Plein écran, Espace = Pause/Run)
window.addEventListener("keydown", (e) => {
    if (e.key === "f" || e.key === "F") {
        toggleFullscreen();
    } else if (e.key === "Escape" && window.__MAGIC_SAND_NATIVE__) {
        sendCmd({ cmd: "exit_projector_fullscreen" });
    } else if (e.code === "Space" && appState) {
        e.preventDefault();
        const next = appState.settings.projector_mode === "topo" ? "pause_black" : "topo";
        sendCmd({ cmd: "update_settings", projector_mode: next });
    } else if (e.key === "w" || e.key === "W") {
        sendCmd({ cmd: "update_settings", projector_mode: "setup_white" });
    } else if (e.key === "g" || e.key === "G") {
        sendCmd({ cmd: "update_settings", projector_mode: "calibration_grid" });
    } else if (e.key === "m" || e.key === "M") {
        sendCmd({ cmd: "game_start_mothers" });
    } else if (["1", "2", "3", "4"].includes(e.key)) {
        sendCmd({ cmd: "game_start_sandimals", difficulty: parseInt(e.key, 10) - 1, duration_secs: 300 });
    }
});

function renderLoop() {
    if (appState) {
        renderer.render(appState.settings, { viewMode: 0, useFullFramePreview: false });
    }
    drawOverlay();
    requestAnimationFrame(renderLoop);
}
requestAnimationFrame(renderLoop);

connectWs();
