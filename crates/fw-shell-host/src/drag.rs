use crate::scene::Rect;

pub const INITIAL_RECT: Rect = Rect::new(120, 140, 360, 260);

pub const HTML: &str = r#"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
  * { box-sizing: border-box; }
  html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; background: transparent; }
  #frame {
    position: fixed; left: 120px; top: 140px; width: 360px; height: 260px;
    border: 12px solid rgb(240,180,40); background: transparent;
  }
</style>
</head>
<body>
  <div id="frame"></div>
<script>
  const frame = document.getElementById('frame');
  const total = 120;
  let serial = 0;
  let waitingForCommit = false;
  function post(message) {
    window.webkit.messageHandlers.fwIpc.postMessage(message);
  }
  function requestGeometry() {
    if (serial >= total) {
      document.title = 'fw-drag-complete requests=120';
      return;
    }
    if (waitingForCommit) return;
    waitingForCommit = true;
    serial++;
    const current = serial;
    const rect = { x: 118 + current * 2, y: 139 + current, width: 360, height: 260 };
    post({ type: 'setGeometry', serial: current, window: 'dev.fast_wayland.TestA', rect });
    frame.style.left = `${rect.x}px`;
    frame.style.top = `${rect.y}px`;
    frame.getBoundingClientRect();
    requestAnimationFrame(() => {
      post({ type: 'ack', serial: current });
      if (current === total) {
        // Garante commits posteriores ao último ack sem alterar a geometria.
        requestAnimationFrame(() => {
          frame.style.opacity = '0.999999';
          requestAnimationFrame(() => {
            frame.style.opacity = '1';
            document.title = 'fw-drag-complete requests=120';
          });
        });
        return;
      }
      // O próximo DOM só muda depois de dois rAFs: o commit com ack já foi apresentado.
      requestAnimationFrame(() => {
        waitingForCommit = false;
        requestGeometry();
      });
    });
  }
  requestAnimationFrame(requestGeometry);
</script>
</body>
</html>"#;
