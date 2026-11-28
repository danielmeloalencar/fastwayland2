import type { Rect } from "./geometry.js";

export interface GeometryRequest {
  serial: number;
  windowId: string;
  rect: Rect;
}

interface PendingGeometry extends GeometryRequest {
  acknowledged: boolean;
}

/** Compositor-side queue: acknowledged geometry becomes visible only on a shell commit. */
export class GeometryTransactionQueue {
  private readonly pending = new Map<number, PendingGeometry>();
  private nextSerial = 0;

  get size(): number {
    return this.pending.size;
  }

  request(windowId: string, rect: Readonly<Rect>, serial?: number): GeometryRequest {
    const transactionSerial = serial ?? ++this.nextSerial;
    if (!Number.isSafeInteger(transactionSerial) || transactionSerial <= 0) {
      throw new RangeError("geometry serial must be a positive safe integer");
    }
    if (this.pending.has(transactionSerial)) {
      throw new Error(`duplicate geometry serial: ${transactionSerial}`);
    }
    if (!windowId || !Number.isFinite(rect.x) || !Number.isFinite(rect.y) ||
        !Number.isFinite(rect.width) || !Number.isFinite(rect.height) ||
        rect.width <= 0 || rect.height <= 0) {
      throw new RangeError("geometry requires a window id and a finite positive rectangle");
    }
    this.nextSerial = Math.max(this.nextSerial, transactionSerial);
    const request: PendingGeometry = {
      serial: transactionSerial,
      windowId,
      rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
      acknowledged: false,
    };
    this.pending.set(transactionSerial, request);
    return { serial: request.serial, windowId: request.windowId, rect: { ...request.rect } };
  }

  acknowledge(serial: number): boolean {
    const request = this.pending.get(serial);
    if (!request) return false;
    request.acknowledged = true;
    return true;
  }

  commitShell(): GeometryRequest[] {
    const committed: GeometryRequest[] = [];
    const pending = [...this.pending.entries()].sort(([a], [b]) => a - b);
    for (const [serial, request] of pending) {
      if (!request.acknowledged) continue;
      committed.push({
        serial,
        windowId: request.windowId,
        rect: { ...request.rect },
      });
      this.pending.delete(serial);
    }
    return committed;
  }
}
