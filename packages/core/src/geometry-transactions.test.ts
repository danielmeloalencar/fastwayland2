import { describe, expect, it } from "vitest";
import { GeometryTransactionQueue } from "./index.js";

const rect = (x: number) => ({ x, y: 140, width: 360, height: 260 });

describe("GeometryTransactionQueue", () => {
  it("does not commit geometry before its explicit acknowledgement", () => {
    const queue = new GeometryTransactionQueue();
    queue.request("a", rect(120), 1);
    expect(queue.commitShell()).toEqual([]);
    expect(queue.acknowledge(1)).toBe(true);
    expect(queue.commitShell()).toEqual([{ serial: 1, windowId: "a", rect: rect(120) }]);
    expect(queue.size).toBe(0);
  });

  it("ignores stale acknowledgements and rejects duplicate serials", () => {
    const queue = new GeometryTransactionQueue();
    queue.request("a", rect(120));
    expect(queue.acknowledge(999)).toBe(false);
    expect(() => queue.request("a", rect(122), 1)).toThrow("duplicate");
  });

  it("commits only the acknowledged prefix subset in serial order", () => {
    const queue = new GeometryTransactionQueue();
    queue.request("a", rect(124), 2);
    queue.request("a", rect(120), 1);
    queue.request("b", rect(320), 3);
    queue.acknowledge(3);
    queue.acknowledge(1);
    expect(queue.commitShell().map((request) => request.serial)).toEqual([1, 3]);
    expect(queue.commitShell()).toEqual([]);
    queue.acknowledge(2);
    expect(queue.commitShell().map((request) => request.serial)).toEqual([2]);
  });

  it("keeps 120 continuous drag updates transactional", () => {
    const queue = new GeometryTransactionQueue();
    for (let serial = 1; serial <= 120; serial++) {
      queue.request("a", rect(118 + serial * 2), serial);
      expect(queue.commitShell()).toEqual([]);
      queue.acknowledge(serial);
      expect(queue.commitShell()).toEqual([
        { serial, windowId: "a", rect: rect(118 + serial * 2) },
      ]);
    }
    expect(queue.size).toBe(0);
  });
});
