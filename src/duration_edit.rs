//! The draft stays separate from the countdown until the user confirms it.
use crate::{
    draw::{round_path, Canvas, Face::*},
    model::Button,
    palette::*,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Minutes,
    Seconds,
}
use Field::{Minutes, Seconds};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditAction {
    Select(Field),
    Step(Field, i32),
    Arrow(i32),
    Tab,
    Digit(u32),
    Backspace,
    Save,
    Cancel,
}
use EditAction::*;

pub struct Editor {
    minutes: u32,
    seconds: u32,
    selected: Field,
    typed: u8,
}

impl Editor {
    pub fn new(seconds: u32) -> Self {
        Self {
            minutes: seconds / 60,
            seconds: seconds % 60,
            selected: Minutes,
            typed: 0,
        }
    }

    pub fn seconds(&self) -> Option<u32> {
        if self.minutes > 120 || self.seconds >= 60 {
            return None;
        }
        let total = self.minutes * 60 + self.seconds;
        (1..=7200).contains(&total).then_some(total)
    }

    pub fn key(vk: u32) -> Option<EditAction> {
        Some(match VIRTUAL_KEY(vk.try_into().ok()?) {
            VK_RETURN => Save,
            VK_ESCAPE => Cancel,
            VK_TAB => Tab,
            VK_LEFT => Select(Minutes),
            VK_RIGHT | VK_OEM_1 => Select(Seconds),
            VK_UP => Arrow(1),
            VK_DOWN => Arrow(-1),
            VK_BACK => Backspace,
            VIRTUAL_KEY(n) if (VK_0.0..=VK_9.0).contains(&n) => Digit((n - VK_0.0).into()),
            VIRTUAL_KEY(n) if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&n) => {
                Digit((n - VK_NUMPAD0.0).into())
            }
            _ => return None,
        })
    }

    pub fn apply(&mut self, action: EditAction) {
        let action = match action {
            Tab => Select(if self.selected == Minutes {
                Seconds
            } else {
                Minutes
            }),
            Arrow(step) => Step(self.selected, step),
            other => other,
        };
        match action {
            Select(field) | Step(field, _) => {
                self.selected = field;
                self.typed = 0;
                if let Step(_, step) = action {
                    let (value, limit) = match field {
                        Minutes => (&mut self.minutes, 120),
                        Seconds => (&mut self.seconds, 59),
                    };
                    *value = value.saturating_add_signed(step).min(limit);
                }
            }
            Digit(_) | Backspace => {
                let (value, width) = match self.selected {
                    Minutes => (&mut self.minutes, 3),
                    Seconds => (&mut self.seconds, 2),
                };
                // The first digit replaces the field. Preserve out-of-range input
                // for correction instead of saving a different duration.
                if let Digit(n) = action {
                    if self.typed < width && n < 10 {
                        *value = if self.typed == 0 { n } else { *value * 10 + n };
                        self.typed += 1;
                    }
                } else {
                    *value = if self.typed == 0 { 0 } else { *value / 10 };
                    self.typed = self.typed.saturating_sub(1);
                }
            }
            _ => {}
        }
    }
}

const FIELDS: [(Field, f32); 2] = [(Minutes, 69.), (Seconds, 179.)];
const CENTER: f32 = 93.;

pub fn hit(x: f32, y: f32) -> Button {
    let dy = y - CENTER;
    if !(-41.0..41.0).contains(&dy) {
        return Button::None;
    }
    for (field, cx) in FIELDS {
        if (x - cx).abs() <= 47. {
            return Button::Edit(if dy < -19. {
                Step(field, 1)
            } else if dy >= 19. {
                Step(field, -1)
            } else {
                Select(field)
            });
        }
    }
    for (x0, action, radius) in [(266., Cancel, 22.), (322., Save, 27.)] {
        if (x - x0).hypot(dy) <= radius {
            return Button::Edit(action);
        }
    }
    Button::None
}

pub fn paint(c: &mut Canvas, editor: &Editor, hover: Button) {
    let valid = editor.seconds().is_some();
    for (field, x) in FIELDS {
        let (value, unit) = match field {
            Minutes => (editor.minutes, "min"),
            Seconds => (editor.seconds, "sec"),
        };
        let selected = editor.selected == field;
        let hovered = hover == Button::Edit(Select(field));
        let ink = if !valid {
            ALERT
        } else if selected {
            ACCENT
        } else {
            LIGHT
        };
        let path = round_path(x - 47., CENTER - 18.5, 94., 37., 10.);
        c.fill(&path, if selected || hovered { CONTROL } else { INSET });
        if selected || !valid {
            c.stroke(&path, 1.2, ink);
        }
        c.label(
            &format!("{value:02}"),
            x - 42.,
            CENTER,
            55.,
            28.,
            Digits,
            WHITE,
            true,
        );
        c.label(unit, x + 11., CENTER + 2., 29., 12., Bold, ink, true);
        for (y, step) in [(CENTER - 30., 1), (CENTER + 30., -1)] {
            let hot = hover == Button::Edit(Step(field, step));
            let d = step as f32 * 2.3;
            if hot {
                c.rect(x - 18., y - 9., 36., 18., 9., CONTROL);
            }
            c.line(
                &[(x - 5., y + d), (x, y - d), (x + 5., y + d)],
                1.8,
                if hot { WHITE } else { LIGHT },
            );
        }
    }
    for y in [CENTER - 5., CENTER + 5.] {
        c.dot(124., y, 1.6, LIGHT);
    }
    c.dot(
        266.,
        CENTER,
        17.,
        if hover == Button::Edit(Cancel) {
            CONTROL_HOVER
        } else {
            CONTROL
        },
    );
    for d in [-5., 5.] {
        c.line(&[(261., CENTER - d), (271., CENTER + d)], 1.85, WHITE);
    }
    if valid {
        let r = if hover == Button::Edit(Save) {
            25.
        } else {
            23.5
        };
        c.dot(322., CENTER, r, WHITE);
    } else {
        c.dot(322., CENTER, 23.5, CONTROL);
        let hint = if editor.seconds > 59 {
            "Seconds 0–59"
        } else if editor.minutes == 0 && editor.seconds == 0 {
            "Minimum 1 sec"
        } else {
            "Maximum 120 min"
        };
        c.label(hint, 231., CENTER + 34., 126., 12., Bold, ALERT, true);
    }
    c.line(
        &[(315., CENTER), (320., CENTER + 5.), (329., CENTER - 5.)],
        2.8,
        if valid { INK } else { DISABLED },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_replaces_fields_and_keeps_invalid_values_for_correction() {
        let mut editor = Editor::new(25 * 60);
        for vk in [VK_1, VK_1, VK_9, VK_OEM_1, VK_NUMPAD6, VK_NUMPAD9] {
            editor.apply(Editor::key(vk.0.into()).unwrap());
        }
        assert_eq!(editor.seconds(), None);
        for action in [Backspace, Backspace, Digit(5), Digit(9)] {
            editor.apply(action);
        }
        assert_eq!(editor.seconds(), Some(7199));
        editor.apply(Tab);
        editor.apply(Arrow(1));
        assert_eq!(editor.seconds(), None);
        editor.apply(Select(Seconds));
        editor.apply(Digit(0));
        assert_eq!(editor.seconds(), Some(7200));
    }

    #[test]
    fn mouse_controls_select_and_adjust_the_expected_field() {
        let mut editor = Editor::new(0);
        assert_eq!(editor.seconds(), None);
        for (x, y, seconds) in [(179., 63., 1), (69., 63., 61), (179., 123., 60)] {
            let Button::Edit(action) = hit(x, y) else {
                panic!()
            };
            editor.apply(action);
            assert_eq!(editor.seconds(), Some(seconds));
        }
        assert_eq!(hit(69., 93.), Button::Edit(Select(Minutes)));
        assert_eq!(hit(179., 93.), Button::Edit(Select(Seconds)));
        assert_eq!(hit(266., 93.), Button::Edit(Cancel));
        assert_eq!(hit(322., 93.), Button::Edit(Save));
        assert_eq!(hit(69., 51.), Button::None);
        assert_eq!(hit(179., 134.), Button::None);
        assert_eq!(hit(322., 181.), Button::None);
    }
}
