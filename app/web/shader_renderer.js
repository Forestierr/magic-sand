/**
 * Moteur de rendu topographique WebGL2 partagé entre l'aperçu enseignant et la fenêtre projecteur.
 *
 * - Texture d'élévation haute précision (`R32F` en mm, filtrage bilinéaire manuel ignorant les pixels invalides)
 * - Texture LUT 1D ColorMap (`RGBA8`, 256 niveaux)
 * - Courbes de niveau topographiques nettes (majeures & mineures, inspirées de Kreylos / Magic-Sand)
 * - Relief ombré 3D (hillshading) optionnel
 * - Homographie projective exacte 3×3 (`u_screenToSand`) pour un cadrage 4 coins sans distorsion diagonale
 * - Modes projecteur : Topographie, Blanc (Setup), Noir (Pause), Mire, et Cibles lumineuses auto (0..3)
 */

const VERT_SRC = `#version 300 es
precision highp float;

in vec2 a_pos;
in vec2 a_uv;
out vec2 v_uv;

void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
`;

const FRAG_SRC = `#version 300 es
precision highp float;

in vec2 v_uv;
out vec4 outColor;

uniform sampler2D u_elevTex;
uniform sampler2D u_lutTex;
uniform sampler2D u_waterTex;
uniform vec2 u_texSize;       // (640.0, 480.0)
uniform vec2 u_viewportSize;  // taille en pixels du canvas
uniform vec4 u_roiNorm;       // ROI échantillonnée pour le rendu (full-frame en aperçu, ROI en projecteur)
uniform vec4 u_sandRoiNorm;   // ROI réelle du bac (pour aligner la texture eau 120x90)
uniform mat3 u_screenToSand;  // homographie projective (screen UV -> sandbox UV [0..1])
uniform float u_elevMin;
uniform float u_elevMax;
uniform int u_drawContours;
uniform float u_contourInterval;
uniform int u_hillshade;
uniform int u_viewMode;       // 0 = topo, 1 = depth gray
uniform int u_projMode;       // 0=topo, 1=white, 2=black, 3=grid, 4=calib_dark, 5..8=spot 0..3
uniform int u_showRoiBorder;
uniform int u_flipX;
uniform int u_flipY;
uniform int u_hasWater;
uniform int u_livingWorld;
uniform float u_time;

const float INVALID_THRESHOLD = -3000.0;

bool sampleElevation(vec2 uv, out float elev) {
    vec2 p = uv * u_texSize - 0.5;
    vec2 f = fract(p);
    ivec2 base = ivec2(floor(p));
    ivec2 maxC = ivec2(u_texSize) - ivec2(1);

    ivec2 c00 = clamp(base, ivec2(0), maxC);
    ivec2 c10 = clamp(base + ivec2(1, 0), ivec2(0), maxC);
    ivec2 c01 = clamp(base + ivec2(0, 1), ivec2(0), maxC);
    ivec2 c11 = clamp(base + ivec2(1, 1), ivec2(0), maxC);

    float e00 = texelFetch(u_elevTex, c00, 0).r;
    float e10 = texelFetch(u_elevTex, c10, 0).r;
    float e01 = texelFetch(u_elevTex, c01, 0).r;
    float e11 = texelFetch(u_elevTex, c11, 0).r;

    float w00 = (e00 > INVALID_THRESHOLD) ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float w10 = (e10 > INVALID_THRESHOLD) ? f.x * (1.0 - f.y) : 0.0;
    float w01 = (e01 > INVALID_THRESHOLD) ? (1.0 - f.x) * f.y : 0.0;
    float w11 = (e11 > INVALID_THRESHOLD) ? f.x * f.y : 0.0;

    float wSum = w00 + w10 + w01 + w11;
    if (wSum < 0.001) {
        elev = 0.0;
        return false;
    }
    elev = (e00 * w00 + e10 * w10 + e01 * w01 + e11 * w11) / wSum;
    return true;
}

void main() {
    // Pause (écran noir) ou référence noire calibration auto
    if (u_projMode == 2 || u_projMode == 4) {
        outColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    // Mode Réglage (écran blanc uni)
    if (u_projMode == 1) {
        outColor = vec4(1.0, 1.0, 1.0, 1.0);
        return;
    }
    // Modes Cibles lumineuses auto (5..8 -> TL, TR, BR, BL)
    if (u_projMode >= 5 && u_projMode <= 8) {
        vec2 target = vec2(0.20, 0.20);
        if (u_projMode == 6) target = vec2(0.80, 0.20);
        else if (u_projMode == 7) target = vec2(0.80, 0.80);
        else if (u_projMode == 8) target = vec2(0.20, 0.80);

        float aspect = u_viewportSize.x / max(1.0, u_viewportSize.y);
        vec2 d = (v_uv - target) * vec2(aspect, 1.0);
        float dist = length(d);
        float disk = smoothstep(0.055, 0.048, dist);
        outColor = vec4(vec3(disk), 1.0);
        return;
    }

    // Transformation projective exacte écran -> coordonnées normalisées du bac [0..1]
    vec3 proj = u_screenToSand * vec3(v_uv, 1.0);
    if (abs(proj.z) < 1e-5) {
        outColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    vec2 localUv = proj.xy / proj.z;
    if (localUv.x < 0.0 || localUv.x > 1.0 || localUv.y < 0.0 || localUv.y > 1.0) {
        outColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }

    if (u_flipX == 1) localUv.x = 1.0 - localUv.x;
    if (u_flipY == 1) localUv.y = 1.0 - localUv.y;

    // Mode Mire de cadrage
    if (u_projMode == 3) {
        vec2 grid = fract(localUv * vec2(12.0, 9.0));
        float line = (grid.x < 0.035 || grid.y < 0.035) ? 1.0 : 0.0;
        float border = (localUv.x < 0.008 || localUv.x > 0.992 || localUv.y < 0.010 || localUv.y > 0.990) ? 1.0 : 0.0;
        vec2 center = abs(localUv - 0.5);
        float cross = ((center.x < 0.003 && center.y < 0.06) || (center.y < 0.004 && center.x < 0.05)) ? 1.0 : 0.0;

        vec3 col = vec3(0.06, 0.10, 0.16);
        col = mix(col, vec3(0.22, 0.55, 0.85), line * 0.55);
        col = mix(col, vec3(1.0, 0.85, 0.2), cross);
        col = mix(col, vec3(0.1, 0.95, 0.55), border);
        outColor = vec4(col, 1.0);
        return;
    }

    vec2 kinectUv = u_roiNorm.xy + localUv * u_roiNorm.zw;
    vec2 sandUv = (kinectUv - u_sandRoiNorm.xy) / max(vec2(0.001), u_sandRoiNorm.zw);

    float elev;
    bool valid = sampleElevation(kinectUv, elev);
    if (!valid) {
        outColor = vec4(0.05, 0.06, 0.08, 1.0);
        return;
    }

    float normElev = clamp((elev - u_elevMin) / max(1.0, u_elevMax - u_elevMin), 0.0, 1.0);

    if (u_viewMode == 1) {
        outColor = vec4(vec3(normElev), 1.0);
        return;
    }

    vec3 color = texture(u_lutTex, vec2(normElev, 0.5)).rgb;

    float slopeMag = 0.0;
    if (u_hillshade == 1 || u_livingWorld == 1) {
        vec2 stepUv = vec2(2.0) / u_texSize;
        float eL, eR, eU, eD;
        bool vL = sampleElevation(kinectUv - vec2(stepUv.x, 0.0), eL);
        bool vR = sampleElevation(kinectUv + vec2(stepUv.x, 0.0), eR);
        bool vU = sampleElevation(kinectUv - vec2(0.0, stepUv.y), eU);
        bool vD = sampleElevation(kinectUv + vec2(0.0, stepUv.y), eD);
        if (vL && vR && vU && vD) {
            float dx = (eR - eL) * 0.12;
            float dy = (eD - eU) * 0.12;
            slopeMag = length(vec2(dx, dy));

            // Détails procéduraux réalistes en mode Monde Vivant (roche sur falaises, champs plats, écume côtière)
            if (u_livingWorld == 1) {
                if (elev > 14.0 && elev < 150.0) {
                    float cliff = smoothstep(0.65, 1.85, slopeMag);
                    vec3 rockCol = vec3(0.49, 0.47, 0.44);
                    color = mix(color, rockCol, cliff * 0.72);
                }
                // Variation organique douce des prairies dans les plaines plates (zéro damier carré)
                if (elev > 10.0 && elev < 48.0 && slopeMag < 0.6) {
                    vec2 pm = sandUv * vec2(10.0, 8.0);
                    vec2 im = floor(pm);
                    vec2 fm = fract(pm);
                    fm = fm * fm * (3.0 - 2.0 * fm);
                    float m00 = fract(sin(dot(im, vec2(127.1, 311.7))) * 43758.5453);
                    float m10 = fract(sin(dot(im + vec2(1.0, 0.0), vec2(127.1, 311.7))) * 43758.5453);
                    float m01 = fract(sin(dot(im + vec2(0.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
                    float m11 = fract(sin(dot(im + vec2(1.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
                    float mNoise = mix(mix(m00, m10, fm.x), mix(m01, m11, fm.x), fm.y);
                    float flatMask = (1.0 - smoothstep(0.2, 0.6, slopeMag))
                                   * smoothstep(10.0, 16.0, elev)
                                   * (1.0 - smoothstep(38.0, 48.0, elev));
                    vec3 meadowTint = mix(vec3(0.46, 0.65, 0.28), vec3(0.68, 0.72, 0.36), mNoise);
                    color = mix(color, meadowTint, flatMask * 0.24);
                }
                // Vagues et écume côtière animée autour du niveau 0
                if (elev < 1.5 && elev > -16.0) {
                    float wave = sin(elev * 1.4 - u_time * 3.0 + sin(sandUv.x * 24.0) * 1.2);
                    float shoreFoam = smoothstep(-5.0, 0.5, elev) * smoothstep(0.35, 0.92, wave);
                    color = mix(color, vec3(0.92, 0.98, 1.0), shoreFoam * 0.52);
                }
            }

            if (u_hillshade == 1) {
                vec3 normal = normalize(vec3(-dx, -dy, 1.0));
                vec3 lightDir = normalize(vec3(-0.45, -0.55, 0.70));
                float diffuse = clamp(dot(normal, lightDir), 0.0, 1.0);
                float factor = mix(0.75, 1.15, diffuse);
                float waterBlend = smoothstep(-15.0, 10.0, elev);
                color *= mix(1.0, factor, 0.35 + 0.65 * waterBlend);
            }
        }
    }

    if (u_drawContours == 1 && u_contourInterval >= 2.0) {
        vec2 px = vec2(1.0) / u_texSize;
        float e0 = elev;
        float e1, e2, e3;
        bool ok1 = sampleElevation(kinectUv + vec2(px.x, 0.0), e1);
        bool ok2 = sampleElevation(kinectUv + vec2(0.0, px.y), e2);
        bool ok3 = sampleElevation(kinectUv + vec2(px.x, px.y), e3);
        if (ok1 && ok2 && ok3) {
            float inv = 1.0 / u_contourInterval;
            float c0 = floor(e0 * inv);
            float c1 = floor(e1 * inv);
            float c2 = floor(e2 * inv);
            float c3 = floor(e3 * inv);

            int edges = 0;
            if (c0 != c1) edges++;
            if (c2 != c3) edges++;
            if (c0 != c2) edges++;
            if (c1 != c3) edges++;

            if (edges >= 2) {
                float majorInv = inv * 0.2;
                bool isMajor = (floor(e0 * majorInv) != floor(e1 * majorInv))
                            || (floor(e0 * majorInv) != floor(e2 * majorInv));
                float opacity = isMajor ? 0.85 : 0.48;
                if (u_livingWorld == 1) {
                    opacity *= 0.35; // courbes discrètes pour préserver l'aspect réel
                }
                color = mix(color, vec3(0.02, 0.02, 0.04), opacity);
            }
        }
    }

    // Addon Pluie & Rivières : rendu GPU naturel (zéro rayure, reflets organiques + écume sur rapides)
    if (u_hasWater == 1 && sandUv.x >= 0.0 && sandUv.x <= 1.0 && sandUv.y >= 0.0 && sandUv.y <= 1.0) {
        vec2 wf = texture(u_waterTex, sandUv).rg;
        float depth = wf.r;
        float vel = wf.g;
        if (depth > 0.025) {
            float alpha = smoothstep(0.025, 0.14, depth) * mix(0.62, 0.90, smoothstep(0.05, 0.85, depth));

            // Deux couches de bruit cellulaire lissé (organique, sans aucune rayure directionnelle)
            vec2 p1 = sandUv * vec2(28.0, 21.0) + vec2(u_time * 0.45, -u_time * 0.30);
            vec2 i1 = floor(p1);
            vec2 f1 = fract(p1);
            f1 = f1 * f1 * (3.0 - 2.0 * f1);
            float n00 = fract(sin(dot(i1, vec2(127.1, 311.7))) * 43758.5453);
            float n10 = fract(sin(dot(i1 + vec2(1.0, 0.0), vec2(127.1, 311.7))) * 43758.5453);
            float n01 = fract(sin(dot(i1 + vec2(0.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
            float n11 = fract(sin(dot(i1 + vec2(1.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
            float nOrg = mix(mix(n00, n10, f1.x), mix(n01, n11, f1.x), f1.y);

            vec3 shallowCol = vec3(0.20, 0.76, 0.92);
            vec3 deepCol = vec3(0.04, 0.30, 0.72);
            vec3 wCol = mix(shallowCol, deepCol, smoothstep(0.08, 0.82, depth));
            // Reflet de lumière doux sur la surface
            wCol += vec3(0.09, 0.12, 0.14) * (nOrg - 0.5) * 0.85;

            // Écume blanche organique uniquement sur les vrais rapides / cascades
            float foam = smoothstep(0.28, 0.85, vel) * smoothstep(0.38, 0.82, nOrg);
            wCol = mix(wCol, vec3(0.95, 0.99, 1.0), clamp(foam * 0.78, 0.0, 0.82));

            color = mix(color, wCol, alpha);
        }
    }

    if (u_showRoiBorder == 1) {
        float b = (localUv.x < 0.005 || localUv.x > 0.995 || localUv.y < 0.006 || localUv.y > 0.994) ? 1.0 : 0.0;
        color = mix(color, vec3(1.0, 0.9, 0.1), b);
    }

    outColor = vec4(color, 1.0);
}
`;

/**
 * Calcule la matrice homographique 3×3 (ordre colonne GLSL) envoyant les 4 coins écran
 * `[tl, tr, br, bl]` vers le carré unitaire `[(0,0), (1,0), (1,1), (0,1)]`.
 */
function computeQuadToUnitHomographyColMajor(tl, tr, br, bl) {
    const src = [tl, tr, br, bl];
    const dst = [
        [0, 0],
        [1, 0],
        [1, 1],
        [0, 1],
    ];
    // Système linéaire 8×8 : A * h = b
    const A = [];
    const b = [];
    for (let i = 0; i < 4; i++) {
        const [x, y] = src[i];
        const [u, v] = dst[i];
        A.push([x, y, 1, 0, 0, 0, -u * x, -u * y]);
        b.push(u);
        A.push([0, 0, 0, x, y, 1, -v * x, -v * y]);
        b.push(v);
    }
    // Élimination de Gauss avec pivot partiel
    for (let col = 0; col < 8; col++) {
        let piv = col;
        for (let r = col + 1; r < 8; r++) {
            if (Math.abs(A[r][col]) > Math.abs(A[piv][col])) piv = r;
        }
        if (Math.abs(A[piv][col]) < 1e-10) {
            return new Float32Array([1, 0, 0, 0, 1, 0, 0, 0, 1]);
        }
        [A[col], A[piv]] = [A[piv], A[col]];
        [b[col], b[piv]] = [b[piv], b[col]];
        const diag = A[col][col];
        for (let j = col; j < 8; j++) A[col][j] /= diag;
        b[col] /= diag;
        for (let r = 0; r < 8; r++) {
            if (r === col) continue;
            const f = A[r][col];
            for (let j = col; j < 8; j++) A[r][j] -= f * A[col][j];
            b[r] -= f * b[col];
        }
    }
    // Matrice ligne-majeure [h0 h1 h2; h3 h4 h5; h6 h7 1] -> colonne-majeure pour WebGL
    return new Float32Array([
        b[0], b[3], b[6],
        b[1], b[4], b[7],
        b[2], b[5], 1.0,
    ]);
}

const IDENTITY_MAT3 = new Float32Array([1, 0, 0, 0, 1, 0, 0, 0, 1]);

export class SandWebGLRenderer {
    constructor(canvas, { isProjector = false } = {}) {
        this.canvas = canvas;
        this.isProjector = isProjector;
        this.width = 640;
        this.height = 480;
        this.elevFloat = new Float32Array(this.width * this.height);
        this.elevFloat.fill(-3276.8);

        const gl = canvas.getContext("webgl2", {
            antialias: false,
            alpha: false,
            depth: false,
            preserveDrawingBuffer: false,
            powerPreference: "high-performance",
        });
        if (!gl) {
            throw new Error("WebGL2 n'est pas disponible dans ce navigateur.");
        }
        this.gl = gl;
        this._initProgram();
        this._initGeometry();
        this._initTextures();
    }

    _compile(type, src) {
        const gl = this.gl;
        const sh = gl.createShader(type);
        gl.shaderSource(sh, src);
        gl.compileShader(sh);
        if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
            throw new Error("Erreur compilation shader WebGL2 : " + gl.getShaderInfoLog(sh));
        }
        return sh;
    }

    _initProgram() {
        const gl = this.gl;
        const vs = this._compile(gl.VERTEX_SHADER, VERT_SRC);
        const fs = this._compile(gl.FRAGMENT_SHADER, FRAG_SRC);
        const prog = gl.createProgram();
        gl.attachShader(prog, vs);
        gl.attachShader(prog, fs);
        gl.linkProgram(prog);
        if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
            throw new Error("Erreur linkage shader WebGL2 : " + gl.getProgramInfoLog(prog));
        }
        this.program = prog;
        this.waterW = 120;
        this.waterH = 90;
        this.hasWater = false;
        this.u = {
            elevTex: gl.getUniformLocation(prog, "u_elevTex"),
            lutTex: gl.getUniformLocation(prog, "u_lutTex"),
            waterTex: gl.getUniformLocation(prog, "u_waterTex"),
            texSize: gl.getUniformLocation(prog, "u_texSize"),
            viewportSize: gl.getUniformLocation(prog, "u_viewportSize"),
            roiNorm: gl.getUniformLocation(prog, "u_roiNorm"),
            sandRoiNorm: gl.getUniformLocation(prog, "u_sandRoiNorm"),
            screenToSand: gl.getUniformLocation(prog, "u_screenToSand"),
            elevMin: gl.getUniformLocation(prog, "u_elevMin"),
            elevMax: gl.getUniformLocation(prog, "u_elevMax"),
            drawContours: gl.getUniformLocation(prog, "u_drawContours"),
            contourInterval: gl.getUniformLocation(prog, "u_contourInterval"),
            hillshade: gl.getUniformLocation(prog, "u_hillshade"),
            viewMode: gl.getUniformLocation(prog, "u_viewMode"),
            projMode: gl.getUniformLocation(prog, "u_projMode"),
            showRoiBorder: gl.getUniformLocation(prog, "u_showRoiBorder"),
            flipX: gl.getUniformLocation(prog, "u_flipX"),
            flipY: gl.getUniformLocation(prog, "u_flipY"),
            hasWater: gl.getUniformLocation(prog, "u_hasWater"),
            livingWorld: gl.getUniformLocation(prog, "u_livingWorld"),
            time: gl.getUniformLocation(prog, "u_time"),
        };
    }

    _initGeometry() {
        const gl = this.gl;
        this.vao = gl.createVertexArray();
        gl.bindVertexArray(this.vao);

        this.vbo = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, this.vbo);
        // Plein écran : [clipX, clipY, screenU, screenV] (origine haut-gauche)
        const fullQuad = new Float32Array([
            -1,  1, 0, 0,
             1,  1, 1, 0,
             1, -1, 1, 1,
            -1,  1, 0, 0,
             1, -1, 1, 1,
            -1, -1, 0, 1,
        ]);
        gl.bufferData(gl.ARRAY_BUFFER, fullQuad, gl.STATIC_DRAW);

        const posLoc = gl.getAttribLocation(this.program, "a_pos");
        const uvLoc = gl.getAttribLocation(this.program, "a_uv");
        gl.enableVertexAttribArray(posLoc);
        gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 16, 0);
        gl.enableVertexAttribArray(uvLoc);
        gl.vertexAttribPointer(uvLoc, 2, gl.FLOAT, false, 16, 8);
        gl.bindVertexArray(null);
    }

    _initTextures() {
        const gl = this.gl;

        this.elevTex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, this.elevTex);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        gl.texImage2D(
            gl.TEXTURE_2D,
            0,
            gl.R32F,
            this.width,
            this.height,
            0,
            gl.RED,
            gl.FLOAT,
            this.elevFloat
        );

        this.lutTex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, this.lutTex);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        const defaultLut = new Uint8Array(256 * 4);
        for (let i = 0; i < 256; i++) {
            defaultLut[i * 4] = i;
            defaultLut[i * 4 + 1] = i;
            defaultLut[i * 4 + 2] = i;
            defaultLut[i * 4 + 3] = 255;
        }
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 256, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, defaultLut);

        // Texture eau RG8 (120×90, R=profondeur, G=vitesse/écume, filtrage bilinéaire GPU)
        this.waterTex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, this.waterTex);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        gl.texImage2D(
            gl.TEXTURE_2D,
            0,
            gl.RG8,
            this.waterW,
            this.waterH,
            0,
            gl.RG,
            gl.UNSIGNED_BYTE,
            new Uint8Array(this.waterW * this.waterH * 2)
        );
    }

    updateWaterRG8(w, h, bytes) {
        if (!bytes || bytes.length < w * h * 2) return;
        const gl = this.gl;
        gl.bindTexture(gl.TEXTURE_2D, this.waterTex);
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        if (w !== this.waterW || h !== this.waterH) {
            this.waterW = w;
            this.waterH = h;
            gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG8, w, h, 0, gl.RG, gl.UNSIGNED_BYTE, bytes);
        } else {
            gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, gl.RG, gl.UNSIGNED_BYTE, bytes);
        }
        this.hasWater = true;
    }

    clearWater() {
        this.hasWater = false;
    }

    updateLut(rgbaArray) {
        if (!rgbaArray || rgbaArray.length !== 256 * 4) return;
        const gl = this.gl;
        gl.bindTexture(gl.TEXTURE_2D, this.lutTex);
        gl.texSubImage2D(
            gl.TEXTURE_2D,
            0,
            0,
            0,
            256,
            1,
            gl.RGBA,
            gl.UNSIGNED_BYTE,
            new Uint8Array(rgbaArray)
        );
    }

    updateElevationFromI16(width, height, i16View) {
        if (width * height !== this.elevFloat.length) {
            this.width = width;
            this.height = height;
            this.elevFloat = new Float32Array(width * height);
        }
        const out = this.elevFloat;
        for (let i = 0; i < out.length; i++) {
            const v = i16View[i];
            out[i] = v <= -32760 ? -3276.8 : v * 0.1;
        }
        const gl = this.gl;
        gl.bindTexture(gl.TEXTURE_2D, this.elevTex);
        gl.texSubImage2D(
            gl.TEXTURE_2D,
            0,
            0,
            0,
            this.width,
            this.height,
            gl.RED,
            gl.FLOAT,
            out
        );
    }

    getElevationAt(nx, ny) {
        const x = Math.max(0, Math.min(this.width - 1, Math.floor(nx * this.width)));
        const y = Math.max(0, Math.min(this.height - 1, Math.floor(ny * this.height)));
        const val = this.elevFloat[y * this.width + x];
        return val < -3000.0 ? null : val;
    }

    render(settings, { viewMode = 0, useFullFramePreview = false } = {}) {
        const gl = this.gl;
        const cw = this.canvas.clientWidth || this.canvas.width;
        const ch = this.canvas.clientHeight || this.canvas.height;
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const tw = Math.max(1, Math.round(cw * dpr));
        const th = Math.max(1, Math.round(ch * dpr));
        if (this.canvas.width !== tw || this.canvas.height !== th) {
            this.canvas.width = tw;
            this.canvas.height = th;
        }

        gl.viewport(0, 0, tw, th);
        gl.clearColor(0.0, 0.0, 0.0, 1.0);
        gl.clear(gl.COLOR_BUFFER_BIT);

        const homography = this.isProjector
            ? computeQuadToUnitHomographyColMajor(
                  [settings.quad_tl_x, settings.quad_tl_y],
                  [settings.quad_tr_x, settings.quad_tr_y],
                  [settings.quad_br_x, settings.quad_br_y],
                  [settings.quad_bl_x, settings.quad_bl_y]
              )
            : IDENTITY_MAT3;

        gl.useProgram(this.program);
        gl.bindVertexArray(this.vao);

        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, this.elevTex);
        gl.uniform1i(this.u.elevTex, 0);

        gl.activeTexture(gl.TEXTURE1);
        gl.bindTexture(gl.TEXTURE_2D, this.lutTex);
        gl.uniform1i(this.u.lutTex, 1);

        gl.activeTexture(gl.TEXTURE2);
        gl.bindTexture(gl.TEXTURE_2D, this.waterTex);
        gl.uniform1i(this.u.waterTex, 2);

        gl.uniform2f(this.u.texSize, this.width, this.height);
        gl.uniform2f(this.u.viewportSize, tw, th);
        gl.uniformMatrix3fv(this.u.screenToSand, false, homography);

        const rx = settings.roi_x / this.width;
        const ry = settings.roi_y / this.height;
        const rw = settings.roi_w / this.width;
        const rh = settings.roi_h / this.height;
        gl.uniform4f(this.u.sandRoiNorm, rx, ry, rw, rh);

        if (useFullFramePreview) {
            gl.uniform4f(this.u.roiNorm, 0.0, 0.0, 1.0, 1.0);
        } else {
            gl.uniform4f(this.u.roiNorm, rx, ry, rw, rh);
        }

        gl.uniform1f(this.u.elevMin, settings.elevation_min_mm);
        gl.uniform1f(this.u.elevMax, settings.elevation_max_mm);
        gl.uniform1i(this.u.drawContours, settings.draw_contours ? 1 : 0);
        gl.uniform1f(this.u.contourInterval, settings.contour_interval_mm);
        gl.uniform1i(this.u.hillshade, settings.hillshade ? 1 : 0);
        gl.uniform1i(this.u.viewMode, viewMode);

        let projModeInt = 0;
        if (this.isProjector) {
            const pm = settings.projector_mode;
            if (pm === "setup_white") projModeInt = 1;
            else if (pm === "pause_black") projModeInt = 2;
            else if (pm === "calibration_grid") projModeInt = 3;
            else if (pm === "calib_dark") projModeInt = 4;
            else if (pm === "calib_spot_0") projModeInt = 5;
            else if (pm === "calib_spot_1") projModeInt = 6;
            else if (pm === "calib_spot_2") projModeInt = 7;
            else if (pm === "calib_spot_3") projModeInt = 8;
        }
        gl.uniform1i(this.u.projMode, projModeInt);
        gl.uniform1i(
            this.u.showRoiBorder,
            this.isProjector && settings.show_roi_on_projector ? 1 : 0
        );
        gl.uniform1i(this.u.flipX, this.isProjector && settings.flip_x ? 1 : 0);
        gl.uniform1i(this.u.flipY, this.isProjector && settings.flip_y ? 1 : 0);
        gl.uniform1i(this.u.hasWater, this.hasWater ? 1 : 0);
        gl.uniform1i(this.u.livingWorld, settings.colormap_id === "living_world" ? 1 : 0);
        gl.uniform1f(this.u.time, (performance.now() * 0.001) % 3600.0);

        gl.drawArrays(gl.TRIANGLES, 0, 6);
        gl.bindVertexArray(null);
    }
}
