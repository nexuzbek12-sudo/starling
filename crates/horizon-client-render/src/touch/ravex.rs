//! Ravex button layout. When RAVEX_CONTROLS names a readable file, these
//! buttons replace every built-in touch control.
use super::*;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct Key {
    l: String,
    #[serde(default)]
    k: Vec<String>,
    /// Joystick keys: up, left, down, right, sprint.
    #[serde(default)]
    joy: Vec<String>,
    x: f32,
    y: f32,
    /// Width and height as fractions of the surface height.
    w: f32,
    h: f32,
    a: f32,
    #[serde(default)]
    tg: bool,
}

#[derive(Deserialize)]
struct File {
    buttons: Vec<Key>,
}

#[derive(Default)]
pub(super) struct Ravex {
    keys: Vec<Key>,
    fingers: BTreeMap<u64, (usize, Vec<String>)>,
    toggled: BTreeSet<usize>,
    held: BTreeSet<String>,
    /// Keys held by the Java buttons drawn over the game.
    external: BTreeSet<String>,
}

impl Ravex {
    pub(super) fn load() -> Self {
        let keys = std::env::var_os("RAVEX_CONTROLS")
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<File>(&data).ok())
            .map(|file| file.buttons)
            .unwrap_or_default();
        Self {
            keys,
            ..Self::default()
        }
    }
    pub(super) fn active(&self) -> bool {
        !self.keys.is_empty()
    }
    pub(super) fn held(&self) -> impl Iterator<Item = &str> {
        self.held.iter().chain(&self.external).map(String::as_str)
    }
    fn center(key: &Key, aspect: f32) -> [f32; 2] {
        let half = [(key.w / aspect / 2.0).min(0.5), (key.h / 2.0).min(0.5)];
        [
            key.x.clamp(half[0], 1.0 - half[0]),
            key.y.clamp(half[1], 1.0 - half[1]),
        ]
    }
    /// Java owns the buttons: native code never hit-tests them.
    pub(super) fn at(&self, _point: [f32; 2], _aspect: f32) -> Option<usize> {
        None
    }
    fn tokens(key: &Key, point: [f32; 2], aspect: f32) -> Vec<String> {
        if key.joy.len() < 5 {
            return key.k.clone();
        }
        let c = Self::center(key, aspect);
        let dx = (point[0] - c[0]) * aspect / (key.w / 2.0);
        let dy = (point[1] - c[1]) / (key.h / 2.0);
        [
            dy < -0.3,
            dx < -0.3,
            dy > 0.3,
            dx > 0.3,
            dy < -1.1,
        ]
        .iter()
        .zip(&key.joy)
        .filter(|(on, token)| **on && !token.is_empty())
        .map(|(_, token)| token.clone())
        .collect()
    }
    /// Turns the set of wanted keys into press and release edges.
    fn sync(&mut self, events: &mut Vec<(String, bool)>) {
        let wanted: BTreeSet<String> = self
            .fingers
            .values()
            .flat_map(|(_, tokens)| tokens.iter().cloned())
            .chain(
                self.toggled
                    .iter()
                    .flat_map(|&i| self.keys[i].k.iter().cloned()),
            )
            .collect();
        events.extend(self.held.difference(&wanted).map(|t| (t.clone(), false)));
        events.extend(wanted.difference(&self.held).map(|t| (t.clone(), true)));
        self.held = wanted;
    }
    pub(super) fn clear(&mut self, events: &mut Vec<(String, bool)>) {
        self.fingers.clear();
        self.toggled.clear();
        events.extend(std::mem::take(&mut self.external).into_iter().map(|t| (t, false)));
        self.sync(events);
    }
}

impl TouchControls {
    pub fn external_key(&mut self, token: String, down: bool) {
        let changed = if down {
            self.ravex.external.insert(token.clone())
        } else {
            self.ravex.external.remove(&token)
        };
        if changed {
            self.custom_events.push((token, down));
        }
    }
    /// True when the finger belongs to a Ravex button.
    pub(super) fn ravex_update(
        &mut self,
        id: u64,
        point: [f32; 2],
        started: bool,
        ended: bool,
    ) -> bool {
        let aspect = self.aspect();
        let index = if let Some(&(index, _)) = self.ravex.fingers.get(&id) {
            index
        } else if let Some(index) = started.then(|| self.ravex.at(point, aspect)).flatten() {
            self.clicked = true;
            self.fingers.insert(id, (Role::Ignore, point));
            if self.ravex.keys[index].tg && !self.ravex.toggled.remove(&index) {
                self.ravex.toggled.insert(index);
            }
            index
        } else {
            return false;
        };
        if ended {
            self.ravex.fingers.remove(&id);
            self.fingers.remove(&id);
        } else {
            let key = &self.ravex.keys[index];
            let tokens = if key.tg {
                Vec::new()
            } else {
                Ravex::tokens(key, point, aspect)
            };
            self.ravex.fingers.insert(id, (index, tokens));
        }
        self.ravex.sync(&mut self.custom_events);
        true
    }
    pub(super) fn draw_ravex(&self, b: &mut HudBatch, a: &HudAtlas) {
        let aspect = self.aspect();
        for (i, key) in self.ravex.keys.iter().enumerate() {
            let c = Ravex::center(key, aspect);
            let (w, h) = (key.w * b.height, key.h * b.height);
            let (x, y) = (c[0] * b.width - w / 2.0, c[1] * b.height - h / 2.0);
            let pressed = self.ravex.toggled.contains(&i)
                || self.ravex.fingers.values().any(|(j, _)| *j == i);
            let alpha = (key.a.clamp(0.0, 1.0) * 255.0) as u8;
            let shade = if pressed { 110 } else { 20 };
            b.fill(a, x, y, w, h, rgba(shade, shade, shade, alpha / 2));
            for (fx, fy, fw, fh) in [
                (x, y, w, 1.0),
                (x, y + h - 1.0, w, 1.0),
                (x, y, 1.0, h),
                (x + w - 1.0, y, 1.0, h),
            ] {
                b.fill(a, fx, fy, fw, fh, rgba(255, 255, 255, alpha));
            }
            let width = HudBatch::text_width(a, &key.l);
            b.text(
                a,
                &key.l,
                x + (w - width) / 2.0,
                y + h / 2.0 - 4.0,
                rgba(255, 255, 255, alpha),
                true,
            );
        }
    }
}
