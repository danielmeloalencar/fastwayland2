use webkit6::gdk::cairo::RectangleInt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[cfg(test)]
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn to_cairo(self) -> RectangleInt {
        RectangleInt::new(self.x, self.y, self.width, self.height)
    }
}

pub const FRAMES: [Rect; 3] = [
    Rect::new(120, 140, 360, 260),
    Rect::new(320, 240, 360, 260),
    Rect::new(520, 340, 360, 260),
];
pub const OVERLAY: Rect = Rect::new(960, 80, 260, 140);

pub fn input_regions() -> Vec<RectangleInt> {
    FRAMES
        .iter()
        .map(|frame| Rect::new(frame.x, frame.y, frame.width, 12).to_cairo())
        .chain(std::iter::once(OVERLAY.to_cairo()))
        .collect()
}

pub const HTML: &str = r#"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
  * { box-sizing: border-box; }
  html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; background: transparent; }
  body { color: white; font: 16px system-ui, sans-serif; }
  .frame { position: fixed; width: 360px; height: 260px; border: 12px solid; background: transparent; }
  #frame-a { left: 120px; top: 140px; border-color: rgb(240,180,40); }
  #frame-b { left: 320px; top: 240px; border-color: rgb(240,240,240); }
  #frame-c { left: 520px; top: 340px; border-color: rgb(190,100,240); }
  #overlay {
    position: fixed; left: 960px; top: 80px; width: 260px; height: 140px;
    display: grid; place-items: center; border: 2px solid rgba(255,255,255,.7);
    border-radius: 18px; background: rgba(90,30,140,.88); text-align: center;
  }
</style>
</head>
<body>
  <div id="frame-a" class="frame"></div>
  <div id="frame-b" class="frame"></div>
  <div id="frame-c" class="frame"></div>
  <div id="overlay">OVERLAY<br>ponteiro no host</div>
<script>
  const frames = [
    { id: 'frame-a', x: 120, y: 140, width: 360, height: 260 },
    { id: 'frame-b', x: 320, y: 240, width: 360, height: 260 },
    { id: 'frame-c', x: 520, y: 340, width: 360, height: 260 },
  ];
  function subtract(rect, cutter) {
    const left = Math.max(rect.x, cutter.x);
    const top = Math.max(rect.y, cutter.y);
    const right = Math.min(rect.x + rect.width, cutter.x + cutter.width);
    const bottom = Math.min(rect.y + rect.height, cutter.y + cutter.height);
    if (left >= right || top >= bottom) return [rect];
    const output = [];
    if (rect.y < top) output.push({ ...rect, height: top - rect.y });
    if (bottom < rect.y + rect.height) output.push({ ...rect, y: bottom, height: rect.y + rect.height - bottom });
    const middleHeight = bottom - top;
    if (rect.x < left) output.push({ ...rect, y: top, width: left - rect.x, height: middleHeight });
    if (right < rect.x + rect.width) output.push({ ...rect, x: right, y: top, width: rect.x + rect.width - right, height: middleHeight });
    return output;
  }
  function visibleRegions(index) {
    let regions = [frames[index]];
    for (let above = index + 1; above < frames.length; above++) {
      regions = regions.flatMap(region => subtract(region, frames[above]));
    }
    return regions;
  }
  frames.forEach((frame, index) => {
    const path = visibleRegions(index).map(rect => {
      const x = rect.x - frame.x;
      const y = rect.y - frame.y;
      return `M ${x} ${y} h ${rect.width} v ${rect.height} h ${-rect.width} Z`;
    }).join(' ');
    document.getElementById(frame.id).style.clipPath = `path(evenodd, "${path}")`;
  });
</script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::{Rect, FRAMES, OVERLAY};

    #[test]
    fn input_regions_cover_chrome_and_overlay_but_not_holes() {
        let regions: Vec<Rect> = FRAMES
            .iter()
            .map(|frame| Rect::new(frame.x, frame.y, frame.width, 12))
            .chain(std::iter::once(OVERLAY))
            .collect();
        assert!(regions.iter().any(|rect| rect.contains(150, 145)));
        assert!(regions.iter().any(|rect| rect.contains(1000, 100)));
        for (x, y) in [(150, 170), (400, 300), (600, 400)] {
            assert!(!regions.iter().any(|rect| rect.contains(x, y)));
        }
    }
}
