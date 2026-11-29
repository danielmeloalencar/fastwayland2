// fw-mock: mesmo contrato do SDK com estado simulado, sem Wayland/WebKit.

export {
  applySnapshot,
  mockState,
  mockWindow,
  onCommand,
  receiveEvent,
  resetMockState,
  setMockState,
} from "fast-wayland";
export * from "fast-wayland";
