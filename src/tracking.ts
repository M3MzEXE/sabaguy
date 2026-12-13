// Full-body tracking for reactive overlays: face, hands and pose landmarks
// from MediaPipe Tasks running fully locally (WASM + models bundled in
// public/mediapipe).

import {
  FaceLandmarker,
  FilesetResolver,
  HandLandmarker,
  PoseLandmarker,
} from "@mediapipe/tasks-vision";

export interface Landmark {
  x: number;
  y: number;
  z: number;
  visibility?: number;
}

export interface TrackFrame {
  t: number;
  face: Landmark[] | null;
  faceBlendshapes: Record<string, number> | null;
  faceMatrix: number[] | null;
  hands: { handedness: string; landmarks: Landmark[] }[];
  pose: Landmark[] | null;
}

export interface TrackOptions {
  face: boolean;
  hands: boolean;
  pose: boolean;
}

const WASM_DIR = "/mediapipe/wasm";
const MODELS = {
  face: "/mediapipe/models/face_landmarker.task",
  hands: "/mediapipe/models/hand_landmarker.task",
  pose: "/mediapipe/models/pose_landmarker_lite.task",
};

export class Tracker {
  private face: FaceLandmarker | null = null;
  private hands: HandLandmarker | null = null;
  private pose: PoseLandmarker | null = null;
  private lastVideoTime = -1;

  async init(options: TrackOptions): Promise<void> {
    const fileset = await FilesetResolver.forVisionTasks(WASM_DIR);
    const base = (modelAssetPath: string) => ({
      modelAssetPath,
      delegate: "GPU" as const,
    });

    if (options.face && !this.face) {
      this.face = await FaceLandmarker.createFromOptions(fileset, {
        baseOptions: base(MODELS.face),
        runningMode: "VIDEO",
        numFaces: 1,
        outputFaceBlendshapes: true,
        outputFacialTransformationMatrixes: true,
      });
    }
    if (options.hands && !this.hands) {
      this.hands = await HandLandmarker.createFromOptions(fileset, {
        baseOptions: base(MODELS.hands),
        runningMode: "VIDEO",
        numHands: 2,
      });
    }
    if (options.pose && !this.pose) {
      this.pose = await PoseLandmarker.createFromOptions(fileset, {
        baseOptions: base(MODELS.pose),
        runningMode: "VIDEO",
        numPoses: 1,
      });
    }
  }

  detect(video: HTMLVideoElement, timestampMs: number): TrackFrame | null {
    if (video.readyState < 2) return null;
    // MediaPipe rejects repeated timestamps for the same frame.
    if (video.currentTime === this.lastVideoTime) return null;
    this.lastVideoTime = video.currentTime;

    const frame: TrackFrame = {
      t: timestampMs,
      face: null,
      faceBlendshapes: null,
      faceMatrix: null,
      hands: [],
      pose: null,
    };

    if (this.face) {
      const result = this.face.detectForVideo(video, timestampMs);
      if (result.faceLandmarks.length > 0) {
        frame.face = result.faceLandmarks[0] as Landmark[];
        const shapes = result.faceBlendshapes?.[0]?.categories;
        if (shapes) {
          frame.faceBlendshapes = {};
          for (const s of shapes) {
            frame.faceBlendshapes[s.categoryName] = s.score;
          }
        }
        frame.faceMatrix = result.facialTransformationMatrixes?.[0]?.data
          ? Array.from(result.facialTransformationMatrixes[0].data)
          : null;
      }
    }

    if (this.hands) {
      const result = this.hands.detectForVideo(video, timestampMs);
      result.landmarks.forEach((landmarks, i) => {
        frame.hands.push({
          handedness: result.handedness?.[i]?.[0]?.categoryName ?? "Unknown",
          landmarks: landmarks as Landmark[],
        });
      });
    }

    if (this.pose) {
      const result = this.pose.detectForVideo(video, timestampMs);
      if (result.landmarks.length > 0) {
        frame.pose = result.landmarks[0] as Landmark[];
      }
    }

    return frame;
  }

  close(): void {
    this.face?.close();
    this.hands?.close();
    this.pose?.close();
    this.face = this.hands = this.pose = null;
  }
}

/// Starter overlay programs the user (or the model) can edit in the call UI.
/// Each is a full HTML document receiving landmark frames via postMessage.
export const OVERLAY_TEMPLATES: { name: string; code: string }[] = [
  {
    name: "face mesh dots",
    code: `<!doctype html><html><body style="margin:0;overflow:hidden">
<canvas id="c" style="width:100vw;height:100vh"></canvas>
<script>
const c = document.getElementById("c"), x = c.getContext("2d");
function resize() { c.width = innerWidth; c.height = innerHeight; }
addEventListener("resize", resize); resize();
addEventListener("message", (e) => {
  const f = e.data; x.clearRect(0, 0, c.width, c.height);
  if (!f.face) return;
  x.fillStyle = "#a4583f";
  for (const p of f.face) { x.fillRect(p.x * c.width - 1, p.y * c.height - 1, 2, 2); }
});
</script></body></html>`,
  },
  {
    name: "follow mask",
    code: `<!doctype html><html><body style="margin:0;overflow:hidden">
<canvas id="c" style="width:100vw;height:100vh"></canvas>
<script>
const c = document.getElementById("c"), x = c.getContext("2d");
function resize() { c.width = innerWidth; c.height = innerHeight; }
addEventListener("resize", resize); resize();
addEventListener("message", (e) => {
  const f = e.data; x.clearRect(0, 0, c.width, c.height);
  if (!f.face) return;
  const forehead = f.face[10], chin = f.face[152];
  const cx = forehead.x * c.width, cy = forehead.y * c.height;
  const radius = Math.abs(chin.y - forehead.y) * c.height * 0.9;
  x.strokeStyle = "#6b7a5e"; x.lineWidth = 3;
  x.beginPath(); x.ellipse(cx, cy + radius * 0.35, radius * 0.62, radius * 0.8, 0, 0, Math.PI * 2); x.stroke();
});
</script></body></html>`,
  },
  {
    name: "hand sparkle",
    code: `<!doctype html><html><body style="margin:0;overflow:hidden">
<canvas id="c" style="width:100vw;height:100vh"></canvas>
<script>
const c = document.getElementById("c"), x = c.getContext("2d");
function resize() { c.width = innerWidth; c.height = innerHeight; }
addEventListener("resize", resize); resize();
addEventListener("message", (e) => {
  const f = e.data; x.clearRect(0, 0, c.width, c.height);
  for (const hand of f.hands || []) {
    for (const p of hand.landmarks) {
      x.fillStyle = "#c07a5f";
      x.beginPath(); x.arc(p.x * c.width, p.y * c.height, 5, 0, Math.PI * 2); x.fill();
    }
  }
});
</script></body></html>`,
  },
  {
    name: "prop in hand",
    code: `<!doctype html><html><body style="margin:0;overflow:hidden">
<canvas id="c" style="width:100vw;height:100vh"></canvas>
<script>
const c = document.getElementById("c"), x = c.getContext("2d");
function resize() { c.width = innerWidth; c.height = innerHeight; }
addEventListener("resize", resize); resize();
addEventListener("message", (e) => {
  const f = e.data; x.clearRect(0, 0, c.width, c.height);
  const hand = (f.hands || [])[0]; if (!hand) return;
  const lm = hand.landmarks;
  const palm = lm[0], middle = lm[9];
  const cx = ((palm.x + lm[5].x + lm[17].x) / 3) * c.width;
  const cy = ((palm.y + lm[5].y + lm[17].y) / 3) * c.height;
  const angle = Math.atan2(middle.y - palm.y, middle.x - palm.x) + Math.PI / 2;
  x.save(); x.translate(cx, cy); x.rotate(angle);
  x.fillStyle = "#6b7a5e"; x.fillRect(-9, -46, 18, 40);
  x.fillRect(-3, -58, 6, 12);
  x.fillStyle = "#a4583f"; x.fillRect(-3, -62, 6, 5);
  x.restore();
});
</script></body></html>`,
  },
];
