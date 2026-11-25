/**
 * Cache local de miniatures optimisées (480px) en mémoire et CacheStorage/Canvas.
 * Permet un défilement fluide sur les grandes galeries tout en gardant les captures
 * originales intactes pour la visionneuse plein écran.
 */

const MEM_CACHE = new Map<string, string>();
const IN_FLIGHT = new Map<string, Promise<string>>();
const MAX_MEM_ENTRIES = 400;

let activeWorkers = 0;
const QUEUE: Array<() => void> = [];

function runNext() {
  if (activeWorkers >= 2 || QUEUE.length === 0) return;
  const task = QUEUE.shift();
  if (!task) return;
  activeWorkers++;
  task();
}

function enqueue<T>(fn: () => Promise<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    QUEUE.push(() => {
      fn()
        .then(resolve, reject)
        .finally(() => {
          activeWorkers--;
          runNext();
        });
    });
    runNext();
  });
}

async function generateThumbnailDataUrl(srcUrl: string): Promise<string> {
  const resp = await fetch(srcUrl);
  if (!resp.ok) throw new Error("fetch failed");
  const blob = await resp.blob();
  const bitmap = await createImageBitmap(blob);
  const maxWidth = 480;
  const scale = bitmap.width > maxWidth ? maxWidth / bitmap.width : 1;
  const w = Math.max(1, Math.round(bitmap.width * scale));
  const h = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    bitmap.close();
    return srcUrl;
  }
  ctx.drawImage(bitmap, 0, 0, w, h);
  bitmap.close();
  return canvas.toDataURL("image/webp", 0.82);
}

export function getCachedThumbnail(cacheKey: string, originalUrl: string): Promise<string> {
  const hit = MEM_CACHE.get(cacheKey);
  if (hit) return Promise.resolve(hit);

  const pending = IN_FLIGHT.get(cacheKey);
  if (pending) return pending;

  const job = enqueue(async () => {
    try {
      const thumbUrl = await generateThumbnailDataUrl(originalUrl);
      if (MEM_CACHE.size >= MAX_MEM_ENTRIES) {
        const oldest = MEM_CACHE.keys().next().value;
        if (oldest) MEM_CACHE.delete(oldest);
      }
      MEM_CACHE.set(cacheKey, thumbUrl);
      return thumbUrl;
    } catch {
      return originalUrl;
    } finally {
      IN_FLIGHT.delete(cacheKey);
    }
  });

  IN_FLIGHT.set(cacheKey, job);
  return job;
}
