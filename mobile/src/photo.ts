// TECH 87.3: a photo is drawn again on the phone before it is sent: smaller, and without what the camera wrote into the
// file (place, time, device). Width counts, height doesn't, so a tall screenshot stays readable.
export type Pic = { bytes: Uint8Array; thumb: string };
export const MAX = 4; // per message; the daemon refuses more
const WIDE = 2048;
const BYTES = 2 << 20; // the daemon's limit
const PART = 20 * 1024; // fits one request with its base64

/// how much to scale: also under the WebView's canvas limits (16384 a side, and memory)
export const fit = (w: number, h: number) => Math.min(1, WIDE / w, 16000 / h, Math.sqrt(16e6 / (w * h)));

export function parts(b: Uint8Array): string[] {
  const out: string[] = [];
  for (let i = 0; i < b.length; i += PART) out.push(btoa(String.fromCharCode(...b.subarray(i, i + PART))));
  return out;
}

function draw(img: ImageBitmap, k: number) {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(img.width * k));
  c.height = Math.max(1, Math.round(img.height * k));
  const g = c.getContext("2d")!;
  g.fillStyle = "#fff"; // JPEG has no see-through
  g.fillRect(0, 0, c.width, c.height);
  g.drawImage(img, 0, 0, c.width, c.height);
  return c;
}

export async function shrink(f: Blob): Promise<Pic> {
  const img = await createImageBitmap(f).catch(() => Promise.reject(new Error("photo_read")));
  const thumb = draw(img, Math.min(1, 320 / Math.min(img.width, img.height), 1600 / Math.max(img.width, img.height))).toDataURL("image/jpeg", 0.7);
  // quality first, then size
  for (let k = fit(img.width, img.height), i = 0; i < 12; i++, k *= 0.8) {
    const c = draw(img, k);
    for (const q of i ? [0.7] : [0.85, 0.75, 0.65]) {
      const b = await new Promise<Blob | null>((ok) => c.toBlob(ok, "image/jpeg", q));
      if (!b) break; // too large for this WebView: smaller
      if (b.size <= BYTES) return img.close(), { bytes: new Uint8Array(await b.arrayBuffer()), thumb };
    }
  }
  throw new Error("photo_read");
}

let n = Date.now();
/// Every part waits for the machine's answer, so a lost connection stops here and the photo stays with the caller
export async function upload(call: (m: string, p: object) => Promise<unknown>, p: Pic): Promise<number> {
  const id = ++n;
  const all = parts(p.bytes);
  for (const [i, data] of all.entries()) await call("photo", { id, part: i, last: i === all.length - 1, data });
  return id;
}
