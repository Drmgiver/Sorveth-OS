//! QEMU-only native Space experiment. The bounded scene model is independent
//! of input and rendering; it is not a window-server or a user-space ABI.

const DESK: u32 = 0x101827;
const RAIL: u32 = 0x1d2a3c;
const FOCUSED: u32 = 0x49dfc2;
const UNFOCUSED: u32 = 0x46617e;
const INK: u32 = 0x121e2f;
const TEXT: u32 = 0xeaf3fc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    FocusNext,
    SwitchSpace,
}

trait Surface {
    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32);
    fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, color: u32);
}

#[derive(Default)]
struct Scene {
    active: usize,
    focus: [usize; 2],
}

impl Scene {
    fn apply(&mut self, action: Action) {
        match action {
            Action::FocusNext => self.focus[self.active] ^= 1,
            Action::SwitchSpace => self.active ^= 1,
        }
    }

    fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let rail = width / 4;
        let top = height / 8;
        surface.rect(0, 0, width, height, DESK);
        surface.rect(0, 0, rail, height, RAIL);
        surface.text(16, 24, "SORVETH", 3, TEXT);
        surface.text(16, 52, "SPACE", 2, FOCUSED);
        for (index, title) in ["STUDIO", "RESEARCH"].iter().enumerate() {
            let row = 88 + index as u32 * 40;
            let active = index == self.active;
            surface.rect(
                10,
                row,
                rail.saturating_sub(20),
                32,
                if active { FOCUSED } else { DESK },
            );
            surface.text(18, row + 10, title, 2, if active { INK } else { TEXT });
        }
        surface.text(16, height.saturating_sub(46), "TAB FOCUS", 1, TEXT);
        surface.text(16, height.saturating_sub(30), "SPACE SWITCH", 1, TEXT);

        let focused = self.focus[self.active];
        for id in [focused ^ 1, focused] {
            let x = rail + 20 + id as u32 * (width / 8);
            let y = top + 24 + id as u32 * (height / 8);
            surface.rect(x + 5, y + 7, width / 2, height / 2, 0x080d16);
            surface.rect(x, y, width / 2, height / 2, UNFOCUSED);
            surface.rect(x + 1, y + 25, width / 2 - 2, height / 2 - 26, INK);
            surface.rect(
                x + 1,
                y + 1,
                width / 2 - 2,
                24,
                if id == focused { FOCUSED } else { UNFOCUSED },
            );
            let title = [["NOTES", "RESOURCES"], ["READING", "REFERENCES"]][self.active][id];
            surface.text(
                x + 10,
                y + 8,
                title,
                2,
                if id == focused { INK } else { TEXT },
            );
            surface.rect(x + 12, y + 48, width / 6, 3, FOCUSED);
        }
    }
}

#[derive(Default)]
struct Keyboard {
    extended: bool,
    released: bool,
    translated: bool,
}

impl Keyboard {
    fn feed(&mut self, byte: u8) -> Option<Action> {
        match byte {
            0xe0 | 0xe1 => {
                self.extended = true;
                return None;
            }
            0xf0 => {
                self.released = true;
                return None;
            }
            _ => {}
        }
        let skip = self.extended || self.released;
        self.extended = false;
        self.released = false;
        if skip {
            return None;
        }
        match (self.translated, byte) {
            (true, 0x0f) | (false, 0x0d) => Some(Action::FocusNext),
            (true, 0x39) | (false, 0x29) => Some(Action::SwitchSpace),
            _ => None,
        }
    }
}

#[cfg(all(target_arch = "x86_64", feature = "qemu-space"))]
pub(crate) fn run(fb: &sorveth_abi::FramebufferInfo) -> ! {
    use core::arch::asm;

    fn read(port: u16) -> u8 {
        let value: u8;
        unsafe {
            asm!("in al, dx", in("dx") port, out("al") value,
            options(nomem, nostack, preserves_flags))
        }
        value
    }

    if !fb.is_usable()
        || fb.address & 3 != 0
        || fb.width < 480
        || fb.height < 320
        || fb.width > 4096
        || fb.height > 2160
    {
        crate::serial::write_line("FATAL: Space framebuffer is unavailable");
        crate::halt_forever();
    }
    impl Surface for crate::screen::Canvas<'_> {
        fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) {
            crate::screen::Canvas::rect(self, x, y, w, h, color);
        }
        fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, color: u32) {
            crate::screen::Canvas::text(self, x, y, text, scale, color);
        }
    }
    let mut surface = crate::screen::Canvas::new(fb);
    let mut scene = Scene::default();
    // Drop stale firmware key bytes before announcing readiness. This narrow
    // test backend assumes the QEMU q35 controller is already configured.
    for _ in 0..32 {
        if read(0x64) & 1 == 0 {
            break;
        }
        let _ = read(0x60);
    }
    let Some(config) = (|| {
        for _ in 0..100_000 {
            if read(0x64) & 2 == 0 {
                // Read controller configuration without changing translation.
                unsafe {
                    asm!("out dx, al", in("dx") 0x64u16, in("al") 0x20u8,
                        options(nomem, nostack, preserves_flags));
                }
                for _ in 0..100_000 {
                    if read(0x64) & 1 != 0 {
                        return Some(read(0x60));
                    }
                }
                break;
            }
        }
        None
    })() else {
        crate::serial::write_line("FATAL: Space keyboard controller did not respond");
        crate::halt_forever();
    };
    let mut keyboard = Keyboard {
        translated: config & 0x40 != 0,
        ..Keyboard::default()
    };
    scene.draw(fb.width, fb.height, &mut surface);
    crate::serial::write_line("SORVETH SPACE PROBE: ready");
    loop {
        let status = read(0x64);
        if status & 1 == 0 {
            core::hint::spin_loop();
            continue;
        }
        let byte = read(0x60);
        if status & 0xe0 != 0 {
            continue;
        }
        if let Some(action) = keyboard.feed(byte) {
            scene.apply(action);
            scene.draw(fb.width, fb.height, &mut surface);
            crate::serial::write_line(match (scene.active, scene.focus[scene.active]) {
                (0, 0) => "SORVETH SPACE PROBE: studio notes",
                (0, _) => "SORVETH SPACE PROBE: studio resources",
                (1, 0) => "SORVETH SPACE PROBE: research reading",
                _ => "SORVETH SPACE PROBE: research references",
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[derive(Default)]
    struct Recorder {
        labels: Vec<&'static str>,
        last_header: Option<u32>,
    }

    impl Surface for Recorder {
        fn rect(&mut self, _: u32, _: u32, _: u32, h: u32, color: u32) {
            if h == 24 {
                self.last_header = Some(color);
            }
        }
        fn text(&mut self, _: u32, _: u32, label: &str, _: u32, _: u32) {
            if let Some(title) = ["NOTES", "RESOURCES", "READING", "REFERENCES"]
                .into_iter()
                .find(|x| *x == label)
            {
                self.labels.push(title);
            }
        }
    }

    #[test]
    fn focus_is_per_space_and_front_window_paints_last() {
        let mut scene = Scene::default();
        scene.apply(Action::FocusNext);
        let mut first = Recorder::default();
        scene.draw(800, 600, &mut first);
        assert_eq!(first.labels, ["NOTES", "RESOURCES"]);
        assert_eq!(first.last_header, Some(FOCUSED));
        scene.apply(Action::SwitchSpace);
        let mut second = Recorder::default();
        scene.draw(800, 600, &mut second);
        assert_eq!(second.labels, ["REFERENCES", "READING"]);
        scene.apply(Action::SwitchSpace);
        assert_eq!((scene.active, scene.focus), (0, [1, 0]));
    }

    #[test]
    fn keyboard_actions_ignore_release_and_extended_sequences() {
        let mut keyboard = Keyboard {
            translated: true,
            ..Keyboard::default()
        };
        assert_eq!(keyboard.feed(0x0f), Some(Action::FocusNext));
        assert_eq!(keyboard.feed(0x8f), None);
        assert_eq!(keyboard.feed(0x29), None);
        let mut keyboard = Keyboard::default();
        assert_eq!(keyboard.feed(0x0d), Some(Action::FocusNext));
        assert_eq!(keyboard.feed(0xf0), None);
        assert_eq!(keyboard.feed(0x29), None);
        assert_eq!(keyboard.feed(0xe0), None);
        assert_eq!(keyboard.feed(0x39), None);
        assert_eq!(keyboard.feed(0x29), Some(Action::SwitchSpace));
    }
}
